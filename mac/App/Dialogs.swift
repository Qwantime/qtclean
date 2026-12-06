import SwiftUI

/// One dialog of a project terminal, read back from the journal the engine keeps in
/// `Dialogs/<project>/`. The terminal may be long gone.
struct SavedDialog: Identifiable {
  struct Line: Identifiable {
    enum Kind: String { case question, step, answer, usage, ended }
    let id: Int
    let kind: Kind
    let text: String
  }
  let id: URL
  let started: Date
  let agent: String
  let lines: [Line]
  let tokens: Int
  let cost: Double

  var title: String {
    lines.first { $0.kind == .question }?.text ?? "Диалог без вопросов"
  }

  init?(_ url: URL) {
    guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
    var head: [String: Any]?
    var lines: [Line] = []
    var tokens = 0
    var cost = 0.0
    for (number, raw) in text.split(separator: "\n").enumerated() {
      guard let row = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any],
        let kind = row["kind"] as? String
      else { continue }
      if kind == "dialog" {
        head = row
      } else if kind == "usage" {
        let spent = ["input", "output", "cache_read", "cache_write"].reduce(0) {
          $0 + (row[$1] as? Int ?? 0)
        }
        let price = row["cost_usd"] as? Double ?? 0
        tokens += spent
        cost += price
        lines.append(.init(id: number, kind: .usage, text: Self.usage(spent, price, row)))
      } else if let kind = Line.Kind(rawValue: kind), let said = row["text"] as? String {
        lines.append(.init(id: number, kind: kind, text: said))
      }
    }
    guard let head, let at = head["at"] as? Double else { return nil }
    id = url
    started = Date(timeIntervalSince1970: at)
    agent = head["agent"] as? String ?? ""
    self.lines = lines
    self.tokens = tokens
    self.cost = cost
  }

  private static func usage(_ tokens: Int, _ cost: Double, _ row: [String: Any]) -> String {
    let seconds = ((row["millis"] as? Int ?? 0) + 999) / 1000
    let model = row["model"] as? String ?? ""
    return
      "\(model) · \(seconds) с · токены \(tokens.formatted()) · ≈ $\(cost.formatted(.number.precision(.fractionLength(3))))"
  }

  /// The journals a project can show at once. Older ones stay on disk.
  static let shown = 100

  /// Newest first. Every journal is read whole, so only the newest files are parsed and
  /// the caller keeps this off the main actor.
  static func recent(in folder: URL, project: String) -> [SavedDialog] {
    let home = folder.appendingPathComponent("Dialogs/\(project)", isDirectory: true)
    let key = URLResourceKey.contentModificationDateKey
    let files =
      (try? FileManager.default.contentsOfDirectory(
        at: home, includingPropertiesForKeys: [key])) ?? []
    func changed(_ file: URL) -> Date {
      (try? file.resourceValues(forKeys: [key]).contentModificationDate) ?? .distantPast
    }
    return files.filter { $0.pathExtension == "jsonl" }.map { ($0, changed($0)) }
      .sorted { $0.1 > $1.1 }.prefix(shown).compactMap { SavedDialog($0.0) }
      .sorted { $0.started > $1.started }
  }
}

/// The owner reads what the agent answered and did, also after the terminal closed.
struct DialogHistory: View {
  let project: Project
  let folder: URL
  /// Unknown until the journals are read.
  @State private var dialogs: [SavedDialog]?
  @State private var chosen: URL?
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    SheetFrame(title: "Диалоги · \(project.name)") {
      if let dialogs {
        list(dialogs)
      } else {
        ProgressView().controlSize(.small).frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    } actions: {
      Spacer()
      Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
    }
    .frame(width: 860, height: 560)
    .task {
      let folder = folder
      let project = project.id
      let read = await Task.detached(priority: .userInitiated) {
        SavedDialog.recent(in: folder, project: project)
      }.value
      dialogs = read
      chosen = read.first?.id
    }
  }

  @ViewBuilder private func list(_ dialogs: [SavedDialog]) -> some View {
    Group {
      if dialogs.isEmpty {
        EmptyNote(
          title: "Диалогов пока нет",
          text: "Задайте вопрос в терминале проекта. Ответы сохраняются здесь.",
          icon: "text.bubble")
      } else {
        HStack(spacing: 0) {
          ScrollView {
            LazyVStack(spacing: 1) {
              ForEach(dialogs) { dialog in
                Button {
                  chosen = dialog.id
                } label: {
                  VStack(alignment: .leading, spacing: Theme.Fathom.one) {
                    Text(dialog.title).font(Theme.body).lineLimit(2)
                      .multilineTextAlignment(.leading)
                    Text("\(dialog.started.stamp) · \(dialog.tokens.formatted()) ток.")
                      .font(Theme.note).monospacedDigit().foregroundStyle(Theme.spray)
                  }
                  .frame(maxWidth: .infinity, alignment: .leading)
                  .padding(.horizontal, Theme.Fathom.three).padding(.vertical, Theme.Fathom.two)
                  .contentShape(Rectangle())
                }
                .buttonStyle(.plain).rowGround(chosen: dialog.id == chosen)
                .accessibilityAddTraits(dialog.id == chosen ? .isSelected : [])
              }
            }
            .padding(Theme.Fathom.two)
          }
          .frame(width: 260).background(Theme.abyss.opacity(0.45))
          if let dialog = dialogs.first(where: { $0.id == chosen }) {
            transcript(dialog)
          } else {
            Spacer()
          }
        }
      }
    }
  }

  private func transcript(_ dialog: SavedDialog) -> some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: Theme.Fathom.two) {
        ForEach(dialog.lines) { line in
          switch line.kind {
          case .question:
            Text("› " + line.text).font(Theme.strong).foregroundStyle(Theme.current)
              .padding(.top, Theme.Fathom.two)
          case .step:
            Text(line.text).font(Theme.path).foregroundStyle(Theme.mist)
          case .answer:
            Text(line.text.trimmingCharacters(in: .whitespacesAndNewlines)).font(Theme.body)
              .lineSpacing(3)
          case .usage:
            Text(line.text).font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
          case .ended:
            Label(line.text, systemImage: "exclamationmark.triangle").font(Theme.note)
              .foregroundStyle(Theme.amber)
          }
        }
      }
      .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(
        Theme.Fathom.four)
    }
  }
}
