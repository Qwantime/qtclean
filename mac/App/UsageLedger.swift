import Foundation

/// What the agent spent. The engine appends one line to `usage.jsonl` after every turn.
struct UsageLedger {
  struct Entry: Decodable {
    let at: Double
    var project, name, source, agent, model, effort: String?
    var input, output, cacheRead, cacheWrite, millis, steps: Int?
    var costUsd: Double?
    var tokens: Int { (input ?? 0) + (output ?? 0) + (cacheRead ?? 0) + (cacheWrite ?? 0) }
  }
  struct Total: Equatable {
    var cost = 0.0
    var tokens = 0
    var turns = 0
    static func + (a: Total, b: Entry) -> Total {
      Total(cost: a.cost + (b.costUsd ?? 0), tokens: a.tokens + b.tokens, turns: a.turns + 1)
    }
  }
  struct Share: Identifiable {
    let id: String
    let total: Total
  }
  let entries: [Entry]

  /// A missing or unreadable ledger is an empty one. A damaged line is skipped.
  init(_ url: URL) {
    let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
    let decoder = JSONDecoder.wire
    entries = text.split(separator: "\n").compactMap {
      try? decoder.decode(Entry.self, from: Data($0.utf8))
    }
  }
  func total(since start: Date? = nil) -> Total {
    let from = start?.timeIntervalSince1970 ?? 0
    return entries.filter { $0.at >= from }.reduce(Total(), +)
  }
  var today: Total { total(since: Calendar.current.startOfDay(for: Date())) }
  var week: Total { total(since: Date().addingTimeInterval(-7 * 86400)) }
  var byProject: [Share] { shares { $0.name ?? $0.project ?? "Без проекта" } }
  var byModel: [Share] { shares { $0.model ?? "Модель не указана" } }

  /// The largest spender first.
  private func shares(_ key: (Entry) -> String) -> [Share] {
    Dictionary(grouping: entries, by: key).map {
      Share(id: $0.key, total: $0.value.reduce(Total(), +))
    }
    .sorted { ($0.total.cost, $1.id) > ($1.total.cost, $0.id) }
  }
  /// Dollars at the API list price. A subscription does not bill this amount.
  static func money(_ cost: Double) -> String {
    "$"
      + cost.formatted(
        .number.precision(.fractionLength(cost < 10 ? 2 : 0)).locale(Wording.locale))
  }
}

/// The app's own one-shot requests write the same ledger the engine writes for a terminal.
extension UsageLedger {
  static var home: URL { Store.home.appendingPathComponent("usage.jsonl") }

