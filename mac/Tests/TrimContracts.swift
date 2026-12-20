import AppKit
import SwiftUI

extension NativeContracts {
  /// The board of a project through a stubbed engine. It is the tab a project opens on; the
  /// survey is asked once per project and inventory shape, with the tails in the same call; the chips,
  /// the group ticks and the row ticks are pressed as the owner presses them; odd answers
  /// decode. The plans, the runs, the changes between surveys and the screens follow.
  @MainActor static func testBoard(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    let store = engine.store(temp)
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let atlas = store.index.projects.first { $0.id == "atlas" }!
    let scope = try store.scopeArgs(harbor) + ["--config", temp.path]
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func press(_ id: String, in host: NSView) async throws {
      try await until { button(id, in: host)?.isEnabled == true }
      guard let control = button(id, in: host), control.isEnabled else {
        throw AppError("Нет кнопки \(id) или она выключена")
      }
      control.performClick(nil)
      try await Task.sleep(for: .milliseconds(40))
    }

    // 1. A project opens on «Разбор». The survey is asked once per project and inventory shape,
    // with the tails in the same call: the board appears once, complete.
    precondition(
      Navigation(route: .project("harbor")).tab == .board, "Проект открылся не на разборе")
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 1200),
      styleMask: [.borderless],
      backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await until { desk().survey != nil }
    let first: [[String]] = engine.calls.filter { $0.first == "survey" }
    guard desk().survey?.groups.last?.id == "tails", first == [["survey"] + scope + ["--tails"]]
    else { throw AppError("Разбор пришёл не одним вызовом с хвостами: \(engine.calls)") }
    try await settled(board)
    try await until { button("board-preset-squeeze", in: host) != nil }
    store.openBoard(harbor)
    store.openBoard(atlas)
    try await settled(board, "atlas")
    guard button("board-preset-squeeze", in: host) != nil, engine.surveys() == 1,
      engine.surveys("atlas") == 1
    else { throw AppError("Разбор спрошен не один раз на проект: \(engine.calls)") }
    store.report = Fixture.report
    try await until { engine.surveys() == 2 }
    try await settled(board)
    guard engine.surveys() == 2 else {
      throw AppError("Новая форма отчёта не перечитала разбор: \(engine.surveys())")
    }

