import AppKit
import SwiftUI

extension NativeContracts {
  /// A request belongs to the terminal that asked. Another project's terminal can neither
  /// show it nor answer it, and a terminal in the background is still heard.
  @MainActor static func testAgentAsks(shot: URL) async throws {
    let fm = FileManager.default
    let root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: root) }
    func desk(_ project: String, socket: String? = nil) throws -> AgentAsks.Desk {
      let dir = root.appendingPathComponent(project)
      try fm.createDirectory(at: dir, withIntermediateDirectories: true)
      return .init(project: project, socket: socket ?? "socket-" + project, dir: dir)
    }
    func ask(_ desk: AgentAsks.Desk, _ id: String) throws {
      try Data(#"{"id":"\#(id)","kind":"trash","tool":"trash","detail":"/fixture/old"}"#.utf8)
        .write(to: desk.dir.appendingPathComponent("desk.ask"))
    }
    func start(_ desk: AgentAsks.Desk) throws {
      try Data().write(to: desk.dir.appendingPathComponent("desk.started"))
    }
    func answer(_ desk: AgentAsks.Desk) -> [String: Any]? {
      (try? Data(contentsOf: desk.dir.appendingPathComponent("desk.answer"))).flatMap {
        try? JSONSerialization.jsonObject(with: $0) as? [String: Any]
      }
    }
    let defaults = UserDefaults.standard
    let access = defaults.string(forKey: "agentAccess")
    defaults.set("ask", forKey: "agentAccess")
    defer { defaults.set(access, forKey: "agentAccess") }

    let asks = AgentAsks()
    let a = try desk("a")
    let b = try desk("b")
    asks.follow(a)
    asks.follow(b)
    defer {
      asks.forget("a")
      asks.forget("b")
    }
    // A terminal whose dialog has not started cannot ask.
    try ask(a, "one")
    asks.poll()
    precondition(asks.waiting.isEmpty)
    try start(a)
    asks.poll()
    precondition(asks.waiting["a"]?.request.id == "one" && asks.waiting["a"]?.desk == a)
    // The owner opens project B, whose terminal has not started. A's request is not B's:
    // an answer given there reaches no folder and trusts no conversation.
    precondition(asks.waiting["b"] == nil)
    asks.answer("b", id: "one", allow: true, forConversation: true)
    precondition(answer(a) == nil && answer(b) == nil && asks.waiting["a"] != nil)
    try start(b)
    try ask(b, "two")
    asks.poll()
    precondition(
      asks.waiting["b"]?.request.id == "two" && answer(b) == nil,
      "Ответ в чужом терминале не должен давать доверие")
    // The answer for A, for the whole conversation, lands in A's folder only.
    asks.answer("a", id: "one", allow: true, forConversation: true)
    precondition(
      answer(a)?["id"] as? String == "one" && answer(a)?["allow"] as? Bool == true
        && answer(b) == nil && asks.waiting["a"] == nil && asks.waiting["b"] != nil)
    // The standing permission answers A's next request by itself, and B's stays a question.
    try fm.removeItem(at: a.dir.appendingPathComponent("desk.answer"))
    try ask(a, "three")
    asks.poll()
    precondition(
      answer(a)?["id"] as? String == "three" && asks.waiting["a"] == nil
        && asks.waiting["b"]?.request.id == "two" && answer(b) == nil)
    // A new terminal of the same project starts without the old one's permission.
    let renewed = try desk("a", socket: "socket-a-new")
    asks.follow(renewed)
    try fm.removeItem(at: a.dir.appendingPathComponent("desk.answer"))
    try ask(renewed, "four")
    asks.poll()
    precondition(asks.waiting["a"]?.desk == renewed && answer(renewed) == nil)
    // A withdrawn request leaves the board, and nothing is written for it afterwards.
    try fm.removeItem(at: b.dir.appendingPathComponent("desk.ask"))
    asks.poll()
    asks.answer("b", id: "two", allow: true)
    precondition(asks.waiting["b"] == nil && answer(b) == nil)
    // The board watches by itself: a request appears with no page polling for it.
    try ask(b, "five")
    for _ in 0..<40 where asks.waiting["b"] == nil { try await Task.sleep(for: .milliseconds(50)) }
    precondition(asks.waiting["b"]?.request.id == "five", "Фоновый запрос потерян")

    // On screen: the project in the background wears a mark, and the deck names it.
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let store = Fixture.store(Fixture.Engine(), folder: temp)
    store.report = Fixture.report
    store.terminals.asks.follow(.init(project: "atlas", socket: "socket-atlas", dir: b.dir))
    defer { store.terminals.asks.forget("atlas") }
    store.terminals.asks.poll()
    precondition(store.terminals.asks.waiting["atlas"]?.request.id == "five")
    try await render(
      Inventory(store: store, destination: .project("harbor"), tab: .cleanup), to: shot,
      appearance: .darkAqua, size: NSSize(width: 1160, height: 740))
    print(
      "An agent's request stayed with its terminal: no card and no answer in another project, and a background request was heard."
    )
  }

  /// A request to move several objects lists every one of them with its lock and cautions
  /// under a count that never scrolls away. A command still shows its text.
  @MainActor static func testApprovalRows(folder: URL) async throws {
    let paths = (1...12).map { "/Users/dev/Work/atlas/.runtime/cache-\($0)" }
    let rows = paths.enumerated().map { index, path in
      #"{"path":"\#(path)","locked":\#(index % 3 == 0),"cautions":\#(index == 3 ? #"["Изменён сегодня."]"# : "[]")}"#
    }
    let moving = Data(
      #"{"id":"m1","kind":"trash","tool":"trash","detail":"\#(paths.joined(separator: "\\n"))","note":"Старые кэши проекта.","unlock":true,"items":[\#(rows.joined(separator: ","))]}"#
        .utf8)
    let move = try JSONDecoder().decode(AgentAsk.self, from: moving)
    guard let items = move.items, items.count == 12,
      items.filter({ $0.locked == true }).count == 4,
      items[3].cautions == ["Изменён сегодня."], items[1].cautions == [],
      ApprovalCard.summary(items) == "Объектов: 12, под замком: 4"
    else { throw AppError("Строки запроса агента не прочитаны") }
    let command = try JSONDecoder().decode(
      AgentAsk.self,
      from: Data(#"{"id":"c1","kind":"command","tool":"bash","detail":"docker volume prune"}"#.utf8)
    )
    precondition(command.items == nil && command.detail == "docker volume prune")
    // The same payload reaches the owner through the terminal's desk.
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }
    try Data().write(to: dir.appendingPathComponent("desk.started"))
    try moving.write(to: dir.appendingPathComponent("desk.ask"))
    let asks = AgentAsks()
    asks.follow(.init(project: "atlas", socket: "s", dir: dir))
    defer { asks.forget("atlas") }
    asks.poll()
    precondition(asks.waiting["atlas"]?.request.items?.count == 12, "Запрос со строками потерян")
    for (name, ask) in [("approval-rows", move), ("approval-command", command)] {
      try await render(
        ApprovalCard(ask: ask) { _, _ in }.frame(maxHeight: .infinity, alignment: .top)
          .nightWater(Theme.trench),
        to: folder.appendingPathComponent(name + ".png"), appearance: .darkAqua,
        size: NSSize(width: 720, height: 330))
    }
    print("The approval card listed 12 objects, 4 of them locked, and kept a command as text.")
  }

  /// The dialog list reads only the newest journals, newest first.
  @MainActor static func testDialogJournals() throws {
    let fm = FileManager.default
    let folder = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: folder) }
    let home = folder.appendingPathComponent("Dialogs/atlas", isDirectory: true)
    try fm.createDirectory(at: home, withIntermediateDirectories: true)
    let extra = 3
    for number in 0..<(SavedDialog.shown + extra) {
      let at = 1_780_000_000 + number * 60
      let file = home.appendingPathComponent("dialog-\(number).jsonl")
      try Data(
        """
        {"kind":"dialog","at":\(at),"agent":"claude"}
        {"kind":"question","text":"Вопрос \(number)"}

        """.utf8
      ).write(to: file)
      try fm.setAttributes(
        [.modificationDate: Date(timeIntervalSince1970: Double(at))], ofItemAtPath: file.path)
    }
    let dialogs = SavedDialog.recent(in: folder, project: "atlas")
    precondition(
      dialogs.count == SavedDialog.shown
        && dialogs.first?.title == "Вопрос \(SavedDialog.shown + extra - 1)"
        && dialogs.last?.title == "Вопрос \(extra)",
      "Список диалогов должен читать только свежие журналы")
    print(
      "The dialog list read the newest \(SavedDialog.shown) journals of \(SavedDialog.shown + extra)."
    )
  }
}
