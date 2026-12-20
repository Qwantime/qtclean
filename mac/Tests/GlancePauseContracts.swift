import AppKit
import SwiftUI

extension NativeContracts {
  /// When the quick look asks, with the pause and the floor set by the contract: the pause
  /// runs from the opening beside the look, and a text that comes after it is asked about at
  /// once while an early one waits for the rest; a board that appears late waits the floor;
  /// two surveys in quick succession cost one question; a question not sent yet is dropped
  /// when the owner leaves, also while it waits for the engine's text, and stepping through
  /// boards asks nothing; a question that waits keeps the look it waits for.
  @MainActor static func testGlancePause(folder: URL) async throws {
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
    let standard = (glance.dwell, glance.floor)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    let (harbor, atlas) = (project("harbor"), project("atlas"))
    func desk(_ id: String = "harbor") -> Board.Desk { board.desks[id] ?? Board.Desk() }
    func card(_ id: String = "harbor") -> Glance.Card { glance.cards[id] ?? Glance.Card() }
    /// A question has begun and waits for the engine's text: nothing is paid yet.
    func waits(_ id: String = "harbor") -> Bool { board.waits?(id) == true }
    /// Another composition of `harbor`, and the owner back on its board.
    func change(_ row: String) {
      engine.changes[row] = ("held", "Файл открыт работающим процессом.")
      glance.leave("harbor")
      glance.enter("harbor")
    }
    func read(_ one: Project) async throws {
      let revision = desk(one.id).revision
      if desk(one.id).survey == nil { store.openBoard(one) } else { store.refreshBoard(one) }
      try await until { desk(one.id).revision > revision && !desk(one.id).reading }
    }

    // 1. The pause runs from the opening, beside the look: the board appears after it, the
    // question begins at once and waits only for the engine's text, saying nothing of the model
    // meanwhile, and goes the moment the text is there.
    (glance.dwell, glance.floor) = (.seconds(1), .zero)
    (engine.tailsPace, engine.holdBrief) = (1500, true)
    glance.enter("harbor")
    try await read(harbor)
    let appeared = ContinuousClock.now
    glance.open(harbor)
    try await until { waits() }
    let began = ContinuousClock.now - appeared
    guard began < .milliseconds(500), model.questions.isEmpty, !card().asking else {
      throw AppError("Пауза отсчитана от разбора, а не от открытия, или модель спрошена: \(began)")
    }
    let released = ContinuousClock.now
    engine.holdBrief = false
    try await until { model.questions.count == 1 }
    guard ContinuousClock.now - released < .milliseconds(500) else {
      throw AppError("Текст пришёл после паузы, а вопрос ждал ещё")
    }
    try await until { !card().asking }

    // 2. The text is there early: the question waits for the rest of the pause.
    engine.tailsPace = 0
    change("r-next")
    let reopened = ContinuousClock.now
    try await read(harbor)
    glance.open(harbor)
    try await until { model.questions.count == 2 }
    guard ContinuousClock.now - reopened >= .seconds(1) else {
      throw AppError("Вопрос ушёл раньше, чем прошла пауза от открытия")
    }
    try await until { !card().asking }

    // 3. A board that appears after the pause waits the floor from the survey's arrival.
    (glance.dwell, glance.floor) = (.milliseconds(100), .seconds(1))
    engine.tailsPace = 300
    change("r-modules")
    try await read(harbor)
    let shown = ContinuousClock.now
    glance.open(harbor)
    try await until { model.questions.count == 3 }
    guard ContinuousClock.now - shown >= .seconds(1) else {
      throw AppError("Поздно появившийся разбор спрошен без нижней паузы")
    }
    try await until { !card().asking }

    // 4. Two surveys 200 ms apart on a board the owner has been on for long: one question, for
    // the later one; the first never reached the model.
    (glance.dwell, glance.floor) = (.zero, .milliseconds(800))
    engine.tailsPace = 0
    engine.changes["r-target"] = ("held", nil)
    engine.briefNote = "Look: first\n"
    try await read(harbor)
    glance.open(harbor)
    try await Task.sleep(for: .milliseconds(200))
    engine.changes["l-output"] = ("held", nil)
    engine.briefNote = "Look: second\n"
    try await read(harbor)
    glance.open(harbor)
    try await until { model.questions.count == 4 }
    try await Task.sleep(for: .milliseconds(1200))
    guard model.questions.count == 4, model.questions[3].brief.hasSuffix("Look: second\n") else {
      throw AppError("Два разбора подряд спросили модель не один раз: \(model.questions.count)")
    }
    try await until { !card().asking }
    engine.briefNote = ""

    // 5. The owner leaves after the pause, while the question waits for the engine's text: it
    // is not asked, the card says nothing of it, and nothing is paid when the text comes.
    (glance.dwell, glance.floor) = (.zero, .zero)
    engine.holdBrief = true
    change("a-desk")
    try await read(harbor)
    glance.open(harbor)
    try await until { waits() }
    glance.leave("harbor")
    guard !waits(), !card().asking, card().failure == nil else {
      throw AppError("Ушедший владелец оставил вопрос в работе или карточку занятой")
    }
    engine.holdBrief = false
    _ = try? await desk().brief?.text.value
    try await Task.sleep(for: .milliseconds(500))
    guard model.questions.count == 4, !card().asking, card().failure == nil else {
      throw AppError("Проект, оставленный до вопроса, всё же спрошен")
    }

    // 6. Stepping through three boards that each appear after the pause, with the pause and
    // the floor the app has, the owner moving on 300 ms after each appears: nothing is asked,
    // whether the engine still measures for the text or has it at once. When harbor is read
    // again, the engine of its earlier look, which nobody waits for, stops.
    (glance.dwell, glance.floor) = standard
    engine.tailsPace = 700
    var rows = ["w-clean", "b-dumps", "a-claude", "a-codex"]
    for measuring in [true, false] {
      engine.holdBrief = measuring
      let stopped = engine.stoppedLooks
      for one in [harbor, atlas, harbor] {
        if one.id == "harbor" { engine.changes[rows.removeFirst()] = ("held", nil) }
        glance.enter(one.id)
        try await read(one)
        guard desk(one.id).brief != nil else {
          throw AppError("Шаг по \(one.id): быстрый разбор не хотел бы спросить")
        }
        glance.open(one)
        try await Task.sleep(for: .milliseconds(300))
        glance.leave(one.id)
      }
      if measuring { try await until { engine.stoppedLooks == stopped + 1 } }
      engine.holdBrief = false
      for id in ["harbor", "atlas"] { _ = try? await desk(id).brief?.text.value }
      try await Task.sleep(for: .milliseconds(800))
      guard model.questions.count == 4, !waits(), !waits("atlas"), !card().asking,
        !card("atlas").asking
      else { throw AppError("Шаги по проектам спросили модель: \(model.asked)") }
    }

    // 7. A question that waits for the text when the board is read again: the look it waits
    // for is not stopped, and the question goes with that text, once.
    (glance.dwell, glance.floor, engine.tailsPace) = (.zero, .zero, 0)
    engine.holdBrief = true
    change("w-wip")
    try await read(harbor)
    glance.open(harbor)
    try await until { waits() }
    let kept = engine.stoppedLooks
    try await read(harbor)
    try await Task.sleep(for: .milliseconds(200))
    guard engine.stoppedLooks == kept, waits() else {
      throw AppError("Новое чтение остановило взгляд, которого ждёт вопрос")
    }
    engine.holdBrief = false
    try await until { model.questions.count == 5 && !card().asking }
    try await Task.sleep(for: .milliseconds(500))
    guard model.questions.count == 5, card().failure == nil else {
      throw AppError("Ждавший вопрос ушёл не один раз или провалился")
    }
    print(
      "The quick look's pause ran from the opening beside the look and its floor from each survey; two quick surveys cost one question; a question not sent was dropped when the owner left, stepping through boards asked nothing, and a waiting question kept its look."
    )
  }
}
