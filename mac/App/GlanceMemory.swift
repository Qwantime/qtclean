import CryptoKit
import Foundation

/// The quick look's answer as `triage.schema.json` has it. Rows are named by the survey's
/// short ids. Its words are the model's and are treated as untrusted text.
struct GlanceAnswer: Codable, Equatable {
  struct Group: Codable, Equatable {
    let id, cut: String
    let rows: [String]
    let why: String
  }
  let state, summary, outcome: String
  let groups: [Group]
  let look: [String]

  /// The answer, or a failure when it is not what the schema says: no guess is made. What it
  /// says is made one line and bounded.
  static func strict(_ data: Data) throws -> GlanceAnswer {
    let fail = AppError("Ответ модели не совпал со схемой разбора. Повторите запрос.")
    guard data.count <= 65536,
      let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      Set(object.keys) == ["state", "summary", "outcome", "groups", "look"],
      let answer = try? JSONDecoder().decode(GlanceAnswer.self, from: data),
      ["active", "paused", "finished", "abandoned", "unclear"].contains(answer.state),
      ["keep", "squeeze", "code", "export", "record"].contains(answer.outcome),
      answer.groups.allSatisfy({ ["all", "some", "none"].contains($0.cut) }),
      !answer.summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    else { throw fail }
    let groups = object["groups"] as? [[String: Any]] ?? []
    guard groups.allSatisfy({ Set($0.keys) == ["id", "cut", "rows", "why"] }) else { throw fail }
    return answer.cleaned
  }
  /// The model's words as one line each, bounded: the summary, a reason, at most three things
  /// to look at.
  var cleaned: GlanceAnswer {
    GlanceAnswer(
      state: state, summary: summary.plain(600), outcome: outcome,
      groups: groups.map { .init(id: $0.id, cut: $0.cut, rows: $0.rows, why: $0.why.plain(200)) },
      look: look.map { $0.plain(200) }.filter { !$0.isEmpty }.prefix(3).map { $0 })
  }
}

extension String {
  /// Text from outside as one line: what would break the line or turn its direction becomes a
  /// space, as the engine does with names from the disk, and at most `most` characters.
  func plain(_ most: Int) -> String {
    let line = String(
      String.UnicodeScalarView(
        unicodeScalars.map { scalar in
          let breaks =
            CharacterSet.controlCharacters.contains(scalar)
            || [0x2028, 0x2029].contains(scalar.value) || (0x202A...0x202E).contains(scalar.value)
            || (0x2066...0x2069).contains(scalar.value)
          return breaks ? " " : scalar
        }))
    let trimmed = line.trimmingCharacters(in: .whitespaces)
    return trimmed.count <= most ? trimmed : String(trimmed.prefix(most - 1)) + "…"
  }
}

/// What the cost of one request was, from its ledger line.
struct GlanceUsage: Codable, Equatable {
  var input, output, cacheRead, cacheWrite, millis: Int?
  var costUsd: Double?
}

/// One project's quick look kept on disk, `Triage/<project id>.json`: shown at once while the
/// project's key holds, and shown as stale while a new one is asked. It keeps the rows its
/// answer cut as they were when it landed: what «Принять предложение» may tick.
struct GlanceMemory: Codable, Equatable {
  /// A row the answer cut, the state it was in then, and the group whose reason names it.
  struct Judged: Codable, Equatable {
    let id, state, group: String
  }
  let key, composition, guide, provider, model, effort: String
  /// When it was answered, and how long the answer took.
  let at, seconds: Double
  let answer: GlanceAnswer
  let judged: [Judged]
  /// Ids, held rows and groups the answer named that the survey did not have.
  let dropped: Int
  var usage: GlanceUsage?

  /// The seconds as shown: a damaged file shows a sane figure.
  var shownSeconds: Int { seconds.isFinite ? Int(min(max(seconds.rounded(), 1), 3600)) : 1 }

