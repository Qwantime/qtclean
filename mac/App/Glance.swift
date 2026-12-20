import Foundation

/// The quick look: when a project's board is on screen and its survey has arrived, one
/// request to the model chosen in the settings, once the owner stayed on the project for a
/// moment since he opened it, so that walking down the sidebar asks nothing; that pause runs
/// beside the engine's look, not after it. The engine's text of the survey is the question
/// and `triage.md` the system prompt; the answer is kept on disk until the project changes.
/// Until the question is sent nothing is paid, and a project the owner left is not asked
/// about. A question that was sent ends even when the owner moves on, and only the same
/// project asking anew stops it. One goes at a time; the next waits.
@MainActor
final class Glance: ObservableObject {
  /// The quick look of one project as the board shows it.
  struct Card: Equatable {
    /// The answer on screen: kept on disk, or just received.
    var memory: GlanceMemory?
    /// Why that answer is not the project's now; `nil` while it holds.
    var stale: String?
    /// A request goes: who answers, and the summary as it arrives.
    var asking = false
    var model: String?
    var partial: String?
    /// The client's words when the last request failed.
    var failure: String?
  }
  typealias Ask =
    @Sendable (GlanceQuestion, @escaping @Sendable (String) -> Void) async throws -> GlanceReply
  /// «Предлагать разбор при открытии проекта», on unless the owner turned it off.
  static let setting = "glanceOnOpen"
  static var on: Bool { UserDefaults.standard.object(forKey: setting) as? Bool ?? true }

  @Published private(set) var cards: [String: Card] = [:]
  /// The client, the switch, the pause and the guide with its schema: the contracts give
  /// their own.
  var ask: Ask = AgentClient.glance
  var enabled: () -> Bool = { Glance.on }
  /// How long the owner stays on a project, from its opening, before it is asked about; and
  /// how long at least after each survey arrives, so that a board that appears late is not
  /// asked about the instant it appears.
  var dwell: Duration = .milliseconds(600)
  var floor: Duration = .milliseconds(500)
  var texts: () -> (guide: String, schema: String)? = Glance.bundled
  private let board: Board
  private var loaded: Set<String> = []
  /// Each project's key as of its last survey, and the key its last request failed for.
  private var keys: [String: GlanceKey.Now] = [:]
  private var failed: [String: String] = [:]
  /// The boards on screen, and when the owner opened each.
  private var entered: [String: ContinuousClock.Instant] = [:]
  /// One question: its project, the survey and key it is for, and whether the owner pressed
  /// for it himself.
  private struct Request {
    let project: Project
    let survey: Survey
    let key: GlanceKey.Now
    let pressed: Bool
    let id = UUID()
    var task: Task<Void, Never>?
    /// The question went to the model: from then on it is paid for.
    var sent = false
  }
  /// The request under way, and the next one, waiting out its pause or the one under way.
  private var running: Request?
  private var pending: Request?

  init(board: Board) {
    self.board = board
    board.wants = { [weak self] project, survey in self?.wants(project.id, survey) ?? false }
    board.waits = { [weak self] project in
      self?.running.map { $0.project.id == project && !$0.sent } ?? false
    }
  }

  static func bundled() -> (guide: String, schema: String)? {
    guard let guide = Bundle.main.url(forResource: "triage", withExtension: "md"),
      let schema = Bundle.main.url(forResource: "triage.schema", withExtension: "json"),
      let text = try? String(contentsOf: guide, encoding: .utf8),
      let shape = try? String(contentsOf: schema, encoding: .utf8)
    else { return nil }
    return (text, shape)
  }