    // 2. The chips, the group ticks and the row ticks, pressed. A chip ticks exactly its preset
    // and clears it on a second press; a group's tick takes only free rows; a locked row opens
    // only on its own press; a held row never goes; a child of a ticked parent is not toggled.
    try await press("board-preset-squeeze", in: host)
    guard desk().cut == Set(TrimStub.squeeze), desk().unlock.isEmpty,
      board.active("harbor") == .squeeze
    else { throw AppError("«Сжать» отметил не свой набор: \(desk().cut.sorted())") }
    // Eight rows under lock are the owner's to decide; the cut of the history is not one.
    let locked = ["w-wip", "a-claude", "a-codex", "b-dumps", "b-backups", "b-nested", "l-media"]
    let weight = (locked + ["t-config"]).compactMap { TrimStub.known[$0]?["bytes"] as? Int64 }
    let note =
      "Под замком осталось 8 строк на \(Wording.size(weight.reduce(0, +))): их решаете вы."
    guard board.lockNote("harbor") == note else {
      throw AppError("Строка о замках не та: \(board.lockNote("harbor") ?? "нет")")
    }
    try await press("board-preset-squeeze", in: host)
    guard desk().cut.isEmpty, board.active("harbor") == nil, board.lockNote("harbor") == nil else {
      throw AppError("Второе нажатие «Сжать» не сняло выбор")
    }
    try await press("board-preset-code", in: host)
    guard desk().cut == Set(TrimStub.code + ["t-cache"]) else {
      throw AppError("«Только код» отметил не свой набор: \(desk().cut.sorted())")
    }
    try await press("board-preset-code", in: host)
    try await press("board-group-backups", in: host)
    guard desk().cut == ["b-old"], board.groupTick("backups", in: "harbor") == .all else {
      throw AppError("Галочка группы взяла не только свободные строки: \(desk().cut.sorted())")
    }
    board.toggle("b-dumps", in: "harbor")
    guard desk().cut == ["b-old"] else { throw AppError("Строка под замком отмечена без замка") }
    board.unlock("b-dumps", in: "harbor")
    guard desk().cut == ["b-old", "b-dumps"], desk().unlock == ["b-dumps"],
      board.tick("b-dumps", in: "harbor") == .all
    else { throw AppError("Замок открылся не нажатием на свою строку") }
    board.toggle("b-dumps", in: "harbor")
    guard desk().cut == ["b-old"], desk().unlock.isEmpty else {
      throw AppError("Снятая галочка не закрыла замок")
    }
    for id in ["w-release", "l-live", "d-pg"] {
      board.toggle(id, in: "harbor")
      board.unlock(id, in: "harbor")
    }
    guard desk().cut == ["b-old"], board.groupTick("docker", in: "harbor") == nil else {
      throw AppError("Удержанная строка отметилась или у Docker есть галочка")
    }
    try await press("board-group-backups", in: host)
    guard desk().cut.isEmpty else { throw AppError("Галочка группы не сняла свои строки") }
    await store.unfoldBoard(harbor, row: "l-output")
    guard desk().listings["l-output"]?.rows.count == 4,
      engine.calls.last == ["survey"] + scope + ["--inside", "l-output"]
    else { throw AppError("Папка раскрыта не так: \(engine.calls.last ?? [])") }
    board.fold("local", in: "harbor")
    try await press("board-row-o-runs", in: host)
    guard board.tick("l-output", in: "harbor") == .some else {
      throw AppError("Отмеченная часть папки не сделала её отмеченной частично")
    }
    try await press("board-row-l-output", in: host)
    guard desk().cut == ["l-output"], board.tick("o-runs", in: "harbor") == .taken,
      button("board-row-o-runs", in: host)?.isEnabled == false
    else { throw AppError("Отмеченная папка не взяла свои части: \(desk().cut.sorted())") }
    board.toggle("o-runs", in: "harbor")
    guard desk().cut == ["l-output"] else {
      throw AppError("Часть отмеченной папки снята отдельно")
    }
    // A locked or held child keeps its ticked folder in place, and says so.
    guard let keys = desk().row("o-keys"), let live = desk().row("o-live"),
      BoardText.under(keys).hasPrefix("Под замком: папка выше останется"),
      BoardText.under(live) == "Держит папку выше: она останется"
    else { throw AppError("Под запертой частью отмеченной папки сказано не то") }
    await store.unfoldBoard(harbor, row: "l-live")
    guard
      desk().refusals["l-live"]
        == "Строку «data/live» нельзя раскрыть: Файл открыт работающим процессом: postgres."
    else { throw AppError("Отказ раскрыть строку не дошёл до строки: \(desk().refusals)") }
    board.toggle("l-output", in: "harbor")
    board.fold("local", in: "harbor")

