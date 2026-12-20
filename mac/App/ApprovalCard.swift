import SwiftUI

/// The exact request, shown until the owner answers. No key answers it by accident.
struct ApprovalCard: View {
  let ask: AgentAsk
  /// The project's folder, for the places of a plan's steps.
  var root = "/"
  /// The owner's answer: allow or decline, and whether it stands for the whole dialog.
  let answer: (_ allow: Bool, _ forConversation: Bool) -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  /// The count stays above the list, however long the list is.
  static func summary(_ items: [AgentAsk.Item]) -> String {
    "Объектов: \(items.count), под замком: \(items.filter { $0.locked == true }.count)"
  }
  /// The plan of a whole-project removal in one line: its steps and what they weigh, at least,
  /// when a step was measured only in part.
  static func plan(_ steps: [AgentAsk.Item]) -> String {
    let bytes = steps.compactMap(\.bytes).reduce(0, +)
    let weight = Board.Weight(bytes: bytes, partial: steps.contains { $0.partial == true })
    return "Шагов в плане: \(steps.count)" + (bytes > 0 ? " · " + Board.text(weight) : "")
  }
  private var title: (text: String, icon: String) {
    switch ask.kind {
    case "retire": ("Агент просит убрать проект целиком", "folder.badge.minus")
    case "trim": ("Агент просит разобрать проект", "checklist")
    case "trash": ("Агент просит убрать в Корзину", "trash")
    default: ("Агент просит выполнить команду", "terminal")
    }
  }
  /// The word of the allowing answer, and whether what it lets go leaves the disk outright.
  private var allow: (title: String, destructive: Bool) {
    switch ask.kind {
    case "retire": ("Убрать проект", true)
    case "trim":
      (
        "Убрать",
        !ApprovalPlan.steps(ask.items ?? []).allSatisfy {
          $0.trash == true || $0.kind == "snapshot"
        }
      )
    case "trash": ("В Корзину", false)
    default: ("Разрешить", false)
    }
  }
  /// What the answer does to a lock, when it lifts one.
  private var lock: String? {
    guard ask.kind == "trim" else {
      return ask.unlock == true ? "Объект под замком. Агент снимет замок для этого переноса." : nil
    }
    let lifts =
      ask.unlock == true || ApprovalPlan.steps(ask.items ?? []).contains { $0.lifts == true }
    return lifts ? "Ответ «Убрать» снимет замок со строк, отмеченных открытым замком." : nil
  }
  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Label(title.text, systemImage: title.icon).font(Theme.strong).foregroundStyle(Theme.amber)
      if ask.retires {
        if let steps = ask.items, !steps.isEmpty {
          Text(Self.plan(steps)).font(Theme.label).monospacedDigit()
        }
        // What to read first, how far other projects were searched, and the whole plan in the
        // order it will happen. Nothing of it is cut: it scrolls.
        ScrollView {
          VStack(alignment: .leading, spacing: Theme.Fathom.two) {
            cautions
            if let line = PlanSheet.checked(ask.checked) {
              Text(line).font(Theme.note).foregroundStyle(Theme.spray)
                .fixedSize(horizontal: false, vertical: true)
            }
            Text(ask.detail).font(Theme.body).lineSpacing(3).textSelection(.enabled)
              .fixedSize(horizontal: false, vertical: true)
          }
          .frame(maxWidth: .infinity, alignment: .leading).padding(Theme.Fathom.two)
        }
        .frame(maxHeight: 168)
        .background(Theme.abyss.opacity(0.45), in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      } else if ask.kind == "trim" {
        ApprovalPlan(ask: ask, root: root)
      } else if let items = ask.items, !items.isEmpty {
        Text(Self.summary(items)).font(Theme.label).monospacedDigit()
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.offset) { index, item in
              if index > 0 { Seam() }
              row(item)
            }
          }
        }
        .frame(
          height: min(132, items.reduce(0) { $0 + 26 + CGFloat($1.cautions?.count ?? 0) * 16 }))
      } else {
        ScrollView {
          Text(ask.detail).font(Theme.path).textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }.frame(maxHeight: 92)
      }
      if let note = ask.note, !note.isEmpty {
        Text(note).font(Theme.note).foregroundStyle(Theme.spray)
      }
      if let lock {
        Label(lock, systemImage: "lock.open").font(Theme.note).foregroundStyle(Theme.amber)
      }
      if !ask.retires { cautions }
      HStack(spacing: Theme.Fathom.three) {
        Button("Отклонить") { answer(false, false) }.buttonStyle(.quiet)
          .accessibilityIdentifier("approval-decline")
        Spacer()
        // A request for the owner in person is never allowed for the whole dialog.
        if !ask.personal {
          Button("Разрешать до конца диалога") { answer(true, true) }.buttonStyle(.quiet)
            .accessibilityIdentifier("approval-dialog")
        }
        Button(allow.title) { answer(true, false) }
          .buttonStyle(PillStyle(destructive: allow.destructive))
          .accessibilityIdentifier("approval-allow")
      }
    }
    .padding(Theme.Fathom.three).background(Theme.amber.opacity(0.10))
    .overlay(alignment: .top) { Rectangle().fill(Theme.amber.opacity(0.45)).frame(height: 1) }
    .transition(reduce ? .opacity : .opacity.combined(with: .move(edge: .bottom)))
  }
  /// What the owner should read before answering, each caution whole.
  private var cautions: some View {
    ForEach(ask.cautions ?? [], id: \.self) { caution in
      Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
        .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
    }
  }
  /// One object of the request. Protected data wears its lock, and its cautions sit under it.
  private func row(_ item: AgentAsk.Item) -> some View {
    let locked = item.locked == true
    let path = item.path ?? item.name ?? ""
    return HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
      Image(systemName: locked ? "lock.fill" : "doc").font(.system(size: 10))
        .foregroundStyle(locked ? Theme.amber : Theme.mist).frame(width: 14)
        .accessibilityLabel(locked ? "Под замком" : "")
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text((path as NSString).abbreviatingWithTildeInPath).font(Theme.path)
          .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
        ForEach(item.cautions ?? [], id: \.self) { caution in
          Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
            .foregroundStyle(Theme.amber).lineLimit(1)
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, Theme.Fathom.one).help(
      path)
  }
}
