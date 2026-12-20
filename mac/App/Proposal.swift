import Foundation

/// The agent's decision on rows of the survey, `desk.proposal` beside the terminal's desk.
/// Rows are named by their whole ids, each with the state it was proposed in.
struct AgentProposal: Decodable, Equatable {
  struct Entry: Decodable, Equatable {
    let id: String
    var reason: String?
    /// The row's state when the agent proposed it.
    var state: String?
  }
  var schema: Int?
  var at: Double?
  let project: String
  let scan: String
  var note: String?
  @Lenient var cut: [Entry]
  @Lenient var leave: [Entry]

  /// The proposal as the board takes it: at most 200 rows of each kind, its words one line.
  var bounded: AgentProposal {
    var bounded = self
    bounded.note = note?.plain(500)
    let line = { (entry: Entry) in
      Entry(id: entry.id, reason: entry.reason?.plain(300), state: entry.state)
    }
    bounded.cut = cut.prefix(200).map(line)
    bounded.leave = leave.prefix(200).map(line)
    return bounded
  }
}
extension Lenient: Equatable where Element: Equatable {
  static func == (a: Lenient, b: Lenient) -> Bool { a.wrappedValue == b.wrappedValue }
}

/// A judgement on a board's rows, the quick look's or the agent's, against the survey on
/// screen: the rows it proposes to cut, still in the state they were judged in, why, and what
/// it named that the survey does not have. Accepting it ticks the free rows only; a locked one
/// waits for the owner's own press on its lock.
struct Proposal: Equatable {
  enum Source { case glance, agent }
  let source: Source
  /// The rows proposed to go, in the survey's ids, without held rows.
  var cut: [String] = []
  private(set) var going: Set<String> = []
  /// Why, by row and by group.
  var reasons: [String: String] = [:]
  var why: [String: String] = [:]
  /// The rows the agent said should stay.
  var leave: Set<String> = []
  /// The outcome the model named: `keep`, `squeeze`, `code`, `export` or `record`.
  var outcome: String?
  /// What it named that the survey does not have, cannot go, or is no longer as it was.
  var dropped = 0

  init(source: Source, outcome: String? = nil) {
    self.source = source
    self.outcome = outcome
  }
  private mutating func add(_ id: String, reason: String?) {
    guard going.insert(id).inserted else { return }
    cut.append(id)
    if let reason { reasons[id] = reason }
  }

  /// The quick look's answer as it lands, against the survey of its question: a short id, the
  /// first eight characters of a row's id or the whole of a shorter one, resolves to one row;
  /// a group cut `all` takes its free rows of that moment, and no row that comes later.
  static func judge(_ answer: GlanceAnswer, survey: Survey)
    -> (judged: [GlanceMemory.Judged], dropped: Int)
  {
    var judged: [GlanceMemory.Judged] = []
    var dropped = 0
    var seen: Set<String> = []
    let byShort = Dictionary(grouping: survey.groups.flatMap(\.rows)) { String($0.id.prefix(8)) }
    for group in answer.groups {
      guard let shown = survey.groups.first(where: { $0.id == group.id }) else {
        dropped += 1
        continue
      }
      guard group.cut != "none" else { continue }
      var named = group.cut == "all" ? shown.rows.filter { $0.state == .free } : []
      for short in group.rows {
        let short = short.trimmingCharacters(in: .whitespaces)
        let found = (byShort[String(short.prefix(8))] ?? []).filter { $0.id.hasPrefix(short) }
        guard found.count == 1, let row = found.first, row.state != .held else {
          dropped += 1
          continue
        }
        named.append(row)
      }
      for row in named where seen.insert(row.id).inserted {
        judged.append(.init(id: row.id, state: row.state.rawValue, group: group.id))
      }
    }
    return (judged, dropped)
  }
  /// A kept answer on the board: its rows that the survey still has in the state they were
  /// judged in.
  static func glance(_ memory: GlanceMemory, survey: Survey) -> Proposal {
    var proposal = Proposal(source: .glance, outcome: memory.answer.outcome)
    proposal.dropped = memory.dropped
    let shown = Set(survey.groups.map(\.id))
    for group in memory.answer.groups where shown.contains(group.id) && !group.why.isEmpty {
      proposal.why[group.id] = group.why
    }
    var rows: [String: Survey.Row] = [:]
    for row in survey.groups.flatMap(\.rows) { rows[row.id] = row }
    for one in memory.judged {
      guard let row = rows[one.id], row.state.rawValue == one.state else {
        proposal.dropped += 1
        continue
      }
      proposal.add(one.id, reason: row.state == .locked ? proposal.why[one.group] : nil)
    }
    return proposal
  }

  /// The agent's proposal: a row the board does not know, that cannot go, or that is no longer
  /// in the state it was proposed in is dropped.
  static func agent(_ given: AgentProposal, desk: Board.Desk) -> Proposal {
    var proposal = Proposal(source: .agent)
    for entry in given.cut {
      guard let row = desk.row(entry.id), row.state != .held, entry.state == row.state.rawValue
      else {
        proposal.dropped += 1
        continue
      }
      proposal.add(entry.id, reason: entry.reason)
    }
    for entry in given.leave {
      guard desk.row(entry.id) != nil, !proposal.going.contains(entry.id) else {
        proposal.dropped += 1
        continue
      }
      proposal.leave.insert(entry.id)
      if let reason = entry.reason { proposal.reasons[entry.id] = reason }
    }
    return proposal
  }

  /// The proposed rows that are free now.
  func free(in desk: Board.Desk) -> [String] {
    cut.filter { desk.row($0)?.state == .free }
  }
  /// What a press on «Принять предложение» adds: the free rows not ticked yet, nor lying in a
  /// ticked folder.
  func adds(in desk: Board.Desk) -> [String] {
    free(in: desk).filter { !desk.cut.contains($0) && !desk.taken($0) }
  }
  /// The ready outcome the model named, by the identifier of its chip on the board.
  var chip: String? {
    switch outcome {
    case "squeeze": "board-preset-squeeze"
    case "code": "board-preset-code"
    case "record": "board-record-only"
    case "keep": "board-keep"
    default: nil
    }
  }
  /// What a row of the board says of this proposal: whether it is proposed, and one line,
  /// with the reason, for a locked row it advises to open and for a row with a reason.
  func mark(_ row: Survey.Row, opened: Bool) -> (proposed: Bool, line: String?) {
    let who = source == .glance ? "Модель" : "Агент"
    guard going.contains(row.id) else { return (false, reasons[row.id]) }
    let reason = reasons[row.id]
    if row.state == .locked && !opened {
      return (true, who + " советует открыть" + (reason.map { ": " + $0 } ?? ""))
    }
    return (true, source == .agent ? reason : nil)
  }
}