  /// The board of a project is on screen with its survey: an answer kept for the project is
  /// shown at once, and when the project's key has none, one is asked after the pause.
  func open(_ project: Project) {
    // The next request of another project has not begun: it gives way. One under way goes on.
    if let pending, pending.project.id != project.id { drop() }
    if entered[project.id] == nil { entered[project.id] = .now }
    guard let survey = board.desks[project.id]?.survey, let now = key(project.id, survey) else {
      return
    }
    keys[project.id] = now
    let fresh = loaded.insert(project.id).inserted
    edit(project.id) { card in
      if fresh, card.memory == nil {
        card.memory = GlanceMemory.load(board.folder, project: project.id)
      }
      card.stale = card.memory?.cause(now)
    }
    if cards[project.id]?.memory?.key == now.full {
      // Back at the kept answer: a question for another key is no longer wanted.
      if running?.project.id == project.id { stop() }
      if pending?.project.id == project.id { drop() }
      return
    }
    // Nothing to judge without a row; the owner turned it off; the same question failed and
    // waits for «Повторить»; it is asked already.
    guard enabled(), survey.groups.contains(where: { !$0.rows.isEmpty }),
      failed[project.id] != now.full,
      !(running?.project.id == project.id && running?.key == now),
      !(pending?.project.id == project.id && pending?.key == now)
    else { return }
    queue(project, survey, now, pressed: false)
  }
  /// Whether the board's read takes the engine's text for a question from its own look: the
  /// quick look is on and, once the survey is there, the board's opening would ask about it.
  func wants(_ project: String, _ survey: Survey?) -> Bool {
    guard enabled() else { return false }
    guard let survey else { return true }
    guard survey.groups.contains(where: { !$0.rows.isEmpty }), let now = key(project, survey)
    else { return false }
    let kept =
      cards[project]?.memory
      ?? (loaded.contains(project) ? nil : GlanceMemory.load(board.folder, project: project))
    return kept?.key != now.full && failed[project] != now.full
  }
  /// The owner opened the project's board: the pause before its question counts from now.
  func enter(_ project: String) { entered[project] = .now }
  /// The owner left the board: a question not sent yet, waiting out its pause or the engine's
  /// text, is not asked, unless the owner pressed for it.
  func leave(_ project: String) {
    entered[project] = nil
    if let pending, pending.project.id == project, !pending.pressed { drop() }
    if let running, running.project.id == project, !running.pressed, !running.sent { stop() }
  }
  /// The switch was turned off: a question that has not begun is not asked, unless the owner
  /// pressed for it.
  func switched() {
    if !enabled(), let pending, !pending.pressed { drop() }
  }
  /// «Обновить» and «Повторить»: asked again now, whatever is kept.
  func refresh(_ project: Project) {
    guard let survey = board.desks[project.id]?.survey, let now = key(project.id, survey) else {
      return
    }
    keys[project.id] = now
    queue(project, survey, now, pressed: true)
  }
  /// The kept answer on the board, against the board's survey.
  func proposal(_ project: String) -> Proposal? {
    guard let memory = cards[project]?.memory, let survey = board.desks[project]?.survey else {
      return nil
    }
    return Proposal.glance(memory, survey: survey)
  }

  private func key(_ project: String, _ survey: Survey) -> GlanceKey.Now? {
    texts().map {
      GlanceKey.now(
        project, survey, guide: $0.guide, schema: $0.schema, provider: AgentClient.provider,
        model: AgentClient.model)
    }
  }
  private func edit(_ project: String, _ change: (inout Card) -> Void) {
    var card = cards[project] ?? Card()
    change(&card)
    if cards[project] != card { cards[project] = card }
  }
  /// The next question gives way: it has cost nothing yet.
  private func drop() {
    pending?.task?.cancel()
    pending = nil
  }
  /// The same project asks anew: the question under way is stopped, and what it would say
  /// late is not kept.
  private func stop() {
    guard let running else { return }
    running.task?.cancel()
    edit(running.project.id) { card in
      card.asking = false
      card.partial = nil
    }
    self.running = nil
  }
  private func queue(_ project: Project, _ survey: Survey, _ now: GlanceKey.Now, pressed: Bool) {
    drop()
    if running?.project.id == project.id { stop() }
    failed[project.id] = nil
    var next = Request(project: project, survey: survey, key: now, pressed: pressed)
    // What is left of the pause since the board was opened, and at least the floor since
    // this survey arrived.
    let stayed = entered[project.id].map { ContinuousClock.now - $0 } ?? .zero
    let (id, pause) = (next.id, pressed ? Duration.zero : max(dwell - stayed, floor))
    next.task = Task { [weak self] in
      if pause > .zero {
        do { try await Task.sleep(for: pause) } catch { return }
      }
      // One at a time: this one waits for the one under way.
      while let busy = self?.running?.task { await busy.value }
      guard let self, !Task.isCancelled, let mine = self.pending, mine.id == id else { return }
      self.pending = nil
      guard mine.pressed || self.enabled() else { return }
      self.running = mine
      await self.request(mine)
      if self.running?.id == id { self.running = nil }
    }
    pending = next
  }

