import Foundation

/// The engine's trim as the board's contracts need it: fixed answers for the fixture projects,
/// a record of every command and of what it was fed, plans built from the choice on stdin, and
/// progress the way `vault backup` reports it. It moves nothing.
@MainActor final class TrimStub {
  var calls: [[String]] = []
  var inputs: [String?] = []
  /// The next plan, run or unfold is refused with these words.
  var refusal: String?
  /// A plan with a snapshot is blocked by the archive.
  var blocked = false
  /// The run stops after its first move, with these words.
  var stopped: String?
  /// The history was cut earlier.
  var cut = false
  /// Milliseconds the tails take, and between two lines of progress.
  var tailsPace = 0
  var pace = 20
  /// The scan of the report the engine reads: a question with another is refused.
  var scan = "gallery-scan"
  /// Rows that are no longer there, and rows whose state changed since the first survey.
  var gone: Set<String> = []
  var changes: [String: (state: String, reason: String?)] = [:]
  /// A run asked to stop ends without a receipt.
  var silent = false
  /// A cut of the history whose check after the boundary fails.
  var unchecked = false
  /// Leftovers outside the folder found since the first survey.
  var added: [[String: Any]] = []
  /// The record of `harbor` the survey names, and the session logs a record would get.
  var record: [String: Any]?
  var logs: [String: Any] = ["count": 3, "bytes": 372]
  /// Facts of Git that differ from the fixture's, and a survey that is refused.
  var gitFacts: [String: Any] = [:]
  var surveyFails = false
  /// Projects of the inventory inside `harbor`'s folder.
  var nested: Int?
  /// `survey --both`: the text for a model waits after the survey's line while `holdBrief`, or
  /// fails with `briefFails`; `briefNote` ends it. A look the board stopped there is counted.
  var holdBrief = false
  var briefFails: String?
  var briefNote = ""
  private(set) var stoppedLooks = 0
  /// The looks whose survey line was printed.
  private(set) var looked = 0
  /// The run hangs at its first step and heeds no stop, until `release`.
  var hang = false
  private var hung: CheckedContinuation<Void, Never>?
  /// What a run removes is gone from the surveys after it, as on a disk.
  var follows = false
  /// The whole-project plan: whether the archive is set up, whether a container of the project
  /// is at work, and whether the project changed after an export.
  var archiveSet = true
  var running = false
  var exportStale = false
  /// The plan answers for the archive whatever it was asked for.
  var misplan = false
  /// A volume changed after the export; a linked checkout is in use, which blocks under `none`.
  var volumeChanged = false
  var checkoutBusy = false
  /// The notes of the whole-project plan; without them it has no such field.
  var wholeCautions: [String]?
  /// How far the whole-project plan searched other projects' manifests; without it the plan
  /// has no such field. And whether its folder was measured only in part.
  var wholeChecked: [String: Any]?
  var folderPartial = false
  private var tokens = 0
  private(set) var token: String?
  /// What the last whole-project plan was asked to keep: the token is sealed with it.
  private(set) var planned: String?
  let vault = VaultStub()

  static let home = Fixture.home
  static let root = home + "/Work/harbor"
  /// The fixture's rows as the engine sees them now: without those gone, with changed states.
  func now(_ rows: [[String: Any]]) -> [[String: Any]] {
    rows.compactMap { row in
      let id = row["id"] as? String ?? ""
      guard !gone.contains(id) else { return nil }
      guard let change = changes[id] else { return row }
      var changed = row
      changed["state"] = change.state
      changed["reason"] = change.reason ?? NSNull()
      return changed
    }
  }
  /// Every row the stub knows, by id.
  static var known: [String: [String: Any]] {
    let all = groups.flatMap(\.2) + tails + listings.values.flatMap(\.0)
    return Dictionary(all.map { ($0["id"] as! String, $0) }, uniquingKeysWith: { a, _ in a })
  }

