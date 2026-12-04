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
    VStack(alignment: .leading, spacing: 12) {
      Label("Проверка с \(AgentClient.name)", systemImage: "text.bubble").font(.title2.weight(.semibold))
      ScrollView {
        VStack(alignment: .leading, spacing: 12) {
          Text(draft.summary).textSelection(.enabled)
          ForEach(draft.lines) { line in
            Divider()
            HStack(alignment: .top) {
              if line.decision == "hold" {
                Image(systemName: "lock").foregroundStyle(.secondary).frame(width: 18)
              } else {
                Toggle(
                  "",
                  isOn: Binding(
                    get: { chosen.contains(line.id) },
                    set: { yes in if yes { chosen.insert(line.id) } else { chosen.remove(line.id) }
                    })
                ).labelsHidden().toggleStyle(.checkbox).accessibilityLabel(
                  "Выбрать " + line.pick.name)
              }
              VStack(alignment: .leading, spacing: 4) {
                Text(line.pick.name).font(.headline)
                Text(line.pick.detail).font(.caption.monospaced()).textSelection(.enabled)
                Text(
                  line.decision == "hold"
                    ? "Оставить · " + line.reason
                    : (line.wasSelected ? "" : "Дополнительный объект · ") + line.reason
                ).font(.callout).foregroundStyle(.secondary)
              }
              Spacer()
              Text(line.pick.bytes.map(Finding.format) ?? "—").monospacedDigit()
            }
          }
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
      Divider()
      HStack {
        Button("Закрыть") { store.agentDraft = nil }.keyboardShortcut(.cancelAction)
        Spacer()
        if !draft.lines.isEmpty {
          Button("В мой выбор") { store.acceptAgent(draft, chosen: chosen, execute: false) }
            .disabled(chosen.isEmpty)
          Button("Поручить \(AgentClient.name) · \(chosen.count)") {
            store.acceptAgent(draft, chosen: chosen, execute: true)
          }.disabled(chosen.isEmpty).buttonStyle(.borderedProminent)
        }
      }
    }.padding(22).frame(minWidth: 570, idealWidth: 660, minHeight: 380, idealHeight: 520)
  }
}
