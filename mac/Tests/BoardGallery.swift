import AppKit
import SwiftUI

extension NativeContracts {
  /// The board's screens: ready with «Сжать» chosen, groups unfolded with an opened lock, held
  /// rows and a locked backup inside a ticked folder, a narrow window, and a project with
  /// nothing to take.
  @MainActor static func testBoardGallery(_ store: Store, engine: TrimStub, folder: URL)
    async throws
  {
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let notes = store.index.projects.first { $0.id == "notes" }!
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let large = NSSize(width: 1160, height: 740)
    let small = NSSize(width: 730, height: 490)
    precondition(
      board.sheet == nil && board.running == nil, "Лист плана открыт до снимков страницы")

    engine.cut = false
    store.report = Fixture.report
    store.openBoard(harbor)
    try await settled(board)
    board.edit("harbor") { desk in
      for id in desk.cut.union(desk.unlock) { desk.drop(id) }
      desk.open = []
    }
    board.choose(.squeeze, in: "harbor")
    try await render(
      Inventory(store: store, destination: .project("harbor")), to: shot("project-board"),
      appearance: .darkAqua, size: large)
    try await render(
      Inventory(store: store, destination: .project("harbor")), to: shot("project-board-narrow"),
      appearance: .darkAqua, size: small)

    // Groups unfolded, a folder in one of them, a lock opened, rows the engine holds, and a
    // backup under lock inside a ticked folder of another group.
    engine.cut = true
    store.report = Fixture.report
    store.openBoard(harbor)
    try await settled(board)
    for group in ["worktrees", "backups", "local"] { board.fold(group, in: "harbor") }
    await store.unfoldBoard(harbor, row: "l-output")
    board.unlock("w-wip", in: "harbor")
    board.toggle("o-runs", in: "harbor")
    board.toggle("l-local", in: "harbor")
    guard
      board.desks["harbor"]?.open.isSuperset(of: ["worktrees", "backups", "local", "l-output"])
        == true, board.tick("b-nested", in: "harbor") == .taken
    else { throw AppError("Группы разбора не раскрылись") }
    try await render(
      Inventory(store: store, destination: .project("harbor")), to: shot("project-board-open"),
      appearance: .darkAqua, size: NSSize(width: 1160, height: 1560))

    store.openBoard(notes)
    try await settled(board, "notes")
    try await render(
      Inventory(store: store, destination: .project("notes")), to: shot("project-board-empty"),
      appearance: .darkAqua, size: large)
    engine.cut = false
    print("The board's screens rendered: ready, unfolded, narrow and empty.")
  }
}
