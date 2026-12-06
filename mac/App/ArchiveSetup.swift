import AppKit
import SwiftUI

/// The settings of the archive while the owner edits them: in the setup sheet and in the
/// settings window alike.
@MainActor
final class ArchiveDraft: ObservableObject {
  static let standard = NSHomeDirectory() + "/Backups/QtClean"
  /// The engine's own limit for a password it keeps in the Keychain.
  static let shortest = 12
  @Published var repo: String
  @Published var protected: Bool
  @Published var password = ""
  @Published var again = ""
  @Published var compression: String
  @Published private(set) var saving = false
  /// The engine's refusal, word for word.
  @Published var problem: String?
  @Published private(set) var saved = false

  init(_ status: VaultStatus?) {
    repo = status?.repo ?? Self.standard
    protected = status?.password != "none"
    compression = status?.compression == "max" ? "max" : "auto"
  }
  /// What stands between the owner and the button, in one line.
  var hint: String? {
    guard protected else { return nil }
    if password.count < Self.shortest {
      return "Пароль: не короче \(Self.shortest) символов. Сейчас \(password.count)."
    }
    return password == again ? nil : "Пароли не совпадают."
  }
  var ready: Bool { !saving && hint == nil && !repo.isEmpty }

  func choose() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.canCreateDirectories = true
    panel.prompt = "Выбрать"
    panel.message = "Новая или пустая папка, либо уже созданное хранилище restic."
    if panel.runModal() == .OK, let url = panel.url { repo = url.path }
  }
  /// True when the engine took the settings. Otherwise `problem` says why not.
  func save(to archive: Archive) async -> Bool {
    guard ready else { return false }
    saving = true
    problem = nil
    defer { saving = false }
    do {
      try await archive.setup(
        repo: repo, password: protected ? password : nil, compression: compression)
      password = ""
      again = ""
      saved = true
      return true
    } catch {
      problem = error.localizedDescription
      return false
    }
  }
}

/// Where the archive lives, how it is opened and how hard it compresses.
struct ArchiveSetupFields: View {
  @ObservedObject var draft: ArchiveDraft
  /// Whether the engine found restic. Unknown counts as found.
  let restic: Bool
  var problem: String? = nil

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if !restic {
        ResticHint(problem: problem).frame(maxWidth: .infinity).padding(.vertical, Theme.Fathom.three)
        Seam()
      }
      SettingRow(
        title: "Папка",
        note:
          "На этом Mac или на внешнем диске. Сетевой адрес не подойдёт: хранилище открывается только как папка."
      ) {
        Button("Выбрать…") { draft.choose() }.buttonStyle(.quiet)
      }
      Text((draft.repo as NSString).abbreviatingWithTildeInPath).font(Theme.path).lineLimit(1)
        .truncationMode(.middle).textSelection(.enabled).padding(.horizontal, Theme.Fathom.two)
        .frame(maxWidth: .infinity, minHeight: Theme.Size.control, alignment: .leading)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
        .padding(.bottom, Theme.Fathom.three)
      Seam()
      SettingRow(
        title: "Пароль",
        note: draft.protected
          ? "Хранится в Связке ключей этого Mac. Запишите его и отдельно: на другом Mac архив без него не открыть."
          : "Архив открывается без пароля: его прочтёт всякий, у кого есть папка.",
        stacked: true
      ) {
        Segments(
          label: "Пароль архива",
          options: [(true, "Пароль в Связке ключей"), (false, "Без пароля")],
          selection: $draft.protected, stretch: true)
        if draft.protected {
          HStack(spacing: Theme.Fathom.two) {
            secret("Пароль", $draft.password)
            secret("Ещё раз", $draft.again)
          }
          if let hint = draft.hint {
            Text(hint).font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
          }
        }
      }
      Seam()
      SettingRow(
        title: "Сжатие",
        note: "Максимальное занимает меньше места и дольше сохраняет.", stacked: true
      ) {
        Segments(
          label: "Сжатие архива", options: [("auto", "Обычное"), ("max", "Максимальное")],
          selection: $draft.compression, stretch: true)
      }
      if let problem = draft.problem {
        Seam()
        Label(problem, systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber).textSelection(.enabled)
          .fixedSize(horizontal: false, vertical: true).padding(.vertical, Theme.Fathom.three)
      }
    }
  }
  private func secret(_ hint: String, _ text: Binding<String>) -> some View {
    SecureField("", text: text, prompt: Text(hint).foregroundStyle(Theme.mist))
      .textFieldStyle(.plain).font(Theme.body).accessibilityLabel(hint)
      .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
      .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
  }
}

