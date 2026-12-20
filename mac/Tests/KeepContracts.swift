import AppKit
import SwiftUI

extension NativeContracts {
  /// 5. The whole-project sheet: the export it was handed stands in, each choice asks the plan
  /// with its `--keep`, a blocker of the export holds the button, the confirmation sends the
  /// `--keep` of the plan it showed and a run without a snapshot never shows one; the default
  /// follows whether the archive is set up and is asked again by name.
  @MainActor static func testKeepChoice(
    _ store: Store, engine: ExportStub, file: String, folder: URL
  ) async throws {
    let (board, trim) = (store.board, engine.trim)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    let harbor = project("harbor")
    let scope = try store.scopeArgs(harbor) + ["--config", store.folder.path]
    func asked() async throws { try await until { board.sheet?.asking == false } }
    func plan(_ keep: String, _ scope: [String] = scope) -> [String] {
      ["whole-plan"] + scope + ["--keep", keep]
    }
    func sheet() throws -> Board.Sheet {
      guard let sheet = board.sheet else { throw AppError("Лист удаления проекта закрыт") }
      return sheet
    }
    func confirm() async throws {
      store.confirmBoard()
      try await until { store.busy != nil || board.sheet?.receipt != nil }
      try await until { board.running == nil && store.busy == nil }
    }
    let size = NSSize(width: 620, height: 760)

    // Handed over by a finished export: the file stands in for the snapshot, chosen.
    try await asked()
    guard try sheet().kind == .whole, try sheet().keep == .export(file), try sheet().chosen,
      try sheet().file == file, trim.last("whole-plan").args == plan("export:" + file),
      let shown = try sheet().plan, shown.steps.first?.kind == "export",
      !shown.cuts.contains(where: { $0.kind == "export" }),
      shown.weight == Board.Weight(bytes: 18_600_000_000 + 840_000_000 + 2_400_000_000 + 46_200_000_000),
      board.canConfirm(try sheet()),
      PlanSheet.confirmation(try sheet()) == "Убрать: выгрузка проверена"
    else { throw AppError("План с выгрузкой запрошен не так: \(trim.last("whole-plan").args)") }
    try await render(
      PlanSheet(store: store, board: board), to: shot(folder, "whole-plan-export"),
      appearance: .darkAqua, size: size)
    // A blocker of the export keeps the button off: a project changed since, another's file.
    trim.exportStale = true
    board.ask()
    try await asked()
    guard try sheet().plan?.blockers.first?.reason?.hasPrefix("Проект изменился после выгрузки")
      == true, !board.canConfirm(try sheet())
    else { throw AppError("Изменённый после выгрузки проект не остановил удаление") }
    trim.exportStale = false
    let other = (file as NSString).deletingLastPathComponent + "/atlas-2026-12-19.qtclean.tar"
    board.setKeep(.export(other))
    try await asked()
    guard trim.last("whole-plan").args == plan("export:" + other), try sheet().file == other,
      try sheet().plan?.blockers.first?.reason?.contains("сделана из другой папки") == true,
      !board.canConfirm(try sheet())
    else { throw AppError("Выгрузка другого проекта не остановила удаление") }
    board.setKeep(.export(file))
    try await asked()
    guard board.canConfirm(try sheet()) else { throw AppError("Своя выгрузка не вернулась") }

    // Each choice asks the plan with its own --keep, and the button names it.
    board.setKeep(.nothing)
    try await asked()
    guard trim.last("whole-plan").args == plan("none"),
      try sheet().plan?.steps.contains(where: { $0.kind == "snapshot" || $0.kind == "volume" })
        == false,
      try sheet().plan?.stays.contains(where: {
        $0.name == "harbor_pg" && $0.reason == "Без снимка объекты Docker остаются на месте."
      }) == true,
      PlanSheet.confirmation(try sheet()) == "Убрать без снимка", board.canConfirm(try sheet())
    else { throw AppError("План без снимка запрошен не так") }
    try await render(
      PlanSheet(store: store, board: board), to: shot(folder, "whole-plan-keep"),
      appearance: .darkAqua, size: size)
    board.setKeep(.archive)
    try await asked()
    guard trim.last("whole-plan").args == plan("archive"),
      try sheet().plan?.steps.first?.kind == "snapshot",
      PlanSheet.confirmation(try sheet()) == "Убрать, сохранив снимок"
    else { throw AppError("План со снимком запрошен не так") }
    // The plan on screen must be the plan of the choice on screen, and one the engine made for
    // another choice is no plan at all.
    board.sheet?.keep = .nothing
    guard !board.canConfirm(try sheet()) else {
      throw AppError("Подтверждается план другого выбора")
    }
    board.sheet?.keep = .archive
    trim.misplan = true
    board.setKeep(.nothing)
    try await asked()
    trim.misplan = false
    guard try sheet().plan == nil, try sheet().failure?.hasPrefix("Движок составил план для другого")
      == true, !board.canConfirm(try sheet())
    else { throw AppError("План для другого выбора принят") }
    board.setKeep(.archive)
    try await asked()

    // The confirmation sends the --keep of the plan it showed. Without a snapshot none is shown
    // while the run goes.
    board.setKeep(.nothing)
    try await asked()
    let token = try sheet().plan?.token ?? ""
    trim.pace = 300
    store.confirmBoard()
    try await until { board.running != nil }
    guard board.running?.snapshot == false else {
      throw AppError("Запуск без снимка ждёт снимка")
    }
    try await until { board.running == nil && store.busy == nil }
    trim.pace = 20
    guard
      trim.last("whole-remove").args
        == ["whole-remove"] + scope + ["--keep", "none", "--confirm", token],
      trim.last("whole-remove").input == nil, let none = try sheet().receipt, none.finished,
      none.snapshots.isEmpty, none.kept.contains(where: { $0.name == "harbor_pg" })
    else { throw AppError("Удаление без снимка подтверждено не так: \(trim.last("whole-remove"))") }
    board.close()
    try await settled(board)
    store.reviewWhole(harbor, keep: .export(file))
    try await asked()
    let sealed = try sheet().plan?.token ?? ""
    try await confirm()
    guard
      trim.last("whole-remove").args
        == ["whole-remove"] + scope + ["--keep", "export:" + file, "--confirm", sealed],
      let proven = try sheet().receipt, proven.export?.file == file, proven.snapshots.isEmpty,
      PlanReceipt.outcome(proven).lines.contains(
        "Выгрузка harbor-2026-12-19.qtclean.tar прочитана целиком и совпала с SHA-256 из заметки рядом с ней."
      ), store.settled.notes["harbor"]?.what == "убран целиком"
    else { throw AppError("Удаление с выгрузкой подтверждено не так: \(trim.last("whole-remove"))") }
    board.close()
    try await settled(board)

    // The default: the snapshot when the archive is set up, nothing when it is not; a default
    // the plan contradicts is asked again by name.
    store.reviewWhole(harbor)
    try await asked()
    guard try sheet().keep == .archive, try !sheet().chosen,
      trim.last("whole-plan").args == plan("archive")
    else { throw AppError("Без выбора с архивом план запрошен не со снимком") }
    board.close()
    trim.archiveSet = false
    var before = trim.calls.count
    store.reviewWhole(harbor)
    try await until { board.sheet?.keep == .nothing && board.sheet?.asking == false }
    guard trim.calls[before...].filter({ $0.first == "whole-plan" }) == [plan("archive"), plan("none")],
      try sheet().configured == false, PlanSheet.confirmation(try sheet()) == "Убрать без снимка",
      board.canConfirm(try sheet())
    else { throw AppError("Без архива выбор не стал «Ничего»: \(trim.calls[before...])") }
    board.close()
    trim.archiveSet = true
    // A project whose survey knows no archive asks «Ничего» first, then the plan's archive.
    let notes = project("notes")
    store.openBoard(notes)
    try await settled(board, "notes")
    before = trim.calls.count
    store.reviewWhole(notes)
    try await until { board.sheet?.keep == .archive && board.sheet?.asking == false }
    let mine = try store.scopeArgs(notes) + ["--config", store.folder.path]
    guard
      trim.calls[before...].filter({ $0.first == "whole-plan" })
        == [plan("none", mine), plan("archive", mine)]
    else { throw AppError("Выбор по умолчанию не последовал плану: \(trim.calls[before...])") }
    board.close()
    // No plan and no removal of a whole project went without its choice named.
    let whole = trim.calls.filter { ["whole-plan", "whole-remove"].contains($0.first ?? "") }
    guard whole.count > 10, whole.allSatisfy({ $0.contains("--keep") }) else {
      throw AppError("План или удаление проекта ушли без --keep")
    }
  }
}