  static func folder(_ app: URL) -> URL { app.appendingPathComponent("Triage", isDirectory: true) }
  static func file(_ app: URL, project: String) -> URL {
    folder(app).appendingPathComponent(GlanceKey.name(project) + ".json")
  }
  /// The kept answer; one that does not read is removed, so that it is asked anew.
  static func load(_ app: URL, project: String) -> GlanceMemory? {
    let file = file(app, project: project)
    guard let data = try? Data(contentsOf: file) else { return nil }
    guard var memory = try? JSONDecoder.wire.decode(GlanceMemory.self, from: data) else {
      try? FileManager.default.removeItem(at: file)
      return nil
    }
    memory = GlanceMemory(
      key: memory.key, composition: memory.composition, guide: memory.guide,
      provider: memory.provider, model: memory.model, effort: memory.effort, at: memory.at,
      seconds: memory.seconds, answer: memory.answer.cleaned, judged: memory.judged,
      dropped: memory.dropped, usage: memory.usage)
    return memory
  }
  func save(_ app: URL, project: String) {
    let fm = FileManager.default
    try? fm.createDirectory(
      at: Self.folder(app), withIntermediateDirectories: true,
      attributes: [.posixPermissions: 0o700])
    try? JSONEncoder.wire.encode(self).write(
      to: Self.file(app, project: project), options: .atomic)
  }
  /// Why this answer is not the project's now, by its cause; `nil` while it holds.
  func cause(_ now: GlanceKey.Now) -> String? {
    guard key != now.full else { return nil }
    if composition != now.composition { return "проект изменился" }
    if provider != now.provider.rawValue || model != now.model {
      return "модель в настройках другая"
    }
    return "инструкция разбора обновилась"
  }
}

/// What a proposal depends on, and nothing that drifts by itself.
enum GlanceKey {
  /// The parts of a project's key now, and the key.
  struct Now: Equatable {
    let composition, guide: String
    let provider: AgentProvider
    let model: String
    var full: String {
      GlanceKey.digest(
        [composition, guide, provider.rawValue, model].joined(separator: "\u{0}"))
    }
  }
  static func now(
    _ project: String, _ survey: Survey, guide: String, schema: String, provider: AgentProvider,
    model: String
  ) -> Now {
    Now(
      composition: composition(project, survey), guide: digest(digest(guide) + digest(schema)),
      provider: provider, model: model)
  }
  /// The project's composition: every row of the survey with its state and its size to two
  /// significant digits, and the facts of Git without dates. The leftovers outside the folder
  /// are not in it: what other programs keep under the project's name changes by itself, and
  /// is no reason to ask the model again.
  static func composition(_ project: String, _ survey: Survey) -> String {
    var parts = ["project", project]
    let rows = survey.groups.filter { $0.id != "tails" }.flatMap(\.rows).sorted { $0.id < $1.id }
    for row in rows { parts += [row.id, row.state.rawValue, rounded(row.bytes)] }
    let git = survey.git
    parts += [
      "git", git?.branch ?? "-", count(git?.changed), count(git?.untracked),
      count(git?.localOnlyCommits), count(git?.stashes), git?.remote ?? "-",
      git?.enclosing ?? "-", git?.repository.map(String.init) ?? "-",
    ]
    return digest(parts.joined(separator: "\u{0}"))
  }
  static func rounded(_ bytes: Int64?) -> String {
    guard let bytes else { return "-" }
    guard bytes >= 100 else { return String(bytes) }
    let scale = pow(10, floor(log10(Double(bytes))) - 1)
    return String(Int64((Double(bytes) / scale).rounded() * scale))
  }
  private static func count(_ value: Int?) -> String { value.map(String.init) ?? "-" }
  static func digest(_ text: String) -> String {
    SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
  }
  /// A file name for a project id: the id when it is plain, its digest otherwise.
  static func name(_ project: String) -> String {
    let plain = project.unicodeScalars.allSatisfy {
      CharacterSet.alphanumerics.contains($0) || "-_.".unicodeScalars.contains($0)
    }
    return plain && !project.hasPrefix(".") && !project.isEmpty ? project : digest(project)
  }
}
