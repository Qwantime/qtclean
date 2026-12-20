import Foundation

// The engine's answers about trimming a project, decoded in one place: when the engine changes
// a shape, this file is the one edit. Decoding is lenient: unknown fields are ignored, a missing
// optional field is `nil`, a missing list is empty, and every number may be `nil` when the
// engine did not measure it.

/// A list that may be missing or `null` in the engine's answer: then it is empty.
@propertyWrapper
struct Lenient<Element: Decodable>: Decodable {
  var wrappedValue: [Element]
  init(wrappedValue: [Element]) { self.wrappedValue = wrappedValue }
  init(from decoder: Decoder) throws {
    let value = try decoder.singleValueContainer()
    wrappedValue = value.decodeNil() ? [] : try value.decode([Element].self)
  }
}
extension KeyedDecodingContainer {
  func decode<Element>(_ type: Lenient<Element>.Type, forKey key: Key) throws -> Lenient<Element> {
    try decodeIfPresent(type, forKey: key) ?? Lenient(wrappedValue: [])
  }
}

/// `survey`: the project by groups of rows, what stays whatever is ticked, and two ready choices.
struct Survey: Decodable {
  struct Git: Decodable {
    var repository: Bool?
    /// The larger repository the folder lies in, when it is not one of its own.
    var enclosing, branch, remote: String?
    var changed, untracked, localOnlyCommits, stashes: Int?
    var lastCommitAt: Double?
  }
  /// A quick fact about the archive. A plan with a snapshot is where it is really asked.
  struct Ready: Decodable {
    var configured, reachable: Bool?
    var repo: String?
  }
  enum State: String, Decodable {
    case free, locked, held
    /// A state a newer engine names counts as `held`: the app cuts nothing it does not know.
    init(from decoder: Decoder) throws {
      self = State(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .held
    }
  }
  struct Row: Decodable, Identifiable {
    /// Opaque: never derived from a path nor compared with one.
    let id: String
    var parent: String?
    let title: String
    var kind, path, name: String?
    var bytes: Int64?
    var changedAt: Double?
    let state: State
    var reason: String?
    @Lenient var cautions: [String]
    var restorable: Bool?
    var finding: String?
  }
  /// What a group or a folder holds beyond the rows it shows.
  struct More: Decodable, Equatable {
    var count: Int?
    var bytes: Int64?
  }
  /// The note an earlier cut of the Git history left: when it was cut.
  struct Cut: Decodable {
    var time: Double?
  }
  struct Group: Decodable, Identifiable {
    let id: String
    /// Where the space lies, each byte in one group: not what the group's tick takes.
    var bytes: Int64?
    /// A row of the group has no size: `bytes` is what is known, at least.
    var bytesAtLeast: Bool?
    @Lenient var rows: [Row]
    var more: More?
    var cut: Cut?
  }
  struct Stays: Decodable {
    var bytes: Int64?
    /// `nil` when Git does not know.
    var untracked: [String]?
    var settings: [String]?
  }
  struct Presets: Decodable {
    @Lenient var squeeze: [String]
    @Lenient var code: [String]
  }
  var project, root: String?
  var bytes: Int64?
  /// Other projects of the inventory inside the folder: not looked into, and not in `bytes`.
  var nested: Int?
  var git: Git?
  var archive: Ready?
  @Lenient var groups: [Group]
  var stays: Stays?
  var presets: Presets?
  /// The project's newest record whose file still exists, or, when the disk of the newest
  /// does not answer, that it is not known.
  struct Record: Decodable, Equatable {
    var file: String?
    var at: Double?
    var title: String?
    var partial: Bool?
    var unknown: Bool?
  }
  var record: Record?
  /// The session logs a record would be given now, and what they take.
  struct Logs: Decodable, Equatable {
    var count: Int?
    var bytes: Int64?
  }
  var logs: Logs?
}

/// `survey --inside`: the direct children of a folder row.
struct Unfolded: Decodable {
  @Lenient var rows: [Survey.Row]
  var more: Survey.More?
}

/// What the owner ticked, on stdin of `trim-plan` and `trim-apply`. `unlock` names the locked
/// rows the owner opened by a press on that very row; `inside`, the unfolded folders, parents
/// first.
struct Choice: Codable, Equatable {
  var cut: [String]
  var unlock: [String] = []
  var inside: [String] = []
  var snapshot = false
}

/// `trim-plan` and `whole-plan`: the steps in the order they run, what stays, what stands in the
/// way, and the token of the owner's word on exactly this plan.
struct TrimPlan: Decodable {
  struct Step: Decodable {
    var kind, name, path: String?
    var bytes: Int64?
    /// The size was measured only in part: the object is at least that large.
    var partial: Bool?
    var effect: String?
    /// The object goes to the Finder Trash, rather than out by Git or Docker.
    var trash: Bool?
    /// The owner's confirmation of this step lifts a lock.
    var lifts: Bool?
    /// A step of the Git store: what it frees is known once it is done.
    var store: Bool { kind == "history" }
  }
  struct Stay: Decodable {
    var kind, name, reason: String?
  }
  struct Blocker: Decodable {
    var reason, lift: String?
  }
  /// The archive as a whole-project plan sees it, and what a snapshot or an export that may
  /// stand in for it leaves out and takes.
  struct Vault: Decodable {
    struct Excluded: Decodable {
      var path: String
      var bytes: Int64?
    }
    var configured, reachable: Bool?
    var repo, problem: String?
    @Lenient var excluded: [Excluded]
    @Lenient var volumes: [String]
  }
  /// The export a whole-project plan was asked to stand on, as far as the engine read it.
  struct Parcel: Decodable {
    var file: String?
    var takenAt: Double?
    @Lenient var volumes: [String]
    var sha256: String?
  }
  var project, root: String?
  var bytes: Int64?
  @Lenient var steps: [Step]
  @Lenient var stays: [Stay]
  @Lenient var blockers: [Blocker]
  /// What the owner should read before confirming, each once: what his checks said about the
  /// objects of the steps, and the whole-project plan's notes.
  @Lenient var cautions: [String]
  /// What leaves the disk. The whole-project plan does not say: then it is the steps' sum.
  var frees: Int64?
  var token: String?
  /// What stands in for a whole project: `archive`, `none` or `export`.
  var keep: String?
  var archive: Vault?
  var export: Parcel?
  /// How far a whole-project plan searched other projects' manifests for this one: how many,
  /// how many could not be read, and whether the inventory that listed them had limits.
  struct Checked: Decodable, Equatable {
    var manifests: Int?
    var unread: Int?
    var partial: Bool?
  }
  var checked: Checked?

