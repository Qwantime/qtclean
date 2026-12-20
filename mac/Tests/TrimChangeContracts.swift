import AppKit
import SwiftUI

extension NativeContracts {
  /// The sums the board shows and what a new survey does to the owner's choice. A row of the
  /// Git store adds nothing and causes no «≥»; a row without a size does, and the deck's figure
  /// and its button agree. A tick stays only on a row still there and still free, an opened lock
  /// only on a row locked for the same reason, and the board says how many it took off. A ticked
  /// row the board no longer shows still counts. The deck's button is pressed in `host`.
  @MainActor static func testBoardChanges(
    _ store: Store, engine: TrimStub, host: NSView, folder: URL
  ) async throws {
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func clear() {
      for id in desk().cut.union(desk().unlock) {
        board.edit("harbor") { $0.drop(id) }
      }
    }
    func deck() -> String { button("board-confirm", in: host)?.title ?? "нет кнопки" }
    let target = Wording.size(41_200_000_000)

    // «≥» only for a row outside the Git store that has no size.
    board.toggle("h-compact", in: "harbor")
    board.toggle("r-target", in: "harbor")
    try await until { deck() == "Убрать выбранное · " + target }
    guard deck() == "Убрать выбранное · " + target,
      board.going("harbor").weight == Board.Weight(bytes: 41_200_000_000)
    else { throw AppError("Строка Git прибавила размер или «≥»: \(deck())") }
    board.toggle("l-scratch", in: "harbor")
    try await until { deck() == "Убрать выбранное · ≥ " + target }
    guard board.going("harbor").weight == Board.Weight(bytes: 41_200_000_000, partial: true) else {
      throw AppError("Строка без размера не дала «≥»: \(deck())")
    }
    // The header's figure: «Сжать» packs the store and loses nothing; its rows all have sizes.
    let squeeze = TrimStub.squeeze.compactMap { TrimStub.known[$0]?["bytes"] as? Int64 }
    guard board.squeeze("harbor") == Board.Weight(bytes: squeeze.reduce(0, +)) else {
      throw AppError(
        "Цифра «можно убрать без потерь» не та: \(String(describing: board.squeeze("harbor")))")
    }
    clear()
    // The cut of the history is no lock that remains to go: with every other lock opened, the
    // line about locks is gone.
    board.choose(.squeeze, in: "harbor")
    let sized = ["w-wip", "a-claude", "a-codex", "b-dumps", "b-backups", "b-nested", "l-media"]
    for id in sized { board.unlock(id, in: "harbor") }
    guard
      board.lockNote("harbor")
        == "Под замком осталась 1 строка на \(Wording.size(90_000_000)): их решаете вы."
    else { throw AppError("Строка о замке: \(board.lockNote("harbor") ?? "нет")") }
    board.unlock("t-config", in: "harbor")
    guard board.lockNote("harbor") == nil else {
      throw AppError("Обрезка истории посчитана среди замков: \(board.lockNote("harbor") ?? "")")
    }
    clear()

    // Between two surveys: a free row becomes locked, an opened lock gets another reason, a
    // ticked row of a group shown whole goes. Their ticks come off; the others stay.
    board.toggle("b-old", in: "harbor")
    board.unlock("b-dumps", in: "harbor")
    board.toggle("a-desk", in: "harbor")
    board.toggle("r-next", in: "harbor")
    board.unlock("w-wip", in: "harbor")
    engine.changes = [
      "b-old": ("locked", "Внутри настройки или ключи: migration/backups-old/.env."),
      "b-dumps": ("locked", "Здесь лежит архив или папка QtClean."),
    ]
    engine.gone = ["a-desk"]
    store.refreshBoard(harbor)
    try await until { desk().reading }
    try await settled(board)
    guard desk().cut == ["r-next", "w-wip"], desk().unlock == ["w-wip"], desk().dropped == 3 else {
      throw AppError(
        "Отметки перенесены не так: \(desk().cut.sorted()) \(desk().unlock.sorted()) \(desk().dropped)"
      )
    }
    engine.changes = [:]
    engine.gone = []
    clear()
    // A ticked row that falls beyond what its group shows is kept and still counted.
    board.toggle("l-output", in: "harbor")
    engine.gone = ["l-output"]
    store.refreshBoard(harbor)
    try await until { desk().reading }
    try await settled(board)
    guard desk().cut == ["l-output"], desk().dropped == 0, board.going("harbor").count == 1,
      board.going("harbor").weight == Board.Weight(bytes: 28_400_000_000)
    else { throw AppError("Отмеченная строка за пределами списка потерялась: \(desk().cut)") }
    engine.gone = []
    clear()
    store.refreshBoard(harbor)
    try await until { desk().reading }
    try await settled(board)

    // A folder unfolded once that went since stands in the way of no plan for another row:
    // the plan names only the folders a ticked row lies in.
    await store.unfoldBoard(harbor, row: "l-output")
    board.toggle("r-target", in: "harbor")
    guard board.choice("harbor", snapshot: false)?.inside == [] else {
      throw AppError("В план попала раскрытая папка без отметок внутри")
    }
    board.toggle("o-runs", in: "harbor")
    guard board.choice("harbor", snapshot: false)?.inside == ["l-output"] else {
      throw AppError("План не назвал папку отмеченной строки")
    }
    clear()
    board.fold("l-output", in: "harbor")
    print(
      "Sums ignored the Git store's rows and marked unknown sizes; ticks survived a new survey only on unchanged rows, and only folders a ticked row lies in reached the plan."
    )
  }
}
