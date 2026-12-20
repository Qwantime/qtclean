import AppKit
import SwiftUI

extension NativeContracts {
  /// The quick look through a stubbed engine and model. Walking down the sidebar asks only for
  /// the project the owner stays on; opening a board asks once after the pause, with the
  /// engine's text, the guide, the schema, the settings' model and effort `low`; an answer
  /// keeps what the survey has, and accepting it ticks free rows only; the same key asks
  /// nothing; a changed row asks again with the old answer shown as stale; off asks nothing.
  @MainActor static func testGlance(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", Glance.setting]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("sonnet", forKey: "agentModel")
    defaults.removeObject(forKey: Glance.setting)
    let engine = TrimStub()
    let store = engine.store(temp)
    let model = GlanceStub()
    model.attach(store)
    let (glance, board) = (store.glance, store.board)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    let (harbor, atlas, notes) = (project("harbor"), project("atlas"), project("notes"))

    // 1. Walking from board to board asks only for the project the owner stays on: a project
    // with nothing to judge asks nothing, and leaving one cancels its pause.
    for one in [harbor, atlas, notes] { store.openBoard(one) }
    for id in ["harbor", "atlas", "notes"] { try await settled(board, id) }
    glance.open(harbor)
    try await Task.sleep(for: .milliseconds(200))
    glance.open(notes)
    try await Task.sleep(for: .milliseconds(200))
    glance.open(atlas)
    try await until { glance.cards["atlas"]?.memory != nil }
    try await Task.sleep(for: .milliseconds(300))
    guard model.asked == ["atlas"] else {
      throw AppError("Прогулка по проектам спросила не только последний: \(model.asked)")
    }

    // Opening a board asks once, after the pause, and not again: with a pause well longer
    // than the board takes to appear, nothing is asked while it lasts.
    glance.dwell = .seconds(2)
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 1500),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await Task.sleep(for: .milliseconds(700))
    let early = model.asked
    try await until { model.questions.count == 2 }
    try await until { glance.cards["harbor"]?.memory != nil }
    try await Task.sleep(for: .milliseconds(900))
    guard early == ["atlas"], model.asked == ["atlas", "harbor"] else {
      throw AppError("Разбор спрошен не один раз или без паузы: \(early), \(model.asked)")
    }
    glance.dwell = .milliseconds(600)

    // 2. The question: the engine's text of the survey, printed by the board's own look, the
    // guide as the system prompt, the schema, the settings' model, effort low, the store's ledger.
    let texts = GlanceStub.texts
    let asked = model.questions[1]
    let scope = try store.scopeArgs(harbor) + ["--config", temp.path]
    guard asked.brief == TrimStub.brief("harbor"), !texts.guide.isEmpty, asked.guide == texts.guide,
      asked.schema == texts.schema, asked.provider == .claude, asked.model == "sonnet",
      asked.effort == "low", asked.ledger == temp.appendingPathComponent("usage.jsonl"),
      engine.calls.contains(["survey"] + scope + ["--both", "--tails"]),
      !engine.calls.contains(where: { $0.contains("--brief") })
    else { throw AppError("Вопрос быстрого разбора собран не так: \(asked)") }

    // 3. The answer keeps what the survey has; «Принять предложение» ticks its free rows and
    // never a locked one; the chip of the outcome is the one outlined.
    guard let proposal = glance.proposal("harbor"), proposal.dropped == 3,
      Set(proposal.cut) == Set(GlanceStub.harborFree + ["b-dumps"]),
      proposal.why["vault-x"] == nil, proposal.why["backups"] == GlanceStub.harbor.groups[4].why,
      proposal.chip == "board-preset-squeeze", let dumps = desk().row("b-dumps"),
      proposal.mark(dumps, opened: false).line
        == "Модель советует открыть: " + GlanceStub.harbor.groups[4].why,
      proposal.mark(dumps, opened: true).line == nil
    else {
      throw AppError("Ответ модели прочитан не так: \(String(describing: glance.proposal("harbor")))")
    }
    try await press("proposal-accept", in: host)
    guard desk().cut == Set(GlanceStub.harborFree), desk().unlock.isEmpty,
      button("proposal-accept", in: host)?.isEnabled == false
    else { throw AppError("«Принять предложение» отметило не то: \(desk().cut.sorted())") }

    // The same key asks nothing: a new launch shows the kept answer at once.
    let again = engine.store(temp)
    model.attach(again)
    again.openBoard(harbor)
    try await settled(again.board)
    again.glance.open(harbor)
    try await Task.sleep(for: .milliseconds(900))
    guard model.questions.count == 2,
      again.glance.cards["harbor"]?.memory?.answer == GlanceStub.harbor,
      again.glance.cards["harbor"]?.stale == nil
    else { throw AppError("Сохранённый разбор спрошен снова: \(model.asked)") }

    // A changed row asks again; the old answer is shown as stale meanwhile.
    engine.changes["r-next"] = ("locked", "Сборку держит работающий next dev.")
    model.holding = true
    store.refreshBoard(harbor)
    try await until { glance.cards["harbor"]?.asking == true }
    guard let stale = glance.cards["harbor"], stale.stale == "проект изменился",
      stale.memory?.answer == GlanceStub.harbor, model.questions.count == 3
    else { throw AppError("Изменённый проект не спросил разбор заново") }
    model.release()
    try await until { glance.cards["harbor"]?.asking == false }
    guard glance.cards["harbor"]?.stale == nil else {
      throw AppError("Новый ответ остался устаревшим")
    }

    // Off asks nothing, and the kept answer says the project changed.
    defaults.set(false, forKey: Glance.setting)
    engine.changes["r-modules"] = ("locked", "Зависимости ставит работающий npm.")
    store.refreshBoard(harbor)
    try await until { glance.cards["harbor"]?.stale != nil }
    try await Task.sleep(for: .milliseconds(900))
    guard model.questions.count == 3, glance.cards["harbor"]?.asking == false else {
      throw AppError("Выключенный быстрый разбор спросил модель")
    }
    print(
      "The quick look asked once per project and key after the pause, with the brief, the guide, the schema, the chosen model and effort low; accepting ticked free rows only; a kept answer showed at once, a changed one as stale; off asked nothing."
    )
  }

  /// Presses a control the AppKit way, once it is there and enabled.
  @MainActor static func press(_ id: String, in host: NSView) async throws {
    try await until { button(id, in: host)?.isEnabled == true }
    guard let control = button(id, in: host), control.isEnabled else {
      throw AppError("Нет кнопки \(id) или она выключена")
    }
    control.performClick(nil)
    try await Task.sleep(for: .milliseconds(40))
  }
}
