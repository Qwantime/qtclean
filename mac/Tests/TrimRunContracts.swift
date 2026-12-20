import AppKit
import SwiftUI

extension NativeContracts {
  /// Runs as the owner meets them. A stop during the snapshot removes nothing, a stop during
  /// the steps finishes the step in hand, and the sheet shows the engine's receipt either way;
  /// a run that ended without one says so and the board is read again. A sheet dismissed
  /// mid-run leaves the deck, the chips and the ticks off and opens no second plan; quitting
  /// waits for the receipt; a new inventory waits for the sheet, and a plan asked with an old
  /// scan is asked again with the scan of the moment.
  @MainActor static func testBoardRuns(_ store: Store, engine: TrimStub, folder: URL) async throws {
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let smallest = NSSize(width: 560, height: 460)
    func asked() async throws { try await until { board.sheet?.asking == false } }
    func ended() async throws { try await until { board.running == nil && store.busy == nil } }
    /// «Сжать» ticked and its plan on screen, with or without a snapshot.
    func open(snapshot: Bool) async throws {
      try await settled(board)
      if desk().cut != Set(TrimStub.squeeze) { board.choose(.squeeze, in: "harbor") }
      store.reviewBoard(harbor)
      try await asked()
      if !snapshot {
        board.setSnapshot(false)
        try await asked()
      }
      guard board.sheet?.plan?.token != nil else { throw AppError("Нет плана для запуска") }
    }

    // A stop during the snapshot: nothing is removed, and the receipt says the run was stopped.
    engine.pace = 400
    try await open(snapshot: true)
    store.confirmBoard()
    try await until { board.running?.saving != nil }
    guard board.running?.inSnapshot == true, store.busy != nil else {
      throw AppError("Снимок не идёт или запуск не занял приложение")
    }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-running"), appearance: .darkAqua,
      size: smallest)
    board.stop()
    try await ended()
    guard let first = board.sheet?.receipt, first.stopped == "Операция прервана.", !first.changed,
      !first.finished
    else { throw AppError("Остановка снимка показана не так: \(board.sheet?.failure ?? "")") }
    board.close()
    try await settled(board)
    guard desk().cut == Set(TrimStub.squeeze) else {
      throw AppError("После запуска, который ничего не убрал, отметки пропали")
    }

