import Foundation

/// The quick look's model as the contracts need it: it records every question, answers by the
/// project the engine's text names, gives the summary in pieces, and can wait or fail.
@MainActor final class GlanceStub {
  var questions: [GlanceQuestion] = []
  var answers: [String: GlanceAnswer] = ["harbor": GlanceStub.harbor, "atlas": GlanceStub.atlas]
  /// The summary in pieces, given before the answer, `pace` milliseconds apart.
  var pieces: [String] = []
  var pace = 0
  /// The next request waits until `release`.
  var holding = false
  private var held: CheckedContinuation<Void, Never>?
  /// The next request fails with these words.
  var failure: String?

  func ask(_ question: GlanceQuestion, _ partial: @escaping @Sendable (String) -> Void)
    async throws -> GlanceReply
  {
    questions.append(question)
    for piece in pieces {
      partial(piece)
      try await Task.sleep(for: .milliseconds(pace))
    }
    if holding {
      holding = false
      await withCheckedContinuation { held = $0 }
    }
    try Task.checkCancellation()
    if let failure {
      self.failure = nil
      throw AppError(failure)
    }
    let name = String(question.brief.split(separator: "\n").first?.dropFirst(8) ?? "")
    guard let answer = answers[name] else { throw AppError("Нет ответа для проекта " + name) }
    return GlanceReply(answer: try JSONEncoder().encode(answer), usage: nil)
  }
  func release() {
    held?.resume()
    held = nil
  }
  /// The projects asked about, in order.
  var asked: [String] {
    questions.map { String($0.brief.split(separator: "\n").first?.dropFirst(8) ?? "") }
  }
  /// The store's quick look answers through this stub, with the repository's guide.
  func attach(_ store: Store) {
    store.glance.ask = { question, partial in try await self.ask(question, partial) }
    store.glance.enabled = { Glance.on }
    store.glance.texts = { GlanceStub.texts }
  }

  /// An answer as the app keeps it for a project's survey now, judged against that survey.
  static func kept(
    _ answer: GlanceAnswer, _ project: String, _ survey: Survey, model: String = "opus",
    seconds: Double = 9, guide: String? = nil
  ) -> GlanceMemory {
    let now = GlanceKey.now(
      project, survey, guide: guide ?? texts.guide, schema: texts.schema, provider: .claude,
      model: model)
    let judged = Proposal.judge(answer, survey: survey)
    return GlanceMemory(
      key: now.full, composition: now.composition, guide: now.guide, provider: "claude",
      model: model, effort: "low", at: Date().timeIntervalSince1970, seconds: seconds,
      answer: answer, judged: judged.judged, dropped: judged.dropped)
  }
  /// `triage.md` and its schema as the app bundles them.
  static var texts: (guide: String, schema: String) {
    let agent = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
      .appendingPathComponent("mac/Agent")
    let guide = try? String(
      contentsOf: agent.appendingPathComponent("triage.md"), encoding: .utf8)
    let schema = try? String(
      contentsOf: agent.appendingPathComponent("triage.schema.json"), encoding: .utf8)
    return (guide ?? "", schema ?? "")
  }

  /// The fixture's `harbor` as a model would judge it: rows by their short ids, a locked row
  /// proposed, and a row that does not exist, a held row and a group the survey has not.
  static let harbor = GlanceAnswer(
    state: "active",
    summary:
      "В работе: последний коммит позавчера, всё отправлено на origin. Советую сжать проект и убрать вывод прогонов: освободится около 81 ГБ.",
    outcome: "squeeze",
    groups: [
      .init(id: "rebuild", cut: "all", rows: [], why: "Всё вернёт сборка или установка."),
      .init(
        id: "worktrees", cut: "some", rows: ["w-clean"],
        why: "Чистая слитая копия уходит, в harbor-wip несохранённая работа."),
      .init(
        id: "history", cut: "some", rows: ["h-compact"],
        why: "Упаковка хранилища ничего не теряет."),
      .init(
        id: "agents", cut: "some", rows: ["a-desk"],
        why: "Журналы сессий нужны для записи проекта, рабочие копии агентов уходят."),
      .init(
        id: "backups", cut: "some", rows: ["b-old", "b-dumps", "zz-ghost1"],
        why: "Дампы перекрыты более новой копией на сервере, старые копии тоже."),
      .init(
        id: "local", cut: "some", rows: ["l-output", "l-live"],
        why: "output — вывод прогонов, новый прогон даст его снова."),
      .init(id: "docker", cut: "none", rows: [], why: "Том harbor_pg держит работающая база."),
      .init(id: "vault-x", cut: "all", rows: [], why: "Такой группы в разборе нет."),
    ],
    look: [
      "В media лежат исходники съёмок: решите сами, нужны ли они на этом диске.",
      "В .config/harbor совпало только имя проекта: проверьте, чьё это.",
    ])
  static let atlas = GlanceAnswer(
    state: "paused",
    summary: "На паузе: две недели без коммитов, всё отправлено. Советую сжать проект: освободится 8,7 ГБ.",
    outcome: "squeeze",
    groups: [.init(id: "rebuild", cut: "all", rows: [], why: "Сборку SwiftPM вернёт swift build.")],
    look: [])
  /// `harbor`'s answer that also cuts all of the leftovers outside the folder.
  static var harborTails: GlanceAnswer {
    GlanceAnswer(
      state: harbor.state, summary: harbor.summary, outcome: harbor.outcome,
      groups: harbor.groups + [
        .init(id: "tails", cut: "all", rows: [], why: "Кэши по имени проекта соберутся снова.")
      ], look: harbor.look)
  }
  /// What the free rows of `harbor`'s answer are: what «Принять предложение» ticks.
  static let harborFree = [
    "r-target", "r-modules", "r-next", "w-clean", "h-compact", "a-desk", "b-old", "l-output",
  ]
}
