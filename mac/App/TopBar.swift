import AppKit
import SwiftUI

struct TopBar: View {
  @ObservedObject var store: Store
  let project: Project?
  @Binding var showHistory: Bool

  var body: some View {
    HStack(spacing: 10) {
      Text(project == nil ? "Хранилище" : "Проекты").font(.callout.weight(.medium)).foregroundStyle(
        .secondary)
      Spacer()
      if store.busy != nil { ProgressView().controlSize(.small) }
      if store.canCancel {
        Button("Остановить") { store.cancel() }
      } else {
        Menu {
          Button("Полная проверка") {
            store.quick = false
            store.scan()
          }
          Button("Быстрая сводка") {
            store.quick = true
            store.scan()
          }
        } label: {
          Label("Проверить", systemImage: "arrow.clockwise")
        } primaryAction: {
          store.quick = false
          store.scan()
        }
        .fixedSize().disabled(store.busy != nil)
      }
      if store.pendingCount > 0 {
        Button {
          store.staged()
        } label: {
          Label(String(store.pendingCount), systemImage: "text.bubble.fill").foregroundStyle(
            Surface.teal)
        }
        .help("Разобрать предложения агента").accessibilityLabel(
          "Предложения агента · " + String(store.pendingCount)
        ).disabled(store.busy != nil)
      }
      Menu {
        Menu("Агент · \(AgentClient.name) \(AgentClient.model)") {
          ForEach(["opus", "sonnet", "haiku"], id: \.self) { model in
            Button("Claude · " + model) { chooseAgent(.claude, model: model) }
          }
          Divider()
          Button("Codex · " + AgentProvider.codex.defaultModel) { chooseAgent(.codex, model: nil) }
        }
        Menu("Усилие агента · \(AgentClient.effort)") {
          ForEach(["low", "medium", "high", "xhigh"], id: \.self) { level in
            Button(level) { tuneAgent("agentEffort", level, restart: true) }
          }
        }
        Menu("Доступ агента · \(AgentClient.accessLabel)") {
          Button("Только чтение") { tuneAgent("agentAccess", "read", restart: false) }
          Button("С подтверждением каждого изменения") {
            tuneAgent("agentAccess", "ask", restart: false)
          }
          Button("Без подтверждений") { tuneAgent("agentAccess", "full", restart: false) }
        }
        Button("Предложения агента…") { store.staged() }
        Menu("Обмен данными") {
          Button("Экспорт без путей…") { store.exportBrief(includeBranches: false) }
          Button("Экспорт с путями и ветками…") { store.exportBrief(includeBranches: true) }
          Button("Импорт пометок…") { store.importNotes() }
          Divider()
          Button("MCP для внешнего агента…") { store.copyMCP(paths: false) }
          Button("MCP с локальными путями…") { store.copyMCP(paths: true) }
        }
        Divider()
        Button(
          DiskAccess.granted
            ? "Полный доступ к диску · выдан" : "Выдать полный доступ к диску…"
        ) { DiskAccess.openSettings() }
        Button("Выбрать папки проектов…") { store.scope() }
        Button("Стандартные папки") { store.defaultScope() }
        Divider()
        Button("Подключить каталог правил…") { store.catalog() }
        if store.rules != nil { Button("Встроенные правила") { store.defaultCatalog() } }
        if !store.history.isEmpty { Button("Журнал последней очистки…") { showHistory = true } }
        if let receipt = store.receipt, !receipt.moved.isEmpty {
          Button("Показать последнее перемещение") {
            NSWorkspace.shared.activateFileViewerSelecting(
              receipt.moved.compactMap { $0.trash.map { URL(fileURLWithPath: $0) } })
          }
        }
      } label: {
        Image(systemName: "slider.horizontal.3")
      }.fixedSize().help("Параметры").accessibilityLabel("Параметры").disabled(store.busy != nil)
    }.padding(.horizontal, 18).frame(height: 42)
  }
  /// The headless client reads these settings on every request. An open terminal keeps its
  /// agent, so the current project's terminal starts again with the new one.
  private func chooseAgent(_ provider: AgentProvider, model: String?) {
    let defaults = UserDefaults.standard
    defaults.set(provider.rawValue, forKey: "agentProvider")
    defaults.set(model, forKey: "agentModel")
    store.objectWillChange.send()
    if let project { Task { await store.terminals.restart(project, store: store) } }
  }
  /// Access reaches an open conversation through its desk file. Effort is fixed at launch.
  private func tuneAgent(_ key: String, _ value: String, restart: Bool) {
    UserDefaults.standard.set(value, forKey: key)
    store.objectWillChange.send()
    if restart, let project { Task { await store.terminals.restart(project, store: store) } }
  }
}
