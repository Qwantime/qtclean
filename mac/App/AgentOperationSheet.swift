import SwiftUI

struct AgentOperationSheet: View {
  @ObservedObject var store: Store
  let draft: AgentDraft
  @State private var chosen: Set<String>
  init(store: Store, draft: AgentDraft) {
    self.store = store
    self.draft = draft
    _chosen = State(
      initialValue: Set(draft.lines.filter { $0.wasSelected && $0.decision == "execute" }.map(\.id))
    )
  }
  var body: some View {
    SheetFrame(title: "Проверка с \(AgentClient.name)") {
      ScrollView {
        VStack(alignment: .leading, spacing: 0) {
          Text(draft.summary).font(Theme.body).lineSpacing(3).textSelection(.enabled)
            .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.three)
          ForEach(draft.lines) { line in
            Seam().padding(.leading, Theme.Fathom.five)
            HStack(alignment: .top, spacing: Theme.Fathom.three) {
              Group {
                if line.decision == "hold" {
                  Image(systemName: "lock").font(.system(size: 11)).foregroundStyle(Theme.murk)
                } else {
                  InventoryControl(
                    kind: .checkbox(chosen.contains(line.id)), title: "Выбрать " + line.pick.name,
                    identifier: "agent-" + line.id, enabled: true
                  ) { chosen.formSymmetricDifference([line.id]) }
                  .fixedSize()
                }
              }
              .frame(width: 22, height: 18)
              VStack(alignment: .leading, spacing: Theme.Fathom.one) {
                Text(line.pick.name).font(Theme.strong)
                Text(line.pick.detail).font(Theme.path).foregroundStyle(Theme.mist)
                  .textSelection(.enabled)
                Text(
                  line.decision == "hold"
                    ? "Оставить · " + line.reason
                    : (line.wasSelected ? "" : "Дополнительный объект · ") + line.reason
                ).font(Theme.body).foregroundStyle(Theme.spray)
              }
              Spacer()
              Text(line.pick.bytes.map(Finding.format) ?? "—").font(Theme.sounding(13))
            }
            .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
          }
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
    } actions: {
      Button("Закрыть") { store.agentDraft = nil }.buttonStyle(.quiet)
        .keyboardShortcut(.cancelAction)
      Spacer()
      if !draft.lines.isEmpty {
        Button("В мой выбор") { store.acceptAgent(draft, chosen: chosen, execute: false) }
          .buttonStyle(.quiet).disabled(chosen.isEmpty)
        Button("Поручить \(AgentClient.name) · \(chosen.count)") {
          store.acceptAgent(draft, chosen: chosen, execute: true)
        }.buttonStyle(.pill).disabled(chosen.isEmpty)
      }
    }.frame(minWidth: 570, idealWidth: 660, minHeight: 380, idealHeight: 520)
  }
}