    // A stop during the steps: the step in hand is finished, the receipt names what was done,
    // what never ran is listed, and the journal gets what went.
    try await open(snapshot: false)
    let plan = board.sheet?.plan
    // Each step takes longer than a render of the sheet.
    engine.pace = 1500
    store.confirmBoard()
    try await until { board.running?.at?.index == 2 }
    guard board.running?.inSnapshot == false else { throw AppError("Шаг не дошёл до листа") }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-running-step"),
      appearance: .darkAqua, size: smallest)
    board.stop()
    try await ended()
    engine.pace = 400
    guard let second = board.sheet?.receipt,
      second.stopped == "Остановлено по вашей команде после шага 2 из 6.",
      second.removed.count == 1, second.moved.count == 1,
      PlanReceipt.undone(plan, second).count == 4,
      store.history.contains(where: { $0.id == TrimStub.root + "/.claude/worktrees" })
    else {
      throw AppError(
        "Остановка между шагами показана не так: \(board.sheet?.receipt?.stopped ?? "")")
    }
    try await render(
      PlanSheet(store: store, board: board), to: shot("board-receipt-stopped"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 600))
    board.close()

    // A run the engine ended without a receipt: the sheet says so, and the board is read again.
    engine.silent = true
    try await open(snapshot: false)
    let read = engine.surveys()
    store.confirmBoard()
    try await until { board.running?.at != nil }
    board.stop()
    try await ended()
    try await settled(board)
    guard board.sheet?.failure == Board.interrupted, board.sheet?.receipt == nil,
      engine.surveys() == read + 1, store.freshness.wanted != nil
    else { throw AppError("Прерванный запуск без квитанции показан не так") }
    engine.silent = false
    board.close()

    // The sheet dismissed mid-run: no second plan opens, the board's controls are off, and the
    // receipt goes nowhere but the journal.
    try await open(snapshot: false)
    store.confirmBoard()
    try await until { board.running?.at != nil }
    board.sheet = nil
    store.reviewBoard(harbor)
    store.reviewWhole(harbor)
    board.toggle("b-old", in: "harbor")
    guard board.sheet == nil, !desk().cut.contains("b-old") else {
      throw AppError("Во время запуска открылся второй план или прошла отметка")
    }
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 900), styleMask: [.borderless],
      backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    try await until { button("board-confirm", in: host) != nil }
    let off = ["board-confirm", "board-preset-squeeze", "board-group-backups"].allSatisfy {
      button($0, in: host)?.isEnabled == false
    }
    window.orderOut(nil)
    window.contentView = nil
    guard off else { throw AppError("Во время запуска кнопки разбора нажимаются") }
    let journal = store.history.count
    try await ended()
    guard board.sheet == nil, store.history.count > journal else {
      throw AppError("Квитанция закрытого листа попала не туда")
    }

    // Quitting while a plan runs waits for its receipt; an idle board lets the app end at once.
    let ending = Ending()
    ending.store = store
    guard ending.applicationShouldTerminate(NSApp) == .terminateNow else {
      throw AppError("Без запуска выход задержан")
    }
    try await open(snapshot: false)
    store.confirmBoard()
    try await until { board.running?.at != nil }
    var quit = false
    board.ending.append { quit = true }
    board.stop()
    try await ended()
    guard quit, board.sheet?.receipt?.stopped?.hasPrefix("Остановлено по вашей команде") == true
    else { throw AppError("Выход не дождался квитанции") }
    board.close()

    // A new inventory waits while a sheet is open. A plan asked with a scan the engine no longer
    // has is refused, and asked again with the scan of the moment it answers.
    engine.pace = 20
    try await open(snapshot: false)
    let newer = Report(
      schema: 1, revision: "gallery", scanId: "gallery-scan-2", scannedAt: Fixture.now - 60,
      findings: Fixture.findings, warnings: [], projects: Fixture.projects)
    store.freshness.held = (Data("{}".utf8), newer, store.freshness.moves)
    store.settle()
    guard store.report?.scanId == "gallery-scan", store.freshness.held != nil else {
      throw AppError("Новый отчёт пришёл при открытом листе плана")
    }
    store.freshness.held = nil
    engine.scan = "gallery-scan-2"
    board.ask()
    try await asked()
    guard board.sheet?.failure == "Отчёт сменился. Повторите действие." else {
      throw AppError("Старый отчёт не отказан: \(board.sheet?.failure ?? "")")
    }
    store.report = newer
    await board.askAgain()
    try await asked()
    guard board.sheet?.plan?.token != nil, engine.last("trim-plan").args.contains("gallery-scan-2")
    else { throw AppError("План не запрошен с отчётом этой минуты") }
    board.close()
    engine.scan = "gallery-scan"
    store.report = Fixture.report
    store.openBoard(harbor)
    try await settled(board)
    try await testEngineStops()
    print(
      "Stops during the snapshot and between steps ended with the engine's receipt; a run without one said so; a dismissed sheet left the board off; quitting waited; a newer inventory waited for the sheet and an old scan was asked again."
    )
  }

  /// The real streaming runner with a stand-in process: what it prints after it was asked to
  /// stop is still the answer, and an input it does not read is its refusal, not the app's end.
  @MainActor static func testEngineStops() async throws {
    let shell = URL(fileURLWithPath: "/bin/sh")
    let script =
      #"trap 'echo "{\"stopped\":\"на шаге\"}"; exit 0' TERM; sleep 5 >/dev/null 2>&1 & wait"#
    let stopped = Task {
      try await Engine.stream(["-c", script], using: shell, input: nil) { _ in }
    }
    try await Task.sleep(for: .milliseconds(300))
    stopped.cancel()
    let said = String(decoding: try await stopped.value, as: UTF8.self)
    guard said.contains("на шаге") else { throw AppError("Ответ после остановки потерян: \(said)") }
    let large = Data(repeating: 0x7B, count: 200_000)
    let read = try await Engine.stream(
      ["-c", "cat >/dev/null; echo ok"], using: shell, input: large
    ) { _ in }
    guard String(decoding: read, as: UTF8.self) == "ok\n" else {
      throw AppError("Большой ввод не дошёл целиком")
    }
    do {
      _ = try await Engine.stream(
        ["-c", "head -c 10 >/dev/null; echo ok"], using: shell, input: large
      ) { _ in }
      throw AppError("Непрочитанный ввод сошёл за ответ")
    } catch let error as AppError where error.errorDescription?.hasPrefix("Ядро не приняло") == true
    {}
  }
}