/// The first setup of the archive, and a change of its settings later.
struct ArchiveSetupSheet: View {
  @ObservedObject var archive: Archive
  @StateObject private var draft: ArchiveDraft
  @Environment(\.dismiss) private var dismiss

  init(archive: Archive) {
    self.archive = archive
    _draft = StateObject(wrappedValue: ArchiveDraft(archive.status))
  }
  var body: some View {
    let fresh = archive.status?.configured != true
    SheetFrame(
      title: fresh ? "Настроить архив" : "Настройки архива",
      note: "Снимки проектов лежат в хранилище restic: сжатые и без повторов."
    ) {
      ScrollView {
        ArchiveSetupFields(
          draft: draft, restic: archive.status?.restic.found ?? true,
          problem: archive.status?.problem
        )
        .padding(.horizontal, Theme.Fathom.five)
      }
    } actions: {
      if draft.saving {
        ProgressView().controlSize(.small)
        Text("Открываем хранилище…").font(Theme.note).foregroundStyle(Theme.spray)
      }
      Spacer()
      Button("Отмена") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
      Button(fresh ? "Создать архив" : "Сохранить") {
        Task { if await draft.save(to: archive) { dismiss() } }
      }
      .buttonStyle(.pill).disabled(!draft.ready)
    }
    .frame(width: 560, height: 520)
  }
}

/// Settings → «Архив»: the same settings, and a check of the repository.
struct ArchiveSettings: View {
  @ObservedObject var archive: Archive
  var body: some View {
    // The form starts from what the archive is set up with, once that is known.
    Editor(archive: archive).id(archive.status == nil).task { await archive.load() }
  }

  private struct Editor: View {
    @ObservedObject var archive: Archive
    @StateObject private var draft: ArchiveDraft

    init(archive: Archive) {
      self.archive = archive
      _draft = StateObject(wrappedValue: ArchiveDraft(archive.status))
    }
    var body: some View {
      let status = archive.status
      SettingGroup(title: status?.configured == true ? "Хранилище" : "Хранилище не настроено") {
        ArchiveSetupFields(
          draft: draft, restic: status?.restic.found ?? true, problem: status?.problem)
        Seam()
        HStack(spacing: Theme.Fathom.two) {
          if draft.saving {
            ProgressView().controlSize(.small)
          } else if draft.saved {
            Label("Сохранено", systemImage: "checkmark.circle").font(Theme.note)
              .foregroundStyle(Theme.kelp)
          }
          Spacer()
          Button(status?.configured == true ? "Сохранить" : "Создать архив") {
            Task { _ = await draft.save(to: archive) }
          }
          .buttonStyle(.quiet).disabled(!draft.ready)
        }
        .padding(.vertical, Theme.Fathom.three)
      }
      if status?.configured == true {
        SettingGroup(title: "Проверка") {
          SettingRow(
            title: "Проверить хранилище",
            note: "restic сверяет структуру хранилища и его снимков. Данные при этом не меняются."
          ) {
            if archive.job != nil { ProgressView().controlSize(.small) }
            Button("Проверить хранилище") { archive.verify() }.buttonStyle(.quiet)
              .disabled(archive.job != nil || !archive.usable)
          }
          if let outcome = archive.outcome {
            ArchiveOutcome(outcome: outcome).padding(.bottom, Theme.Fathom.three)
          }
        }
      }
    }
  }
}
