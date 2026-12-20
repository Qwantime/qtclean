import AppKit
import SwiftUI

extension NativeContracts {
  /// What the review found in the quick look: «Принять предложение» ticks only rows the model
  /// judged, still as they were, and its figure is what the press adds; a request that began
  /// ends however the owner moves on, its answer kept under its own project and key, and only
  /// the same project asking anew stops it; a late answer for another key does not cover one
  /// that holds; a stale card says why and speaks no more through the rows; the switch stops a
  /// pause but not a press.
  @MainActor static func testGlanceReview(folder: URL) async throws {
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
    model.answers["harbor"] = GlanceStub.harborTails
    model.attach(store)
    let (glance, board) = (store.glance, store.board)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    let (harbor, atlas) = (project("harbor"), project("atlas"))
    for one in [harbor, atlas] { store.openBoard(one) }
    for id in ["harbor", "atlas"] { try await settled(board, id) }

    // 1. A request that began ends while the owner looks at another project, and the next
    // project's request waits for it; the answer goes to its own project.
    model.holding = true
    glance.open(harbor)
    try await until { glance.cards["harbor"]?.asking == true }
    glance.open(atlas)
    try await Task.sleep(for: .milliseconds(900))
    guard model.asked == ["harbor"], glance.cards["harbor"]?.asking == true else {
      throw AppError("Начатый запрос прерван или следующий не подождал: \(model.asked)")
    }
    model.release()
    try await until { glance.cards["atlas"]?.memory != nil }
    guard model.asked == ["harbor", "atlas"],
      glance.cards["harbor"]?.memory?.answer == GlanceStub.harborTails.cleaned,
      GlanceMemory.load(temp, project: "harbor")?.answer == GlanceStub.harborTails.cleaned
    else { throw AppError("Ответ начатого запроса не сохранён под своим проектом") }

    // Leftovers that change under an unchanged key: a new one and one that turned free are
    // not ticked, since no model saw them so.
    guard let judged = glance.cards["harbor"]?.memory?.judged,
      judged.contains(where: { $0.id == "t-cache" && $0.state == "free" }),
      !judged.contains(where: { $0.id == "t-config" })
    else { throw AppError("Хвосты не запомнены такими, какими их видела модель") }
    engine.changes["t-config"] = ("free", nil)
    engine.added = [
      TrimStub.row("t-new", "Library/Logs/harbor", Fixture.home + "/Library/Logs/harbor", 0.2)
    ]
    store.refreshBoard(harbor)
    try await settled(board)
    glance.open(harbor)
    guard desk().row("t-new") != nil, desk().row("t-config")?.state == .free,
      glance.cards["harbor"]?.stale == nil, let fresh = glance.proposal("harbor"),
      fresh.cut.contains("t-cache"), !fresh.cut.contains("t-config"), !fresh.cut.contains("t-new")
    else { throw AppError("Предложение взяло хвост, которого модель не видела") }

    // 3. The figure is what the press adds: a row ticked by hand is not counted again.
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 900),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    board.toggle("r-target", in: "harbor")
    let adds = fresh.adds(in: desk())
    let expected =
      "Принять предложение · " + Board.text(BoardJudgement.weight(adds, desk(), board, "harbor"))
    try await until { button("proposal-accept", in: host)?.title == expected }
    guard !adds.contains("r-target"), button("proposal-accept", in: host)?.title == expected else {
      throw AppError("Кнопка считает уже отмеченное: \(button("proposal-accept", in: host)?.title ?? "")")
    }
    try await press("proposal-accept", in: host)
    guard desk().cut.isSuperset(of: Set(adds + ["r-target"])), !desk().cut.contains("t-new"),
      !desk().cut.contains("t-config"), desk().unlock.isEmpty
    else { throw AppError("Принятие отметило не то: \(desk().cut.sorted())") }
    board.edit("harbor") { desk in for id in desk.cut { desk.drop(id) } }
    engine.changes = [:]
    engine.added = []
    store.refreshBoard(harbor)
    try await settled(board)
    glance.open(harbor)

