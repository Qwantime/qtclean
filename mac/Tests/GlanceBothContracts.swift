import AppKit
import SwiftUI

extension NativeContracts {
  /// The board and the quick look from one look of the engine, its lines handed over as they
  /// are printed: the board shows the survey's line before the text for a model is printed,
  /// and the quick look asks with that text and no second call; a look the board no longer
  /// waits for writes nothing; a text that does not come leaves the board and fails the card; a
  /// kept answer that holds stops the engine after the survey; a text of another survey than
  /// the question's is not used; a failing survey costs one call; with the quick look off the
  /// board reads with one `survey --tails`.
  @MainActor static func testGlanceBoth(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", Glance.setting]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("opus", forKey: "agentModel")
    defaults.removeObject(forKey: Glance.setting)
    let engine = TrimStub()
    let store = engine.store(temp)
    let model = GlanceStub()
    model.attach(store)
    let (glance, board) = (store.glance, store.board)
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let scope = try store.scopeArgs(harbor) + ["--config", temp.path]
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func surveys() -> [[String]] { engine.calls.filter { $0.first == "survey" } }
    func card() -> Glance.Card { glance.cards["harbor"] ?? Glance.Card() }

    // The runner hands over each line as a process prints it, long before the process ends,
    // and all of stdout is still the answer.
    let heard = Heard()
    let began = Date()
    let all = try await Engine.run(
      ["-c", "echo one; sleep 2; echo two"], using: URL(fileURLWithPath: "/bin/sh")
    ) { heard.add(String(decoding: $0, as: UTF8.self) + "@\(Date().timeIntervalSince(began))") }
    let ended = Date().timeIntervalSince(began)
    let times = heard.pieces.compactMap { $0.split(separator: "@").last.flatMap { Double($0) } }
    guard heard.pieces.map({ $0.split(separator: "@").first.map(String.init) }) == ["one", "two"],
      times.count == 2, times[0] < ended - 1, all == Data("one\ntwo\n".utf8)
    else { throw AppError("Строки движка пришли не по мере печати: \(heard.pieces)") }

    // One look: the board takes the survey with its tails from the first line and is done
    // with it while the text for a model is not printed yet.
    engine.holdBrief = true
    store.openBoard(harbor)
    try await until { desk().survey != nil && desk().reading == false }
    guard surveys() == [["survey"] + scope + ["--both", "--tails"]],
      desk().survey?.groups.last?.id == "tails", desk().failure == nil,
      desk().brief?.revision == desk().revision
    else { throw AppError("Разбор не показан по первой строке: \(engine.calls)") }
    // The quick look waits for that text, asks the engine for nothing more, and does not say
    // the model is asked while it waits.
    glance.open(harbor)
    try await until { board.waits?("harbor") == true }
    guard model.questions.isEmpty, !card().asking else {
      throw AppError("Модель спрошена раньше, чем пришёл текст разбора")
    }
    engine.holdBrief = false
    try await until { card().memory != nil }
    guard model.questions.count == 1, model.questions[0].brief == TrimStub.brief("harbor"),
      surveys().count == 1, !engine.calls.contains(where: { $0.contains("--brief") })
    else { throw AppError("Быстрый разбор спросил движок второй раз: \(engine.calls)") }

    // A look the board no longer waits for: its survey and its text are dropped, and the
    // question goes with the text of the newer look.
    engine.briefNote = "Look: earlier\n"
    engine.tailsPace = 1200
    store.refreshBoard(harbor)
    try await until { surveys().count == 2 }
    (engine.tailsPace, engine.briefNote) = (0, "Look: newer\n")
    engine.changes["r-next"] = ("locked", "Сборку держит работающий next dev.")
    store.refreshBoard(harbor)
    try await settled(board)
    let revision = desk().revision
    glance.open(harbor)
    try await until { engine.looked == 3 }
    try await until { model.questions.count == 2 && !card().asking }
    let newer = try await desk().brief?.text.value
    guard desk().revision == revision, desk().row("r-next")?.state == .locked,
      newer == Data((TrimStub.brief("harbor") + "Look: newer\n").utf8),
      model.questions[1].brief.hasSuffix("Look: newer\n"), surveys().count == 3,
      card().failure == nil
    else {
      throw AppError(
        "Ответ прежнего взгляда записан поверх нового: \(model.questions.last?.brief ?? "")")
    }
    engine.briefNote = ""

    // The text does not come after the survey: the board stays, the card fails with the
    // engine's words, and «Повторить» asks the engine for the text itself.
    let words = "Текст для модели не собран: диск проекта не ответил."
    engine.changes["r-modules"] = ("locked", "Зависимости ставит работающий npm.")
    engine.briefFails = words
    store.refreshBoard(harbor)
    try await settled(board)
    glance.open(harbor)
    try await until { card().failure != nil }
    guard card().failure == words, desk().failure == nil,
      desk().row("r-modules")?.state == .locked, model.questions.count == 2
    else { throw AppError("Без текста для модели разбор или карточка показаны не так") }
    glance.refresh(harbor)
    try await until { model.questions.count == 3 && !card().asking }
    guard engine.calls.last == ["survey"] + scope + ["--brief", "--tails"], card().failure == nil
    else { throw AppError("«Повторить» не спросил текст у движка: \(engine.calls.last ?? [])") }

    // A kept answer that holds needs no text: the engine stops after the survey's line.
    engine.holdBrief = true
    store.refreshBoard(harbor)
    try await until { engine.stoppedLooks == 1 }
    try await settled(board)
    guard desk().brief == nil, card().stale == nil, model.questions.count == 3 else {
      throw AppError("Текст для модели спрошен, хотя сохранённый ответ держится")
    }
    engine.holdBrief = false

    // The board's text is of another survey than the one a waiting question is for: it is
    // not used, and the engine is asked for the text of the question's survey.
    let floor = glance.floor
    glance.floor = .seconds(1)
    engine.changes["r-target"] = ("held", "Файл открыт работающим процессом: cargo.")
    engine.briefNote = "Look: asked\n"
    store.refreshBoard(harbor)
    try await settled(board)
    glance.open(harbor)
    engine.changes["r-target"] = ("locked", "Сборку держит работающий cargo watch.")
    engine.briefNote = "Look: later\n"
    store.refreshBoard(harbor)
    try await settled(board)
    guard let later = desk().brief, later.revision == desk().revision else {
      throw AppError("У нового разбора нет своего текста для модели")
    }
    try await until { model.questions.count == 4 && !card().asking }
    guard model.questions[3].brief == TrimStub.brief("harbor"),
      engine.calls.last == ["survey"] + scope + ["--brief", "--tails"]
    else { throw AppError("Вопрос взял текст другого разбора: \(model.questions[3].brief)") }
    (glance.floor, engine.briefNote) = (floor, "")

    // A survey that fails costs one call, and the engine's words are the read's failure.
    engine.surveyFails = true
    var count = engine.calls.count
    store.refreshBoard(harbor)
    try await until { !desk().reading }
    let failing: [[String]] = Array(engine.calls.dropFirst(count))
    guard failing == [["survey"] + scope + ["--both", "--tails"]],
      desk().failure == "Разбор не прочитан: диск проекта не ответил.", desk().survey != nil
    else { throw AppError("Сбой разбора прочитан не так: \(failing), \(desk().failure ?? "")") }
    engine.surveyFails = false

    // The quick look off: one survey with the tails, and no text at all.
    defaults.set(false, forKey: Glance.setting)
    count = engine.calls.count
    store.refreshBoard(harbor)
    try await settled(board)
    let read: [[String]] = Array(engine.calls.dropFirst(count))
    let once: [[String]] = [["survey"] + scope + ["--tails"]]
    guard read == once, desk().brief == nil else {
      throw AppError("Без быстрого разбора разбор прочитан не так: \(read)")
    }
    print(
      "The board showed the survey of one look before its text for a model, and the quick look asked with that text and no second call; an earlier look wrote nothing; a missing text kept the board and failed the card; a kept answer stopped the engine after the survey; another survey's text was not used; a failing survey cost one call; off, the board took one survey with the tails."
    )
  }
}
