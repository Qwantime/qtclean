import AppKit
import SwiftUI

extension NativeContracts {
  /// 6. Before anyone knows whether the archive is set up, the whole-project sheet selects
  /// nothing, confirms nothing and says «Проверяем архив…»; a plan that fails says so and is
  /// asked again by «Повторить»; the owner's press meanwhile is his choice, and no later plan
  /// corrects it; a late plan for an earlier choice, landing after a switch, is not shown. Then
  /// the engine's long blockers, stays and steps, which must wrap in the narrowest sheet.
  @MainActor static func testKeepUnknown(
    _ store: Store, engine: ExportStub, file: String, folder: URL
  ) async throws {
    let (board, trim) = (store.board, engine.trim)
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let scope = try store.scopeArgs(harbor) + ["--config", store.folder.path]
    func asked() async throws { try await until { board.sheet?.asking == false } }
    func plan(_ keep: String) -> [String] { ["whole-plan"] + scope + ["--keep", keep] }
    func sheet() throws -> Board.Sheet {
      guard let sheet = board.sheet else { throw AppError("Лист удаления проекта закрыт") }
      return sheet
    }
    func unknown(_ known: Bool?) {
      board.edit("harbor") { desk in
        desk.survey?.archive = known.map { Survey.Ready(configured: $0, reachable: $0) }
      }
    }
    let refused = "Отчёт сменился. Повторите действие."
    let small = NSSize(width: 560, height: 460)
    // A plan of ticked rows knows no archive fact and waits for none.
    guard KeepChoice.status(Board.Sheet(kind: .trim, project: harbor, snapshot: true)) == nil else {
      throw AppError("Лист разбора ждёт сведений об архиве")
    }

    // Checking: nothing selected, nothing to confirm, and the sheet says what it waits for.
    unknown(nil)
    engine.slow = ("archive", 1500)
    store.reviewWhole(harbor)
    guard try sheet().keep == nil, try sheet().configured == nil, try sheet().asking,
      !board.canConfirm(try sheet()), KeepChoice.status(try sheet()) == "Проверяем архив…"
    else { throw AppError("Пока архив неизвестен, выбор уже сделан") }
    try await render(
      PlanSheet(store: store, board: board), to: shot(folder, "whole-plan-checking"),
      appearance: .darkAqua, size: small)
    try await asked()
    engine.slow = nil
    guard trim.last("whole-plan").args == plan("archive"), try sheet().keep == .archive,
      try !sheet().chosen, try sheet().configured == true, board.canConfirm(try sheet())
    else { throw AppError("План не сказал, что архив настроен") }
    board.close()

    // The plan fails: still nothing selected, the sheet says so, and «Повторить» asks again.
    unknown(nil)
    engine.planRefusal = refused
    store.reviewWhole(harbor)
    try await asked()
    guard try sheet().keep == nil, try sheet().configured == nil, try sheet().failure == refused,
      !board.canConfirm(try sheet()),
      KeepChoice.status(try sheet()) == "Не удалось узнать, настроен ли архив."
    else { throw AppError("Неудачный план выбрал за владельца") }
    try await render(
      PlanSheet(store: store, board: board), to: shot(folder, "whole-plan-unknown"),
      appearance: .darkAqua, size: small)
    board.ask()
    try await asked()
    guard try sheet().keep == .archive, try !sheet().chosen, board.canConfirm(try sheet()) else {
      throw AppError("«Повторить» не узнал об архиве")
    }
    board.close()

    // The owner's press while nobody knows is his own choice: no later plan corrects it.
    unknown(nil)
    engine.planRefusal = refused
    store.reviewWhole(harbor)
    try await asked()
    board.setKeep(.nothing)
    try await asked()
    guard try sheet().keep == .nothing, try sheet().chosen, try sheet().configured == true,
      trim.last("whole-plan").args == plan("none"), board.canConfirm(try sheet())
    else { throw AppError("Выбор владельца исправлен планом") }
    board.close()

    // A late plan for the first choice lands after the owner switched: it is not shown.
    unknown(true)
    engine.slow = ("archive", 700)
    store.reviewWhole(harbor)
    board.setKeep(.nothing)
    try await asked()
    try await Task.sleep(for: .milliseconds(900))
    engine.slow = nil
    guard try sheet().plan?.keep == "none", try sheet().keptAsked == .nothing,
      try sheet().keep == .nothing, try !sheet().asking, board.canConfirm(try sheet())
    else { throw AppError("Поздний план прежнего выбора занял лист: \(try sheet().plan?.keep ?? "")") }
    board.close()

    // The engine's long texts wrap in the narrowest sheet: a checkout in use blocks «Ничего»,
    // its step says how to bring it back, a volume changed after the export blocks it.
    trim.checkoutBusy = true
    store.reviewWhole(harbor, keep: .nothing)
    try await asked()
    guard try sheet().plan?.blockers.count == 1,
      try sheet().plan?.steps.contains(where: {
        $0.effect?.hasSuffix("верните из Корзины и папку проекта, и эту копию на прежние места.")
          == true
      }) == true
    else { throw AppError("Длинные тексты плана без снимка не дошли") }
    for (name, size) in [("whole-plan-none-narrow", NSSize(width: 560, height: 1100)), ("whole-plan-small", small)] {
      try await render(
        PlanSheet(store: store, board: board), to: shot(folder, name), appearance: .darkAqua,
        size: size)
    }
    board.close()
    trim.checkoutBusy = false
    trim.volumeChanged = true
    store.reviewWhole(harbor, keep: .export(file))
    try await asked()
    trim.volumeChanged = false
    guard try sheet().plan?.blockers.first?.reason == "Том harbor_pg изменился после выгрузки.",
      !board.canConfirm(try sheet())
    else { throw AppError("Изменённый том не остановил удаление") }
    try await render(
      PlanSheet(store: store, board: board), to: shot(folder, "whole-plan-export-narrow"),
      appearance: .darkAqua, size: NSSize(width: 560, height: 1100))
    board.close()
  }
}