    // 4. The key goes away and comes back while a request runs: the request is dropped and its
    // late answer does not cover the kept one that holds again.
    guard let kept = glance.cards["harbor"]?.memory, kept.cause(try keyNow(store, harbor)) == nil
    else { throw AppError("Сохранённый ответ harbor не держится") }
    engine.changes["r-next"] = ("locked", "Сборку держит работающий next dev.")
    model.holding = true
    store.refreshBoard(harbor)
    try await settled(board)
    try await until { glance.cards["harbor"]?.asking == true }
    engine.changes = [:]
    store.refreshBoard(harbor)
    try await settled(board)
    try await until { glance.cards["harbor"]?.asking == false }
    model.answers["harbor"] = GlanceStub.atlas
    model.release()
    try await Task.sleep(for: .milliseconds(300))
    guard glance.cards["harbor"]?.memory == kept, glance.cards["harbor"]?.stale == nil,
      GlanceMemory.load(temp, project: "harbor")?.key == kept.key
    else { throw AppError("Поздний ответ к другому ключу перекрыл сохранённый") }
    model.answers["harbor"] = GlanceStub.harborTails

    // The same project asking anew stops its request, and that request's answer is not kept.
    model.holding = true
    glance.refresh(harbor)
    try await until { glance.cards["harbor"]?.asking == true }
    model.answers["harbor"] = GlanceStub.harbor
    glance.refresh(harbor)
    try await until {
      glance.cards["harbor"]?.memory?.answer == GlanceStub.harbor.cleaned
        && glance.cards["harbor"]?.asking == false
    }
    model.release()
    try await Task.sleep(for: .milliseconds(300))
    guard glance.cards["harbor"]?.memory?.answer == GlanceStub.harbor.cleaned else {
      throw AppError("Ответ остановленного запроса сохранился")
    }

    // 5. A stale card says why, and the rows, groups and chips no longer speak for it.
    defaults.set(false, forKey: Glance.setting)
    defaults.set("sonnet", forKey: "agentModel")
    glance.open(harbor)
    guard glance.cards["harbor"]?.stale == "модель в настройках другая",
      store.judgement(harbor)?.proposal == nil
    else { throw AppError("Устаревшая карточка говорит через строки или не называет причину") }
    defaults.set("opus", forKey: "agentModel")
    let texts = GlanceStub.texts
    glance.texts = { (texts.guide + "\nНовое правило.", texts.schema) }
    glance.open(harbor)
    guard glance.cards["harbor"]?.stale == "инструкция разбора обновилась" else {
      throw AppError("Причина устаревания не названа: \(glance.cards["harbor"]?.stale ?? "нет")")
    }
    glance.texts = { GlanceStub.texts }
    glance.open(harbor)
    guard glance.cards["harbor"]?.stale == nil, store.judgement(harbor)?.proposal != nil else {
      throw AppError("Свежая карточка не говорит через строки")
    }

    // 10. The switch stops a request still pausing, never one the owner pressed for.
    defaults.removeObject(forKey: Glance.setting)
    try? fm.removeItem(at: GlanceMemory.file(temp, project: "atlas"))
    let fresh2 = engine.store(temp)
    model.attach(fresh2)
    fresh2.openBoard(atlas)
    try await settled(fresh2.board, "atlas")
    let count = model.questions.count
    fresh2.glance.open(atlas)
    try await Task.sleep(for: .milliseconds(150))
    defaults.set(false, forKey: Glance.setting)
    fresh2.glance.switched()
    try await Task.sleep(for: .milliseconds(900))
    guard model.questions.count == count else {
      throw AppError("Выключатель не остановил запрос в паузе")
    }
    model.holding = true
    fresh2.glance.refresh(atlas)
    try await until { fresh2.glance.cards["atlas"]?.asking == true }
    fresh2.glance.switched()
    model.release()
    try await until { fresh2.glance.cards["atlas"]?.memory != nil }
    guard model.questions.count == count + 1 else {
      throw AppError("Выключатель остановил запрос, о котором просил владелец")
    }
    print(
      "A request that began ended in the background and the next one waited; only judged rows went and the figure counted what a press adds; a late answer for another key and a stopped one were not kept; a stale card said why and stopped speaking; the switch stopped a pause, not a press."
    )
  }

  /// The project's key as the quick look computes it now.
  @MainActor static func keyNow(_ store: Store, _ project: Project) throws -> GlanceKey.Now {
    guard let survey = store.board.desks[project.id]?.survey else {
      throw AppError("Нет разбора \(project.id)")
    }
    let texts = GlanceStub.texts
    return GlanceKey.now(
      project.id, survey, guide: texts.guide, schema: texts.schema, provider: AgentClient.provider,
      model: AgentClient.model)
  }
}