    // 6. Every number may be null, an unknown group and unknown fields do not break the answer.
    let raw = #"""
      {"project":"atlas","bytes":null,"future":{"x":1},"stays":{"bytes":null,"untracked":null},
       "groups":[{"id":"vault-x","bytes":null,"note":"new","rows":[
         {"id":"z1","title":"Снимки","state":"frozen","bytes":null,"extra":[1,2]}]}],
       "presets":{"squeeze":[]}}
      """#
    let odd = try JSONDecoder.wire.decode(Survey.self, from: Data(raw.utf8))
    let plan = try JSONDecoder.wire.decode(
      TrimPlan.self, from: Data(#"{"steps":[{"kind":"part","effect":"В Корзину."}],"x":1}"#.utf8))
    let receipt = try JSONDecoder.wire.decode(
      TrimReceipt.self, from: Data(#"{"moved":[{"source":"/x","trash":null}],"later":true}"#.utf8))
    guard let row = odd.groups.first?.rows.first, odd.groups[0].id == "vault-x", row.state == .held,
      row.bytes == nil, row.cautions.isEmpty, odd.presets?.code == [], odd.git == nil,
      odd.stays?.untracked == nil, BoardText.title("vault-x") == "vault-x",
      BoardText.line("vault-x") == nil, Board.text(nil) == "—",
      plan.weight == Board.Weight(bytes: nil, partial: true), plan.token == nil,
      plan.blockers.isEmpty, plan.cautions.isEmpty, plan.steps[0].trash == nil,
      receipt.moved.count == 1, receipt.freed == nil, receipt.kept.isEmpty, receipt.finished
    else { throw AppError("Ответ с пустыми размерами или новыми полями прочитан не так") }
    // The receipt's Git store: a cut kept on the server, one whose check failed, a run not done.
    func decoded(_ json: String) throws -> TrimReceipt {
      try JSONDecoder.wire.decode(TrimReceipt.self, from: Data(json.utf8))
    }
    let server = try decoded(
      #"{"done":true,"freed":1590000000,"history":{"compact":null,"shallow":{"way":"remote","before":1900000000,"after":310000000,"commits_before":1204,"snapshots":[],"checked":true}}}"#
    )
    let archived = try decoded(
      #"{"done":false,"stopped":null,"history":{"shallow":{"way":"bundle","before":null,"after":310000000,"commits_before":1204,"snapshots":["4f2a9c1e00"],"checked":false}}}"#
    )
    let commits = "Прежние " + 1204.formatted(.number.locale(Wording.locale)) + " коммита"
    let cutLine =
      "История обрезана до последнего снимка: \(Wording.size(1_900_000_000)) → \(Wording.size(310_000_000)). "
      + commits + " остались на сервере. Их вернёт кнопка «Вернуть историю» в группе «История Git»."
    guard PlanReceipt.history(server) == [cutLine], server.finished,
      PlanReceipt.unchecked(server) == nil,
      PlanReceipt.history(archived).isEmpty, !archived.finished,
      PlanReceipt.unchecked(archived)?.lines.first == commits
        + " сохранены в архиве, снимок 4f2a9c1e.",
      PlanReceipt.outcome(archived).title == "Выполнено не всё.",
      PlanReceipt.outcome(archived).failed
    else {
      throw AppError("Квитанция с историей Git прочитана не так: \(PlanReceipt.history(server))")
    }
    guard let scratch = desk().row("l-scratch"), scratch.bytes == nil,
      Board.text(scratch.bytes) == "—"
    else { throw AppError("Неизмеренный размер показан не прочерком") }
    // A byte counts once, in the group of the innermost row: the group line shows the engine's
    // figure, not the sum of its rows.
    let group = { (id: String) -> String in
      let group = desk().survey?.groups.first { $0.id == id }
      return Board.text(Board.Weight(bytes: group?.bytes, partial: group?.bytesAtLeast == true))
    }
    // A group with a row of no size is what is known, at least.
    guard group("backups") == Wording.size(8_108_400_000),
      group("local") == "≥ " + Wording.size(40_200_000_000),
      desk().row("b-nested")?.parent == "l-local"
    else { throw AppError("Группа показала не свою долю: \(String(describing: group("backups")))") }

    try await testBoardChanges(store, engine: engine, host: host, folder: folder)
    window.orderOut(nil)
    window.contentView = nil
    try await testBoardPlans(store, engine: engine, scope: scope, folder: folder)
    try await testBoardRuns(store, engine: engine, folder: folder)
    try await testBoardLate(store, engine: engine, folder: folder)
    try await testBoardGallery(store, engine: engine, folder: folder)
    try await testBoardNotes(folder: folder)
    try await testWholeChecked(folder: folder)
    print(
      "The board opened first and read each project once per shape with its tails in one call; chips, group ticks, locks and folders ticked what the engine allows; plans, runs, stops, refusals, the whole project and the history went through the engine as shown."
    )
  }
}
