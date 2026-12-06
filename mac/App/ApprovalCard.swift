import SwiftUI

/// The exact request, shown until the owner answers. No key answers it by accident.
struct ApprovalCard: View {
  let ask: AgentAsk
  /// The owner's answer: allow or decline, and whether it stands for the whole dialog.
  let answer: (_ allow: Bool, _ forConversation: Bool) -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  /// The count stays above the list, however long the list is.
  static func summary(_ items: [AgentAsk.Item]) -> String {
    "Объектов: \(items.count), под замком: \(items.filter { $0.locked == true }.count)"
  }
  /// The plan of a whole-project removal in one line: its steps and what they weigh.
  static func plan(_ steps: [AgentAsk.Item]) -> String {
    let bytes = steps.compactMap(\.bytes).reduce(0, +)
    return "Шагов в плане: \(steps.count)" + (bytes > 0 ? " · " + Finding.format(bytes) : "")
  }
  private var title: (text: String, icon: String) {
    switch ask.kind {
    case "retire": ("Агент просит убрать проект целиком", "folder.badge.minus")
    case "trash": ("Агент просит убрать в Корзину", "trash")
    default: ("Агент просит выполнить команду", "terminal")
    }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Label(title.text, systemImage: title.icon).font(Theme.strong).foregroundStyle(Theme.amber)
      if ask.retires {
        if let steps = ask.items, !steps.isEmpty {
          Text(Self.plan(steps)).font(Theme.label).monospacedDigit()
        }
        // The whole plan, in the order it will happen. Nothing of it is cut: it scrolls.
        ScrollView {
          Text(ask.detail).font(Theme.body).lineSpacing(3).textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading).padding(Theme.Fathom.two)
        }
        .frame(maxHeight: 168)
        .background(Theme.abyss.opacity(0.45), in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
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
      if ask.unlock == true {
        Label("Объект под замком. Агент снимет замок для этого переноса.", systemImage: "lock.open")
          .font(Theme.note).foregroundStyle(Theme.amber)
      }
      ForEach(ask.cautions ?? [], id: \.self) { caution in
        Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber)
      }
      HStack(spacing: Theme.Fathom.three) {
        Button("Отклонить") { answer(false, false) }.buttonStyle(.quiet)
        Spacer()
        if ask.retires {
          // One project, one answer: this request is never allowed for the whole dialog.
          Button("Убрать проект") { answer(true, false) }
            .buttonStyle(PillStyle(destructive: true))
        } else {
          Button("Разрешать до конца диалога") { answer(true, true) }.buttonStyle(.quiet)
          Button(ask.kind == "trash" ? "В Корзину" : "Разрешить") { answer(true, false) }
            .buttonStyle(.pill)
        }
      }
    }
    .padding(Theme.Fathom.three).background(Theme.amber.opacity(0.10))
    .overlay(alignment: .top) { Rectangle().fill(Theme.amber.opacity(0.45)).frame(height: 1) }
    .transition(reduce ? .opacity : .opacity.combined(with: .move(edge: .bottom)))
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
