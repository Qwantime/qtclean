import AppKit
import SwiftUI

extension NativeContracts {
  /// `desk.proposal` beside a terminal's desk shows on the project's board as the agent's
  /// card: its rows are what the survey has, accepting ticks free rows only, a proposal for
  /// another scan is stale and cannot be accepted, and «Скрыть» gives the board back.
  @MainActor static func testAgentProposal(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let dir = temp.appendingPathComponent("desk-harbor")
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    let store = engine.store(temp)
    let (board, asks) = (store.board, store.terminals.asks)
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    store.openBoard(harbor)
    try await settled(board)
    func propose(scan: String) throws {
      let body = #"""
        {"schema":1,"at":1797636544,"project":"harbor","scan":"\#(scan)",
         "note":"Сборки и зависимости вернёт сборка. Медиа под замком: исходники съёмок уже на сервере студии.",
         "cut":[{"id":"r-target","reason":"Вернёт cargo build.","state":"free"},
                {"id":"r-modules","reason":"Вернёт npm install.","state":"free"},
                {"id":"l-media","reason":"Исходники съёмок лежат на сервере студии.","state":"locked"},
                {"id":"d-pg","reason":"Том больше не нужен.","state":"held"},
                {"id":"zz-unknown","reason":"Строки нет.","state":"free"}],
         "leave":[{"id":"b-backups","reason":"Единственная копия базы: оставить."}]}
        """#
      try Data(body.utf8).write(to: dir.appendingPathComponent("desk.proposal"), options: .atomic)
    }
    try Data().write(to: dir.appendingPathComponent("desk.started"))
    try propose(scan: "gallery-scan")
    asks.follow(.init(project: "harbor", socket: "socket-harbor", dir: dir))
    defer { asks.forget("harbor") }
    asks.poll()
    try await until { asks.proposals["harbor"]?.scan == "gallery-scan" }
    guard case .agent(let given, let proposal, let stale)? = store.judgement(harbor),
      !stale, given.note?.hasPrefix("Сборки") == true,
      proposal.cut == ["r-target", "r-modules", "l-media"], proposal.dropped == 2,
      proposal.leave == ["b-backups"], let media = board.desks["harbor"]?.row("l-media"),
      proposal.mark(media, opened: false).line
        == "Агент советует открыть: Исходники съёмок лежат на сервере студии."
    else { throw AppError("Предложение агента не дошло до разбора: \(asks.proposals)") }
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 1300),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    for group in ["rebuild", "local", "backups"] { board.fold(group, in: "harbor") }
    try await render(
      Inventory(store: store, destination: .project("harbor")),
      to: shot(folder, "project-board-agent"), appearance: .darkAqua,
      size: NSSize(width: 1160, height: 1300))
    try await press("proposal-accept", in: host)
    guard board.desks["harbor"]?.cut == ["r-target", "r-modules"],
      board.desks["harbor"]?.unlock.isEmpty == true
    else { throw AppError("Предложение агента отметило не только свободные строки") }

    // A proposal for another scan is stale: it says so and cannot be accepted.
    board.edit("harbor") { desk in for id in desk.cut { desk.drop(id) } }
    try propose(scan: "older-scan")
    asks.poll()
    try await until { asks.proposals["harbor"]?.scan == "older-scan" }
    try await Task.sleep(for: .milliseconds(80))
    guard case .agent(_, _, let old)? = store.judgement(harbor), old,
      button("proposal-accept", in: host)?.isEnabled == false
    else { throw AppError("Предложение к прежнему состоянию проекта можно принять") }
    // «Скрыть»: the board goes back to the quick look until the agent proposes anew.
    asks.hidden["harbor"] = asks.proposals["harbor"]
    if case .agent? = store.judgement(harbor) {
      throw AppError("Скрытое предложение осталось на разборе")
    }
    try propose(scan: "gallery-scan")
    asks.poll()
    try await until { asks.proposals["harbor"]?.scan == "gallery-scan" }
    guard case .agent? = store.judgement(harbor) else {
      throw AppError("Новое предложение агента не показано после скрытого")
    }
    // 11. Of a long proposal 200 rows are taken; one over 256 KB is not read at all.
    let rows = (0..<300).map { #"{"id":"x-\#($0)","reason":"Строка \#($0).","state":"free"}"# }
    try Data(
      #"{"schema":1,"project":"harbor","scan":"long-scan","cut":[\#(rows.joined(separator: ","))]}"#
        .utf8
    ).write(to: dir.appendingPathComponent("desk.proposal"), options: .atomic)
    asks.poll()
    try await until { asks.proposals["harbor"]?.scan == "long-scan" }
    guard asks.proposals["harbor"]?.cut.count == 200 else {
      throw AppError("Из длинного предложения взято не 200 строк")
    }
    let note = String(repeating: "ж", count: 150_000)
    try Data(#"{"project":"harbor","scan":"huge-scan","note":"\#(note)","cut":[]}"#.utf8)
      .write(to: dir.appendingPathComponent("desk.proposal"), options: .atomic)
    asks.poll()
    try await until { asks.proposals["harbor"] == nil }
    guard asks.proposals["harbor"] == nil else {
      throw AppError("Предложение больше 256 КБ прочитано")
    }
    print(
      "The agent's proposal reached the board, ticked free rows only, went stale for another scan and hid on «Скрыть»."
    )
  }

  /// A trim request the engine gives to the owner in person waits under full access and
  /// under a permission for the dialog, and its answer names `trim`; without it the access
  /// mode decides, as for a move to the Trash. Its card lists the steps that lift a lock first.
  @MainActor static func testTrimRequests(folder: URL) async throws {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }
    func write(_ id: String, person: Bool, kind: String = "trim") throws {
      let body =
        kind == "trim"
        ? trimAsk(id, person: person)
        : #"{"id":"\#(id)","kind":"trash","tool":"trash","detail":"/fixture/old"}"#
      try Data(body.utf8).write(to: dir.appendingPathComponent("desk.ask"))
    }
    func answer() -> [String: Any]? {
      (try? Data(contentsOf: dir.appendingPathComponent("desk.answer"))).flatMap {
        try? JSONSerialization.jsonObject(with: $0) as? [String: Any]
      }
    }
    func clear() { try? fm.removeItem(at: dir.appendingPathComponent("desk.answer")) }
    let defaults = UserDefaults.standard
    let access = defaults.string(forKey: "agentAccess")
    defer { defaults.set(access, forKey: "agentAccess") }
    try Data().write(to: dir.appendingPathComponent("desk.started"))
    let asks = AgentAsks()
    asks.follow(.init(project: "atlas", socket: "s", dir: dir))
    defer { asks.forget("atlas") }

    // Full access answers no in-person plan; the owner's answer names its kind.
    defaults.set("full", forKey: "agentAccess")
    try write("p1", person: true)
    asks.poll()
    guard let waiting = asks.waiting["atlas"]?.request, waiting.personal, waiting.kind == "trim",
      answer() == nil, waiting.stays?.count == 2, waiting.items?.count == 4
    else { throw AppError("План для владельца лично подтверждён без него") }
    asks.answer("atlas", id: "p1", allow: true, forConversation: true)
    guard answer()?["id"] as? String == "p1", answer()?["allow"] as? Bool == true,
      answer()?["kind"] as? String == "trim"
    else { throw AppError("Ответ на план не назвал вид запроса: \(answer() ?? [:])") }
    // Without `in_person`, full access answers by itself and names no kind.
    clear()
    try write("p2", person: false)
    asks.poll()
    guard answer()?["id"] as? String == "p2", answer()?["kind"] == nil, asks.waiting["atlas"] == nil
    else { throw AppError("Обычный план не прошёл по полному доступу") }
    // With confirmation it waits; a permission for the dialog covers the next such plan and
    // never one for the owner in person.
    defaults.set("ask", forKey: "agentAccess")
    clear()
    try write("p3", person: false)
    asks.poll()
    guard asks.waiting["atlas"]?.request.id == "p3", answer() == nil else {
      throw AppError("План прошёл без подтверждения")
    }
    asks.answer("atlas", id: "p3", allow: true, forConversation: true)
    clear()
    try write("p4", person: false)
    asks.poll()
    guard answer()?["id"] as? String == "p4", answer()?["kind"] == nil else {
      throw AppError("Разрешение на диалог не покрыло обычный план")
    }
    clear()
    try write("p5", person: true)
    asks.poll()
    guard asks.waiting["atlas"]?.request.id == "p5", answer() == nil else {
      throw AppError("Разрешение на диалог подтвердило план для владельца лично")
    }
    // 7. The request was replaced between the card's render and the press: the press goes to
    // the request it saw, which no longer waits, and does nothing.
    try write("p6", person: true)
    asks.poll()
    guard asks.waiting["atlas"]?.request.id == "p6" else {
      throw AppError("Новый запрос не показан")
    }
    asks.answer("atlas", id: "p5", allow: true)
    guard answer() == nil, asks.waiting["atlas"]?.request.id == "p6" else {
      throw AppError("Ответ ушёл не к тому запросу, что видел владелец")
    }
    // The card: the steps that lift a lock first, and no permission for the dialog.
    let steps = ApprovalPlan.steps(waiting.items ?? [])
    guard steps.first?.lifts == true, steps.dropFirst().allSatisfy({ $0.lifts != true }),
      steps.map(\.path).last == "/Users/dev/Work/atlas-wip",
      PlanSheet.totals(steps, weight: TrimPlan.weigh(steps))
        == "Освободится " + Wording.size(14_600_000_000) + " · 4 шага, в Корзину из них 2"
    else { throw AppError("Шаги плана агента прочитаны не так: \(steps.map(\.path))") }
    for (name, width) in [("approval-trim", 720.0), ("approval-trim-narrow", 494.0)] {
      try await render(
        ApprovalCard(ask: waiting, root: "/Users/dev/Work/atlas") { _, _ in }
          .frame(maxHeight: .infinity, alignment: .top).nightWater(Theme.trench),
        to: shot(folder, name), appearance: .darkAqua, size: NSSize(width: width, height: 470))
    }
    print(
      "A plan for the owner in person waited under full access and a dialog permission and its answer named trim; other plans followed the access mode."
    )
  }

  /// The menu «Команды» of the terminal: each item's draft, sent at once.
  @MainActor static func testTerminalCommandTable() throws {
    let table = [
      ("Сжать проект", "Сожми этот проект по готовой команде squeeze."),
      ("Оставить только код", "Оставь в проекте только код по готовой команде code-only."),
      ("Рабочие копии Git", "Убери рабочие копии Git, кроме основной, по готовой команде worktrees."),
      (
        "История Git",
        "Разбери историю Git этого проекта по готовой команде history: что даст сжатие и что даст обрезка."
      ),
      ("Резервные копии", "Найди лишние резервные копии по готовой команде backups."),
      ("Разобрать глубже", "Разбери глубже то, что быстрый разбор оставил мне, по готовой команде deep."),
    ]
    // The look goes as one line: each item without its line breaks, cut, joined by «; ».
    let long = String(repeating: "д", count: 260)
    let deeper = TerminalDraft.deeper([
      "В media лежат\nисходники съёмок.", "  ", "Проверьте\u{0007} .config/harbor.\r\n", long,
    ])
    let head = "Разбери глубже то, что быстрый разбор оставил мне, по готовой команде deep: "
    guard TerminalCommand.allCases.map(\.title) == table.map(\.0),
      TerminalCommand.allCases.map(\.order.text) == table.map(\.1),
      TerminalCommand.allCases.allSatisfy({ $0.order.send && $0.order.replace }), !deeper.send,
      !deeper.replace,
      deeper.text == head + "В media лежат исходники съёмок.; Проверьте  .config/harbor.; "
        + String(repeating: "д", count: 199) + "…",
      !deeper.text.contains(where: \.isNewline)
    else { throw AppError("Готовые команды терминала не те: \(deeper.text.prefix(200))") }
    print(
      "The terminal's six commands carry their drafts and send them; «Разобрать глубже» of the card drafts the look."
    )
  }

  static func shot(_ folder: URL, _ name: String) -> URL {
    folder.appendingPathComponent(name + ".png")
  }

  /// A plan for the owner in person, as the engine's `trim` asks it: a step that lifts a lock
  /// in the middle, the Git store, a checkout and what stays.
  static func trimAsk(_ id: String, person: Bool) -> String {
    #"""
    {"id":"\#(id)","kind":"trim","tool":"trim","in_person":\#(person),"unlock":true,
     "note":"Сжимаю проект и убираю дампы миграции, как вы просили.",
     "detail":"План разбора atlas: 4 шага.",
     "cautions":["Внутри дамп базы данных: db.sql."],
     "items":[
      {"kind":"part","name":null,"path":"/Users/dev/Work/atlas/.build","bytes":8700000000,"effect":"В Корзину. Вернёт swift build.","trash":true,"lifts":false,"locked":false},
      {"kind":"history","name":"git-compact","path":null,"bytes":null,"effect":"Упаковать хранилище Git без потерь.","trash":false,"lifts":false,"locked":false},
      {"kind":"part","name":null,"path":"/Users/dev/Work/atlas/migration/dumps","bytes":5400000000,"effect":"В Корзину. Замок снимается вашим ответом.","trash":true,"lifts":true,"locked":true},
      {"kind":"worktree","name":"atlas-wip","path":"/Users/dev/Work/atlas-wip","bytes":500000000,"effect":"Git убирает рабочую копию, ветка остаётся.","trash":false,"lifts":false,"locked":false}],
     "stays":[{"kind":"part","name":"/Users/dev/Work/atlas/media","reason":"Под замком: вы его не открывали."},
              {"kind":"volume","name":"atlas_pg","reason":"Объект Docker уходит только со страницы Docker."}]}
    """#
  }
}

extension NativeContracts {
  /// This stage's contracts: the quick look, the agent's proposal and request, the commands,
  /// the walk through the projects and the snapshot of a cut history.
  @MainActor static func testProposals(folder: URL) async throws {
    try await testGlanceClient()
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_LIVE_GLANCE"] == "1" {
      try await testLiveGlance()
    }
    try await testGlance(folder: folder)
    try await testGlanceStream(folder: folder)
    try await testGlanceBoth(folder: folder)
    try await testGlancePause(folder: folder)
    try await testGlanceReview(folder: folder)
    try await testGlanceText()
    try await testAgentProposal(folder: folder)
    try await testTrimRequests(folder: folder)
    try testTerminalCommandTable()
    try await testSettled(folder: folder)
    try await testSettledTruth(folder: folder)
    try await testHistorySnapshot(folder: folder)
  }
}
