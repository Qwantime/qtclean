import AppKit
import SwiftUI

extension NativeContracts {
  /// The plan sheet through the stubbed engine: the plan of exactly the ticked rows with its
  /// flags, cautions, stays and blockers; a run with the token it showed, its receipt with the
  /// Git store, and the journal; refusals word for word with the ticks kept; a survey out of
  /// date read again before the plan is asked anew; the whole project; the history back.
  @MainActor static func testBoardPlans(
    _ store: Store, engine: TrimStub, scope: [String], folder: URL
  ) async throws {
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let sheet = NSSize(width: 620, height: 600)
    let smallest = NSSize(width: 560, height: 460)
    func asked() async throws { try await until { board.sheet?.asking == false } }
    func ran() async throws { try await until { board.running == nil && store.busy == nil } }
    func confirm() async throws {
      store.confirmBoard()
      try await until { store.busy != nil || board.sheet?.receipt != nil }
      try await ran()
    }

    // 3. «Убрать выбранное» asks the plan of exactly the ticked ids, the opened locks, the
    // folders a ticked row lies in and the snapshot flag; the sheet lists cautions, steps with
    // their flags, stays and blockers, and a blocker turns the confirmation off.
    board.choose(.squeeze, in: "harbor")
    board.unlock("w-wip", in: "harbor")
    board.toggle("l-output", in: "harbor")
    await store.unfoldBoard(harbor, row: "l-media")
    let chosen = Set(TrimStub.squeeze + ["w-wip", "l-output"])
    store.reviewBoard(harbor)
    try await asked()
    guard engine.last("trim-plan").args == ["trim-plan"] + scope, let choice = engine.sent(),
      Set(choice.cut) == chosen, choice.cut.count == chosen.count, choice.unlock == ["w-wip"],
      choice.inside == [], choice.snapshot, let plan = board.sheet?.plan
    else { throw AppError("План запрошен не так: \(engine.last("trim-plan"))") }
    guard plan.steps.first?.kind == "snapshot", plan.cuts.count == 7,
      plan.steps.filter({ $0.lifts == true }).count == 1,
      plan.cuts.filter({ $0.trash == true }).count == 5,
      plan.cautions == ["Ветка wip не отправлена на сервер."],
      plan.stays.first?.reason?.contains("output/keys под замком") == true, plan.blockers.isEmpty,
      board.sheet.map(board.canConfirm) == true
    else { throw AppError("Лист плана не показал шаги, флаги и остающееся") }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-plan"), appearance: .darkAqua,
      size: sheet)
    engine.blocked = true
    board.ask()
    try await asked()
    guard board.sheet?.plan?.blockers.count == 1, board.sheet.map(board.canConfirm) == false else {
      throw AppError("План с препятствием можно подтвердить")
    }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-plan-blocked"),
      appearance: .darkAqua, size: smallest)
    board.setSnapshot(false)
    try await asked()
    guard engine.sent()?.snapshot == false, board.sheet?.plan?.blockers.isEmpty == true,
      board.sheet.map(board.canConfirm) == true
    else { throw AppError("Переключатель снимка не запросил план заново") }
    engine.blocked = false
    board.setSnapshot(true)
    try await asked()

    // 4. The confirmation sends the token the sheet showed with the same choice, and the run is
    // the app's busy state. A run that stops on a failing step shows the engine's reason; the
    // survey is read again and the journal gets what was done.
    guard let shown = board.sheet?.plan?.token else { throw AppError("План без подтверждения") }
    let input = engine.last("trim-plan").input
    let stop = TrimStub.root + "/target: Файл занят процессом cargo. Остальные шаги не выполнены."
    engine.stopped = stop
    let before = engine.surveys()
    try await confirm()
    guard engine.last("trim-apply").args == ["trim-apply"] + scope + ["--confirm", shown],
      engine.last("trim-apply").input == input, input?.hasPrefix(#"{"cut":"#) == true,
      let stopped = board.sheet?.receipt, stopped.stopped == stop, !stopped.finished
    else { throw AppError("Подтверждение передано не так: \(engine.last("trim-apply"))") }
    try await settled(board)
    guard engine.surveys() == before + 1, desk().cut.isEmpty,
      store.history.last?.id == Fixture.home + "/Work/harbor-clean",
      store.history.last?.effect == "Git убрал рабочую копию", store.freshness.wanted != nil,
      PlanReceipt.undone(board.sheet?.plan, stopped).count == 6
    else {
      throw AppError("После выполнения разбор не перечитан, журнал пуст или «Не выполнено» не то")
    }
    engine.stopped = nil
    board.close()

    // 5. A refusal of the engine is shown word for word, and the ticks stay.
    board.choose(.squeeze, in: "harbor")
    let stale = "Разбор устарел: строки r-target в нём больше нет. Обновите разбор."
    engine.refusal = stale
    store.reviewBoard(harbor)
    try await asked()
    guard board.sheet?.failure == stale, board.sheet?.stale == true, board.sheet?.plan == nil,
      desk().cut == Set(TrimStub.squeeze)
    else { throw AppError("Отказ плана изменён по дороге: \(board.sheet?.failure ?? "нет")") }
    // «Запросить план заново» after «разбор устарел» reads the board first.
    let read = engine.surveys()
    await board.askAgain()
    try await asked()
    guard engine.surveys() == read + 1, board.sheet?.plan != nil else {
      throw AppError("Устаревший разбор не перечитан перед новым планом")
    }
    let changed = "Проект изменился после показа плана. Запросите план заново."
    engine.refusal = changed
    try await confirm()
    try await settled(board)
    guard board.sheet?.failure == changed, board.sheet?.receipt == nil,
      board.sheet.map(board.canConfirm) == false, desk().cut == Set(TrimStub.squeeze)
    else { throw AppError("Отказ выполнения изменён по дороге: \(board.sheet?.failure ?? "нет")") }
    // A folder unfolded and gone since does not stop a plan for another row.
    board.close()
    engine.gone = ["l-media"]
    store.reviewBoard(harbor)
    try await asked()
    guard engine.sent()?.inside == [], board.sheet?.plan != nil else {
      throw AppError("Исчезнувшая папка помешала плану: \(board.sheet?.failure ?? "")")
    }
    engine.gone = []
    // Asked again, the plan runs to the end: the Git store is packed, and its receipt is a
    // screen of the gallery.
    board.ask()
    try await asked()
    try await confirm()
    guard let done = board.sheet?.receipt, done.finished, done.snapshots.count == 1,
      done.history?.compact?.after == 1_200_000_000, !done.moved.isEmpty,
      PlanReceipt.history(done).first
        == "История упакована: \(Wording.size(1_900_000_000)) → \(Wording.size(1_200_000_000)).",
      store.history.contains(where: { $0.effect == "История упакована" })
    else { throw AppError("Квитанция без хранилища Git или журнал без него") }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-receipt"), appearance: .darkAqua,
      size: sheet)
    board.close()
    try await settled(board)

    // 7. «Убрать целиком…» asks `whole-plan` and confirms with `whole-remove`, both naming the
    // snapshot that stands in for the project while the archive is set up.
    store.reviewWhole(harbor)
    try await asked()
    let whole = Int64(18_600_000_000 + 840_000_000 + 2_400_000_000 + 46_200_000_000)
    let keep = ["--keep", "archive"]
    guard engine.last("whole-plan").args == ["whole-plan"] + scope + keep,
      board.sheet?.kind == .whole,
      board.sheet?.plan?.weight == Board.Weight(bytes: whole),
      let token = board.sheet?.plan?.token
    else { throw AppError("План проекта целиком запрошен не так: \(engine.last("whole-plan"))") }
    try await confirm()
    guard
      engine.last("whole-remove").args == ["whole-remove"] + scope + keep + ["--confirm", token],
      engine.last("whole-remove").input == nil, board.sheet?.receipt?.moved.count == 2,
      board.sheet?.receipt?.finished == true
    else { throw AppError("Проект целиком подтверждён не так: \(engine.last("whole-remove"))") }
    board.close()

    // 8. «Вернуть историю» stands only under a history that was cut, and runs `history-restore`.
    try await settled(board)
    guard let history = desk().survey?.groups.first(where: { $0.id == "history" }),
      BoardText.cut(history) == nil
    else { throw AppError("Необрезанная история предлагает вернуть себя") }
    engine.cut = true
    store.report = Fixture.report
    store.openBoard(harbor)
    try await settled(board)
    guard
      let cut = desk().survey?.groups.first(where: { $0.id == "history" }).flatMap(BoardText.cut),
      cut.hasPrefix("История обрезана "), cut.hasSuffix(". Вернуть её можно целиком.")
    else { throw AppError("Обрезанная история не сказала об этом") }
    let surveys = engine.surveys()
    store.restoreHistory(harbor)
    try await until { desk().history?.running == false && engine.surveys() == surveys + 1 }
    try await settled(board)
    guard engine.last("history-restore").args == ["history-restore"] + scope,
      desk().history?.said == "История возвращена: 812 коммитов.", engine.surveys() == surveys + 1
    else { throw AppError("История возвращена не так: \(desk().history?.said ?? "нет ответа")") }
    engine.cut = false
    print(
      "The plan named exactly the ticked rows with its flags and cautions; a blocker held the confirmation; the run used the shown token, the store was packed and journaled; refusals arrived word for word and a stale survey was read again."
    )
  }
}