  private func json(_ value: Any) throws -> Data {
    try JSONSerialization.data(withJSONObject: value)
  }
  private func project(_ args: [String]) -> String {
    args.firstIndex(of: "--project").map { args[$0 + 1] } ?? ""
  }
  func survey(_ project: String, tails: Bool) -> [String: Any] {
    var git: [String: Any] = [
      "repository": true, "enclosing": NSNull(), "branch": "main", "changed": 0, "untracked": 5,
      "local_only_commits": 0, "stashes": 0, "remote": "origin",
      "last_commit_at": Fixture.now - 2 * 86400,
    ]
    git.merge(gitFacts) { $1 }
    let archive: [String: Any] = [
      "configured": true, "reachable": true, "repo": VaultStub.repo,
    ]
    switch project {
    case "harbor":
      var groups: [[String: Any]] = Self.groups.map { id, gigabytes, rows in
        var group: [String: Any] = [
          "id": id, "bytes": gigabytes.map { Int64($0 * 1_000_000_000) } ?? NSNull(),
          "rows": now(rows), "more": NSNull(),
        ]
        if id == "local" {
          group["more"] = ["count": 1716, "bytes": 3_200_000_000]
          // `scratch.sqlite` has no size: the group's is what is known, at least.
          group["bytes_at_least"] = true
        }
        if id == "history" {
          group["cut"] = cut ? ["time": Fixture.now - 12 * 86400, "way": "server"] : NSNull()
        }
        return group
      }
      if tails {
        groups.append(["id": "tails", "bytes": 400_000_000, "rows": now(Self.tails + added)])
      }
      return [
        "project": "harbor", "root": Self.root, "bytes": 46_200_000_000,
        "nested": nested ?? NSNull(), "git": git, "archive": archive, "groups": groups,
        "stays": [
          "bytes": 310_000_000,
          "untracked": ["notes.md", "draft/plan.md", "scratch/a.txt", "scratch/b.txt", "todo.txt"],
          "settings": [".env"],
        ],
        "presets": ["squeeze": Self.squeeze, "code": Self.code + (tails ? ["t-cache"] : [])],
        "record": record ?? NSNull(), "logs": logs,
      ]
    case "atlas":
      return [
        "project": "atlas", "root": Self.home + "/Work/atlas", "bytes": 21_600_000_000,
        "git": git, "archive": archive,
        "groups": [
          [
            "id": "rebuild", "bytes": 8_700_000_000,
            "rows": [
              Self.row(
                "x-build", "SwiftPM · результаты сборки", Self.home + "/Work/atlas/.build", 8.7,
                restorable: true)
            ],
          ]
        ],
        "stays": ["bytes": 12_900_000_000, "untracked": [String](), "settings": [String]()],
        "presets": ["squeeze": ["x-build"], "code": ["x-build"]],
      ]
    default:
      // A folder without Git, and nothing in it but the work itself.
      return [
        "project": project, "root": Self.home + "/Work/" + project, "bytes": 1_100_000_000,
        "git": ["repository": false], "archive": ["configured": false, "reachable": false],
        "groups": [], "stays": ["bytes": 1_100_000_000, "untracked": NSNull(), "settings": []],
        "presets": ["squeeze": [], "code": []],
      ]
    }
  }

