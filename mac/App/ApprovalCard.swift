import SwiftUI

/// The exact request, shown until the owner answers. No key answers it by accident.
struct ApprovalCard: View {
  let ask: AgentAsk
  /// The owner's answer: allow or decline, and whether it stands for the whole dialog.
  let answer: (_ allow: Bool, _ forConversation: Bool) -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  /// The count stays above the list, however long the list is.
  static func summary(_ items: [AgentAsk.Item]) -> String {
    "Объектов: \(items.count), под замком: \(items.filter(\.locked).count)"
  }
  var body: some View {
    let trash = ask.kind == "trash"
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Label(
        trash ? "Агент просит убрать в Корзину" : "Агент просит выполнить команду",
        systemImage: trash ? "trash" : "terminal"
      ).font(Theme.strong).foregroundStyle(Theme.amber)
      if let items = ask.items, !items.isEmpty {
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
        Button("Разрешать до конца диалога") { answer(true, true) }.buttonStyle(.quiet)
        Button(trash ? "В Корзину" : "Разрешить") { answer(true, false) }.buttonStyle(.pill)
      }
    }
    .padding(Theme.Fathom.three).background(Theme.amber.opacity(0.10))
    .overlay(alignment: .top) { Rectangle().fill(Theme.amber.opacity(0.45)).frame(height: 1) }
    .transition(reduce ? .opacity : .opacity.combined(with: .move(edge: .bottom)))
  }
  /// One object of the request. Protected data wears its lock, and its cautions sit under it.
  private func row(_ item: AgentAsk.Item) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
      Image(systemName: item.locked ? "lock.fill" : "doc").font(.system(size: 10))
        .foregroundStyle(item.locked ? Theme.amber : Theme.mist).frame(width: 14)
        .accessibilityLabel(item.locked ? "Под замком" : "")
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text((item.path as NSString).abbreviatingWithTildeInPath).font(Theme.path)
          .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
        ForEach(item.cautions ?? [], id: \.self) { caution in
          Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
            .foregroundStyle(Theme.amber).lineLimit(1)
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, Theme.Fathom.one).help(
      item.path)
  }
}