  /// The steps that remove something: all but the snapshot and the export that stands in for it.
  var cuts: [Step] { steps.filter { $0.kind != "snapshot" && $0.kind != "export" } }
  /// What the cuts free: the known sizes, and whether a step outside the Git store has none
  /// or was measured only in part.
  var weight: Board.Weight { frees.map { Board.Weight(bytes: $0) } ?? Self.weigh(cuts) }
  static func weigh(_ cuts: [Step]) -> Board.Weight {
    let sized = cuts.filter { !$0.store }
    let known = sized.compactMap(\.bytes)
    return Board.Weight(
      bytes: known.isEmpty && !sized.isEmpty ? nil : known.reduce(0, +),
      partial: known.count < sized.count || sized.contains { $0.partial == true })
  }
}

/// `trim-apply` and `whole-remove`: what was done, in the order it was done.
struct TrimReceipt: Decodable {
  struct Removed: Decodable {
    var kind, name, path: String?
  }
  struct Verified: Decodable {
    var errors: Int?
  }
  /// The Git store before and after a pack.
  struct Packed: Decodable {
    var before, after: Int64?
  }
  /// A cut of the history: where the history went and whether Git found the store whole after.
  struct Shallow: Decodable {
    /// `remote` or `bundle`.
    var way: String?
    var before, after: Int64?
    var commitsBefore: Int?
    @Lenient var snapshots: [String]
    var checked: Bool?
  }
  struct History: Decodable {
    var compact: Packed?
    var shallow: Shallow?
  }
  var root: String?
  /// Full ids of the snapshots taken.
  @Lenient var snapshots: [String]
  @Lenient var verified: [Verified]
  /// Removed outright, by Git or Docker.
  @Lenient var removed: [Removed]
  @Lenient var moved: [Outcome.Transfer]
  var history: History?
  @Lenient var kept: [TrimPlan.Stay]
  var freed: Int64?
  /// The export that stood in for the snapshot, read whole before the first removal.
  var export: TrimPlan.Parcel?
  /// Why the run did not finish, in the engine's words.
  var stopped: String?
  /// Every chosen step was done. An older engine does not say: then it is no `stopped`.
  var done: Bool?

  /// Something left the disk or the Git store changed.
  var changed: Bool {
    !moved.isEmpty || !removed.isEmpty || history?.compact != nil || history?.shallow != nil
  }
  var finished: Bool { done ?? (stopped == nil) }
}

/// One line of progress of a run: the snapshot's, or the line before each step.
struct RunLine: Decodable {
  var progress: String
  var index, of: Int?
  var kind, name, path: String?
}

/// `history-restore`: how many commits the history has once it is back.
struct Restored: Decodable {
  var commits: Int?
}