  private func request(_ asked: Request) async {
    guard let scope = board.scope?(asked.project), let texts = texts() else { return }
    let (project, id) = (asked.project.id, asked.id)
    do {
      let brief = try await brief(asked, scope)
      try Task.checkCancellation()
      // Nothing is paid yet: a question goes only for a board still on screen, or pressed for.
      guard running?.id == id, asked.pressed || entered[project] != nil else { return }
      running?.sent = true
      edit(project) { card in
        card.asking = true
        card.model = asked.key.model
        card.partial = nil
        card.failure = nil
      }
      let began = Date()
      let question = GlanceQuestion(
        brief: String(decoding: brief, as: UTF8.self), guide: texts.guide, schema: texts.schema,
        provider: asked.key.provider, model: asked.key.model, effort: "low",
        ledger: board.folder.appendingPathComponent("usage.jsonl"))
      let reply = try await ask(question) { [weak self] summary in
        Task { @MainActor in self?.heard(summary, in: project, id: id) }
      }
      try Task.checkCancellation()
      let answer = try GlanceAnswer.strict(reply.answer)
      // The rows are judged against the survey of the question, or the board's now when it
      // is the same project with its leftovers read since.
      let now = board.desks[project]?.survey
      let survey =
        now.map { GlanceKey.composition(project, $0) == asked.key.composition } == true
        ? now ?? asked.survey : asked.survey
      let judged = Proposal.judge(answer, survey: survey)
      keep(
        GlanceMemory(
          key: asked.key.full, composition: asked.key.composition, guide: asked.key.guide,
          provider: asked.key.provider.rawValue, model: asked.key.model, effort: "low",
          at: Date().timeIntervalSince1970, seconds: Date().timeIntervalSince(began),
          answer: answer, judged: judged.judged, dropped: judged.dropped,
          usage: reply.usage.flatMap { try? JSONDecoder.wire.decode(GlanceUsage.self, from: $0) }
        ), for: project)
    } catch {
      guard !Task.isCancelled, running?.id == id else { return }
      failed[project] = asked.key.full
      edit(project) { card in
        card.asking = false
        card.partial = nil
        card.failure = error.localizedDescription
      }
    }
  }
  /// An answer that landed is kept under its project and key, also when the owner moved on;
  /// it does not cover a kept answer that holds for the project now.
  private func keep(_ memory: GlanceMemory, for project: String) {
    let now = keys[project]
    if let kept = cards[project]?.memory, kept.key == now?.full, memory.key != kept.key {
      edit(project) { card in
        card.asking = false
        card.partial = nil
      }
      return
    }
    memory.save(board.folder, project: project)
    edit(project) { card in
      card.memory = memory
      card.stale = now.flatMap { memory.cause($0) }
      card.asking = false
      card.partial = nil
    }
  }
  /// The engine's text of the survey with the leftovers outside the folder: the one the
  /// board's look printed after the survey on screen, when the board's opening asks about it
  /// and the survey is the one the question is for; otherwise asked of the engine.
  private func brief(_ asked: Request, _ scope: [String]) async throws -> Data {
    let (project, desk) = (asked.project.id, board.desks[asked.project.id])
    if !asked.pressed, let told = desk?.brief, told.revision == desk?.revision,
      let survey = desk?.survey,
      GlanceKey.composition(project, survey) == asked.key.composition
    {
      return try await told.text.value
    }
    return try await board.run(["survey"] + scope + board.config + ["--brief", "--tails"])
  }
  /// The summary as it arrives grows; a piece that came late is no step back.
  private func heard(_ summary: String, in project: String, id: UUID) {
    guard running?.id == id else { return }
    edit(project) { card in
      if summary.count > (card.partial?.count ?? 0) { card.partial = summary.plain(600) }
    }
  }
}