  /// One request to Claude Code as a ledger line, from the result its CLI prints as JSON.
  /// Nothing when the result names no tokens.
  static func line(
    claude reply: [String: Any], source: String, model: String, effort: String,
    at: Date = Date()
  ) -> Data? {
    var spent = (input: 0, output: 0, read: 0, write: 0)
    if let models = reply["modelUsage"] as? [String: [String: Any]], !models.isEmpty {
      for usage in models.values {
        spent.input += usage["inputTokens"] as? Int ?? 0
        spent.output += usage["outputTokens"] as? Int ?? 0
        spent.read += usage["cacheReadInputTokens"] as? Int ?? 0
        spent.write += usage["cacheCreationInputTokens"] as? Int ?? 0
      }
    } else if let usage = reply["usage"] as? [String: Any] {
      // An older CLI reports only the totals of the request.
      spent.input = usage["input_tokens"] as? Int ?? 0
      spent.output = usage["output_tokens"] as? Int ?? 0
      spent.read = usage["cache_read_input_tokens"] as? Int ?? 0
      spent.write = usage["cache_creation_input_tokens"] as? Int ?? 0
    }
    return line(
      agent: "claude", source: source, model: model, effort: effort, at: at, spent: spent,
      cost: reply["total_cost_usd"] as? Double, millis: reply["duration_ms"] as? Int,
      steps: reply["num_turns"] as? Int)
  }
  /// The same for Codex, from the event that completes its turn. Codex names no price.
  static func line(
    codex completed: [String: Any], source: String, model: String, effort: String,
    at: Date = Date()
  ) -> Data? {
    let usage = completed["usage"] as? [String: Any] ?? [:]
    let cached = usage["cached_input_tokens"] as? Int ?? 0
    return line(
      agent: "codex", source: source, model: model, effort: effort, at: at,
      spent: (
        max(0, (usage["input_tokens"] as? Int ?? 0) - cached),
        usage["output_tokens"] as? Int ?? 0, cached, 0
      ), cost: nil, millis: nil, steps: 1)
  }
  /// A record QtArchitect wrote, or tried to, from the usage it reported, under `record`.
  static func line(
    record usage: RecordResult.Usage, agent: String, model: String, effort: String, steps: Int,
    at: Date = Date()
  ) -> Data? {
    let seconds = usage.seconds.flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
    return line(
      agent: agent, source: "record", model: model, effort: effort, at: at,
      spent: (usage.input ?? 0, usage.output ?? 0, usage.cacheRead ?? 0, usage.cacheWrite ?? 0),
      cost: usage.costUsd, millis: seconds.map { Int(min($0, 86_400) * 1000) }, steps: steps)
  }
  private static func line(
    agent: String, source: String, model: String, effort: String, at: Date,
    spent: (input: Int, output: Int, read: Int, write: Int), cost: Double?, millis: Int?,
    steps: Int?
  ) -> Data? {
    guard spent.input + spent.output + spent.read + spent.write > 0 else { return nil }
    var record: [String: Any] = [
      "at": Int(at.timeIntervalSince1970), "source": source, "agent": agent, "model": model,
      "effort": effort, "input": spent.input, "output": spent.output, "cache_read": spent.read,
      "cache_write": spent.write, "millis": millis ?? 0, "steps": steps ?? 0,
    ]
    if let cost { record["cost_usd"] = cost }
    return try? JSONSerialization.data(withJSONObject: record, options: [.sortedKeys])
  }
  /// Adds one line at the end of the ledger, the way the engine does: the two never write
  /// over each other. A ledger that cannot be written costs the figure, not the answer.
  static func append(_ line: Data?, to ledger: URL) {
    guard let line else { return }
    try? FileManager.default.createDirectory(
      at: ledger.deletingLastPathComponent(), withIntermediateDirectories: true,
      attributes: [.posixPermissions: 0o700])
    let file = open(ledger.path, O_WRONLY | O_APPEND | O_CREAT, 0o600)
    guard file >= 0 else { return }
    let handle = FileHandle(fileDescriptor: file, closeOnDealloc: true)
    try? handle.write(contentsOf: line + Data("\n".utf8))
  }
}

/// The subscription's windows as Claude Code last told the engine, kept in `limits.json`.
struct UsageLimits: Decodable {
  struct Window: Decodable {
    var used, resetsAt: Double?
  }
  var fiveHour, sevenDay: Window?

  init?(_ url: URL) {
    guard let data = try? Data(contentsOf: url),
      let limits = try? JSONDecoder.wire.decode(Self.self, from: data)
    else { return nil }
    self = limits
  }
  /// "лимит подписки: 23 % за 5 часов, сброс в 21:00 · 34 % за 7 дней". A window that has
  /// reset since the reading says nothing any more.
  func line(now: Date = Date()) -> String? {
    func share(_ window: Window?) -> (percent: String, resets: Date?)? {
      guard let used = window?.used else { return nil }
      let resets = window?.resetsAt.map(Date.init(timeIntervalSince1970:))
      if let resets, resets <= now { return nil }
      return ("\(Int((used * 100).rounded())) %", resets)
    }
    var parts: [String] = []
    if let five = share(fiveHour) {
      let time = five.resets.map {
        ", сброс в "
          + $0.formatted(Date.FormatStyle.dateTime.hour().minute().locale(Wording.locale))
      }
      parts.append(five.percent + " за 5 часов" + (time ?? ""))
    }
    if let seven = share(sevenDay) { parts.append(seven.percent + " за 7 дней") }
    return parts.isEmpty ? nil : "лимит подписки: " + parts.joined(separator: " · ")
  }
}

/// Readings taken outside the engine: the disk and what the agent spent today.
@MainActor
final class Soundings: ObservableObject {
  @Published private(set) var disk: DiskSpace?
  @Published private(set) var spentToday = 0.0
  let ledger: URL
  private let measure: () -> DiskSpace?

  init(ledger: URL, disk: @escaping () -> DiskSpace?) {
    self.ledger = ledger
    measure = disk
    self.disk = disk()
  }
  /// The disk answers at once. The ledger is a file that grows, so it is read off the main thread.
  func take() async {
    let now = measure()
    if now != disk { disk = now }
    let ledger = ledger
    let spent = await Task.detached(priority: .utility) { UsageLedger(ledger).today.cost }.value
    if spent != spentToday { spentToday = spent }
  }
}
