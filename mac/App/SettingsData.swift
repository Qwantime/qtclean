import AppKit
import SwiftUI

/// What leaves and enters QtClean as files, and the journal of what it removed.
struct DataSettings: View {
  @ObservedObject var store: Store

  var body: some View {
    RecordSettings(records: store.records)
    SettingGroup(title: "Обмен с внешним агентом") {
      SettingRow(
        title: "Экспорт отчёта",
        note: "Сводка находок для разбора вне приложения. Пути и ветки можно оставить дома."
      ) {
        Button("Без путей…") { store.exportBrief(includeBranches: false) }.buttonStyle(.quiet)
        Button("С путями и ветками…") { store.exportBrief(includeBranches: true) }
          .buttonStyle(.quiet)
      }
      .disabled(store.report == nil)
      Seam()
      SettingRow(
        title: "Импорт пометок", note: "Файл с пометками агента к текущей проверке."
      ) {
        Button("Выбрать файл…") { store.importNotes() }.buttonStyle(.quiet)
      }
      .disabled(store.report == nil)
      Seam()
      SettingRow(
        title: "MCP для внешнего агента",
        note: "Настройка сервера QtClean копируется в буфер обмена."
      ) {
        Button("Скопировать") { store.copyMCP(paths: false) }.buttonStyle(.quiet)
        Button("С локальными путями") { store.copyMCP(paths: true) }.buttonStyle(.quiet)
      }
      Seam()
      SettingRow(
        title: "Предложения агента",
        note: store.pendingCount > 0
          ? "Новых к этой проверке: \(store.pendingCount). Откроются в главном окне."
          : "Новых предложений к этой проверке нет."
      ) {
        Button("Разобрать…") { store.staged() }.buttonStyle(.quiet)
          .disabled(store.report == nil || store.pendingCount == 0)
      }
    }
    SettingGroup(title: "Журнал последней очистки") {
      if store.history.isEmpty {
        Text("Журнал пуст: после последней проверки ничего не убирали.")
          .font(Theme.note).foregroundStyle(Theme.spray).padding(.vertical, Theme.Fathom.three)
      }
      ForEach(Array(store.history.enumerated()), id: \.element.id) { index, record in
        if index > 0 { Seam() }
        HistoryRow(store: store, record: record)
      }
    }
    if let moved = store.receipt?.moved.compactMap(\.trash), !moved.isEmpty {
      SettingGroup(title: "Последнее перемещение") {
        SettingRow(
          title: "\(moved.count) " + numberWord(moved.count, "объект", "объекта", "объектов")
            + " в Корзине",
          note: "Место на диске вернётся, когда Корзина будет очищена."
        ) {
          Button("Показать в Корзине") {
            NSWorkspace.shared.activateFileViewerSelecting(moved.map { URL(fileURLWithPath: $0) })
          }
          .buttonStyle(.quiet)
        }
      }
    }
  }
}