  func run(_ args: [String]) async throws -> Data {
    calls.append(args)
    inputs.append(nil)
    switch args.first {
    case "survey":
      let inside = zip(args, args.dropFirst()).filter { $0.0 == "--inside" }.map(\.1)
      if let last = inside.last {
        if let refusal {
          self.refusal = nil
          throw AppError(refusal)
        }
        if let lost = inside.first(where: gone.contains) {
          throw AppError("Разбор устарел: строки \(lost) в нём больше нет. Обновите разбор.")
        }
        guard let (rows, more) = Self.listings[last] else {
          let title = Self.known[last]?["title"] as? String ?? last
          let why =
            Self.known[last]?["state"] as? String == "held"
            ? Self.known[last]?["reason"] as? String ?? "" : "это не папка проекта."
          throw AppError("Строку «\(title)» нельзя раскрыть: \(why)")
        }
        return try json(["rows": now(rows), "more": more.map { $0 as Any } ?? NSNull()])
      }
      if surveyFails && !args.contains("--brief") {
        throw AppError("Разбор не прочитан: диск проекта не ответил.")
      }
      let tails = args.contains("--tails")
      if args.contains("--brief") { return Data(Self.brief(project(args)).utf8) }
      // The answer is what the engine looked at when it was asked, however long it takes.
      var answer = try json(survey(project(args), tails: tails))
      if args.contains("--both") {
        let told = try json(["brief": Self.brief(project(args)) + briefNote])
        answer = answer + Data([0x0A]) + told + Data([0x0A])
      }
      if tails && tailsPace > 0 { try await Task.sleep(for: .milliseconds(tailsPace)) }
      return answer
    case "whole-plan":
      tokens += 1
      token = "whole-\(tokens)"
      planned = Self.keep(args)
      return try json(wholePlan(token!, keep: planned ?? "archive"))
    case "owner-preview": return Data("[]".utf8)
    case "vault": return try vault.read(args)
    default: throw AppError("Ядро не знает команду " + (args.first ?? ""))
    }
  }

  func stream(_ args: [String], _ input: Data?, _ line: @escaping (Data) -> Void) async throws
    -> Data
  {
    calls.append(args)
    inputs.append(input.map { String(decoding: $0, as: UTF8.self) })
    if let refusal {
      self.refusal = nil
      throw AppError(refusal)
    }
    if ["trim-plan", "trim-apply", "whole-remove"].contains(args.first ?? ""),
      args.firstIndex(of: "--scan").map({ args[$0 + 1] }) != scan
    {
      throw AppError("Отчёт сменился. Повторите действие.")
    }
    /// One line of progress, then a pause. A stop arrives as the task's cancellation.
    func progress(_ stage: String, _ item: String, _ percent: Double) async throws {
      line(
        try json([
          "progress": stage, "item": item, "percent": percent,
          "bytes_done": Int(percent * 380_000_000), "total_bytes": 380_000_000,
        ]))
      try? await Task.sleep(for: .milliseconds(pace))
    }
    let confirm = args.firstIndex(of: "--confirm").map { args[$0 + 1] }
    switch args.first {
    case "trim-plan":
      let choice = try JSONDecoder().decode(Choice.self, from: input ?? Data())
      if let lost = choice.inside.first(where: gone.contains) {
        throw AppError("Разбор устарел: строки \(lost) в нём больше нет. Обновите разбор.")
      }
      tokens += 1
      token = "plan-\(tokens)"
      return try json(plan(choice, token: token!))
    case "trim-apply", "whole-remove":
      let whole = args.first == "whole-remove"
      // The engine seals what stands in for the project into the token.
      guard confirm == token, !whole || Self.keep(args) == planned else {
        throw AppError("Проект изменился после показа плана. Запросите план заново.")
      }
      let choice = whole ? nil : try JSONDecoder().decode(Choice.self, from: input ?? Data())
      let keep = Self.keep(args) ?? "archive"
      let snapshot = whole ? keep == "archive" : choice?.snapshot == true
      let plan = whole ? wholePlan(token!, keep: keep) : self.plan(choice!, token: token!)
      // A stop during the snapshot removes nothing: the engine's receipt says it was stopped.
      if snapshot {
        for percent in [0.3, 0.8] {
          try await progress("backup", "project", percent)
          if Task.isCancelled {
            if silent { throw AppError("Операция прервана.") }
            return try json(
              receipt(plan, snapshot: false, whole: whole, upTo: 0, stopped: "Операция прервана."))
          }
        }
      }
      // A line before each step. A stop is heeded between steps: the step in hand is finished.
      let steps = (plan["steps"] as? [[String: Any]] ?? []).filter {
        $0["kind"] as? String != "snapshot"
      }
      for (index, step) in steps.enumerated() {
        if Task.isCancelled {
          if silent { throw AppError("Операция прервана.") }
          let said =
            index == 0
            ? "Остановлено по вашей команде до первого шага. Ничего не удалено."
            : "Остановлено по вашей команде после шага \(index) из \(steps.count)."
          return try json(
            receipt(plan, snapshot: snapshot, whole: whole, upTo: index, stopped: said))
        }
        line(
          try json([
            "progress": "step", "index": index + 1, "of": steps.count,
            "kind": step["kind"] ?? NSNull(), "name": step["name"] ?? NSNull(),
            "path": step["path"] ?? NSNull(),
          ]))
        if hang {
          hang = false
          await withCheckedContinuation { hung = $0 }
        }
        try? await Task.sleep(for: .milliseconds(pace))
      }
      return try json(receipt(plan, snapshot: snapshot, whole: whole))
    case "history-restore":
      try await progress("restore", "files", 0.5)
      return try json(["commits": 812])
    default: throw AppError("Ядро не знает команду " + (args.first ?? ""))
    }
  }
}

