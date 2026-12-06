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
        .number.precision(.fractionLength(cost < 10 ? 2 : 0)).locale(Locale(identifier: "ru_RU")))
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
