import AppKit
import SwiftUI

extension NativeContracts {
  /// What arrives late or not at all. A read under way when a run ends is replaced by a new
  /// one, so the board never shows rows already in the Trash. A ticked row that went is dropped
  /// at the next survey. An engine that stays
  /// silent after the stop may be ended outright, and a quit ends with it.
  @MainActor static func testBoardLate(_ store: Store, engine: TrimStub, folder: URL) async throws {
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func asked() async throws { try await until { board.sheet?.asking == false } }
    func ended() async throws { try await until { board.running == nil && store.busy == nil } }
    func clear() {
      board.edit("harbor") { desk in
        for id in desk.cut.union(desk.unlock) { desk.drop(id) }
        desk.preset = nil
      }
    }
    /// «Сжать» ticked and its plan on screen, without a snapshot.
    func open() async throws {
      try await settled(board)
      if desk().cut != Set(TrimStub.squeeze) {
        clear()
        board.choose(.squeeze, in: "harbor")
      }
      store.reviewBoard(harbor)
      try await asked()
      board.setSnapshot(false)
      try await asked()
      guard board.sheet?.plan?.token != nil else { throw AppError("Нет плана для запуска") }
    }

    // A run confirmed while a read is under way: the answer of that read, made before the run,
    // is discarded, and the read after the run shows the disk as it is now.
    try await settled(board)
    engine.follows = true
    engine.tailsPace = 1500
    engine.pace = 20
    clear()
    board.choose(.squeeze, in: "harbor")
    store.refreshBoard(harbor)
    try await until { desk().reading }
    store.reviewBoard(harbor)
    try await asked()
    board.setSnapshot(false)
    try await asked()
    store.confirmBoard()
    try await until { store.busy != nil }
    try await ended()
    guard board.sheet?.receipt?.finished == true else { throw AppError("Запуск не дошёл до конца") }
    try await settled(board)
    guard desk().known["r-target"] == nil, desk().known["a-desk"] == nil,
      desk().known["r-modules"] == nil
    else { throw AppError("После запуска разбор показал строки, которые уже в Корзине") }
    board.close()
    (engine.follows, engine.tailsPace, engine.gone) = (false, 0, [])
    store.refreshBoard(harbor)
    try await settled(board)

    // A ticked row went: its tick comes off. An opened lock that fell out of a group cut short
    // cannot be looked at again and goes too; one outside the folder that is still there stays.
    clear()
    board.toggle("a-desk", in: "harbor")
    board.unlock("l-media", in: "harbor")
    board.unlock("t-config", in: "harbor")
    engine.gone = ["a-desk", "l-media"]
    store.refreshBoard(harbor)
    try await settled(board)
    guard !desk().cut.contains("a-desk"), !desk().unlock.contains("l-media"),
      desk().unlock.contains("t-config"), desk().dropped == 2
    else { throw AppError("Исчезнувшая отметка или открытый замок остались после нового разбора") }
    engine.gone = []
    store.refreshBoard(harbor)
    try await settled(board)

    // An engine that hangs in a step and heeds no stop: past the grace the sheet offers to end
    // it outright, and the run ends as interrupted.
    board.grace = .milliseconds(300)
    var killed = 0
    board.kill = { killed += 1 }
    try await open()
    engine.hang = true
    store.confirmBoard()
    try await until { board.running?.at != nil }
    board.stop()
    try await until { board.running?.overdue == true }
    try await render(
      PlanSheet(store: store, board: board), to: folder.appendingPathComponent("board-overdue.png"),
      appearance: .darkAqua, size: NSSize(width: 560, height: 460))
    board.abandon()
    try await ended()
    guard killed == 1, board.sheet?.failure == Board.interrupted, board.sheet?.receipt == nil else {
      throw AppError("Зависший движок не прерван: \(board.sheet?.failure ?? "нет ответа")")
    }
    engine.release()
    board.close()

    // Quitting while it hangs waits no longer than the same grace.
    try await open()
    engine.hang = true
    store.confirmBoard()
    try await until { board.running?.at != nil }
    var quit = false
    board.quit { quit = true }
    try await until { quit }
    guard quit, killed == 2, board.running == nil else {
      throw AppError("Выход ждал зависший движок дольше срока")
    }
    try await ended()
    engine.release()
    board.close()
    board.grace = .seconds(20)
    board.kill = Engine.killStopped
    try await settled(board)
    print(
      "A read under way when a run ended was replaced, a vanished tick came off, and a silent engine was ended outright, also on quitting."
    )
  }
}