extension TrimStub {
  /// The value of `--keep`, as a whole-project command names it.
  static func keep(_ args: [String]) -> String? {
    args.firstIndex(of: "--keep").map { args[$0 + 1] }
  }
  /// The last call of a command, with what it was fed.
  func last(_ command: String) -> (args: [String], input: String?) {
    guard let at = calls.lastIndex(where: { $0.first == command }) else { return ([], nil) }
    return (calls[at], inputs[at])
  }
  /// The choice the last plan was asked for.
  func sent() -> Choice? {
    last("trim-plan").input.flatMap { try? JSONDecoder().decode(Choice.self, from: Data($0.utf8)) }
  }
  /// How many surveys of a project were asked, the tails included and the folders and the
  /// texts for a model not.
  func surveys(_ project: String = "harbor") -> Int {
    calls.filter {
      $0.first == "survey" && !$0.contains("--inside") && !$0.contains("--brief")
        && $0.contains(project)
    }.count
  }
  /// The engine's text of a survey, as a model reads it: its first line names the project.
  static func brief(_ project: String) -> String {
    "Project \(project)\nFolder: ~/Work/\(project)\nColumns: id, size on disk, state, kind, place.\n"
  }
  /// A store whose engine is this stub, with the fixture's inventory.
  /// A hung run goes on.
  func release() {
    hung?.resume()
    hung = nil
  }
  /// A command's answer line by line, as the engine prints it. Of `survey --both` the survey's
  /// line comes first and the text for a model only after `holdBrief`; a look the board stops
  /// meanwhile prints no more.
  func lines(_ args: [String], _ line: @escaping @Sendable (Data) -> Void) async throws -> Data {
    let all = try await run(args)
    let printed = all.split(separator: 0x0A)
    guard let first = printed.first else { return all }
    line(Data(first))
    looked += 1
    while holdBrief && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(10)) }
    if Task.isCancelled {
      stoppedLooks += 1
      throw CancellationError()
    }
    if let briefFails {
      self.briefFails = nil
      throw AppError(briefFails)
    }
    for rest in printed.dropFirst() { line(Data(rest)) }
    return all
  }
  func store(_ folder: URL) -> Store {
    let store = Store.contract(
      storage: folder, runner: { try await self.run($0) },
      streamer: { try await self.stream($0, $1, $2) },
      liner: { try await self.lines($0, $1) }, disk: { Fixture.disk }, atRest: { false })
    store.report = Fixture.report
    return store
  }
}

extension NativeContracts {
  /// Waits until `done`, at most five seconds; past that the contract fails, naming the wait.
  @MainActor static func until(
    file: StaticString = #fileID, line: UInt = #line, _ done: () -> Bool
  ) async throws {
    for _ in 0..<500 where !done() { try await Task.sleep(for: .milliseconds(10)) }
    guard done() else { throw AppError("Не дождались за 5 с: \(file):\(line)") }
  }
  /// A board that answered and has nothing in flight.
  @MainActor static func settled(
    _ board: Board, _ project: String = "harbor", file: StaticString = #fileID, line: UInt = #line
  ) async throws {
    try await until(file: file, line: line) {
      let desk = board.desks[project]
      return desk?.survey != nil && desk?.reading == false && board.running == nil
    }
  }
}
