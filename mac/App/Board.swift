import Foundation

/// The board of every project: its survey by groups, what the owner ticked and unfolded, and
/// the plan on screen. The engine decides what may go; this keeps what the owner pressed and
/// asks the engine, injected as for the archive. A survey holds until the inventory's shape
/// changes, a run ends or the owner reads it again; the owner's choice is carried over by row.
@MainActor
final class Board: ObservableObject {
  enum Preset: String, CaseIterable { case squeeze, code }
  /// A tick: nothing, a part, all of it, or taken by a ticked folder above.
  enum Tick: Equatable { case none, some, all, taken }
  /// The children of an unfolded folder row, and the chain of folders unfolded to reach them.
  struct Listing {
    var rows: [Survey.Row]
    var more: Survey.More?
    var chain: [String]
  }
  /// `history-restore` while it runs, then its answer or the engine's words.
  struct Restore {
    var step: VaultStep?
    var running = true
    var said: String?
    var failed = false
  }
  /// One project's board.
  struct Desk {
    var survey: Survey? {
      didSet {
        reindex()
        revision += 1
      }
    }
    /// Counts the surveys taken, so that what follows the survey can tell a new one.
    var revision = 0
    /// The inventory the survey was read for, and the scan of the read.
    var epoch = -1
    var scan: String?
    /// A read goes: the survey with the tails, the unfolded folders again.
    var reading = false
    var failure: String?
    var cut: Set<String> = []
    /// The locked rows the owner opened by a press on that very row.
    var unlock: Set<String> = []
    /// Each ticked or opened row as it was when the owner pressed, with its group: what a
    /// new survey is compared with, and what the deck counts when the board no longer shows it.
    var kept: [String: Survey.Row] = [:]
    var keptGroups: [String: String] = [:]
    /// Ticks the last reads took off because their rows changed or went.
    var dropped = 0
    /// The chip pressed last. It stays lit while all of its rows still go.
    var preset: Preset?
    var listings: [String: Listing] = [:] { didSet { reindex() } }
    /// The unfolded folders in the order they were read: parents before children.
    var order: [String] = [] { didSet { reindex() } }
    /// Every row the board knows, by id; the row above each; the group of each survey row.
    var known: [String: Survey.Row] = [:]
    var parents: [String: String] = [:]
    var groups: [String: String] = [:]
    /// Groups and folder rows unfolded on screen.
    var open: Set<String> = []
    var unfolding: Set<String> = []
    /// The engine's words under a row it would not unfold.
    var refusals: [String: String] = [:]
    var history: Restore?
    /// Counts the reads, so that only the newest may write.
    var pass = 0
    /// The engine's text of the survey for a model, printed after it by the same look, the
    /// revision of that survey, and the engine's call. Only a read the quick look wanted it
    /// from has one.
    var brief: (revision: Int, text: Task<Data, Error>, call: Task<Data, Error>)?
  }

  @Published private(set) var desks: [String: Desk] = [:]
  @Published var sheet: Sheet?
  /// The sheet that has appeared on screen: a sheet asked for and never shown is not left
  /// holding the board.
  var shown: UUID?
  /// The plan that runs now, sheet or no sheet.
  @Published var running: Run?
  /// Told of every run that ended: its receipt, or `nil` when the engine left none.
  var ran: ((TrimReceipt?) -> Void)?
  /// Told of the run as well, and of every survey a read takes: what settles a project.
  var ended: ((Run, TrimReceipt?) -> Void)?
  var surveyed: ((Project, Survey) -> Void)?
  /// Whether the quick look reads the engine's text of a project's survey: before a read, with
  /// no survey yet, whether it may; once the survey is there, whether it asks about this one.
  var wants: ((Project, Survey?) -> Bool)?
  /// Whether a question of the quick look waits for the engine's text of a project: a newer
  /// read does not stop that engine.
  var waits: ((String) -> Bool)?
  /// The scope of a project as the store has it now: every question takes the scan of the
  /// moment, never one a sheet was opened with.
  var scope: ((Project) -> [String]?)?
  let folder: URL
  let run: ([String]) async throws -> Data
  let stream: Engine.Stream
  let lines: Engine.Lines
  var work: Task<Data, Error>?
  /// The store's operation waiting for the run to end.
  var waiting: CheckedContinuation<Void, Never>?
  /// What waits for the run to end, such as the app's quitting.
  var ending: [() -> Void] = []
  /// How long a stopped engine may stay silent before the owner may end it outright.
  var grace: Duration = .seconds(20)
  /// Ends outright the engines asked to stop that did not end.
  var kill: () -> Void = Engine.killStopped
  /// Whether a row's path is a folder, asked of the disk once.
  private var folders: [String: Bool] = [:]

  /// Without `lines`, a command's lines come from `run` once it answered.
  init(
    folder: URL, run: @escaping ([String]) async throws -> Data, stream: @escaping Engine.Stream,
    lines: Engine.Lines? = nil
  ) {
    self.folder = folder
    self.run = run
    self.stream = stream
    self.lines =
      lines ?? { args, line in
        let all = try await run(args)
        for one in all.split(separator: 0x0A) { line(Data(one)) }
        return all
      }
  }
  var config: [String] { ["--config", folder.path] }

  func edit(_ project: String, _ change: (inout Desk) -> Void) {
    var desk = desks[project] ?? Desk()
    change(&desk)
    desks[project] = desk
  }

  /// The survey with the tails, once per project and inventory shape. A failed read is tried
  /// again when the board is opened again. Another shape starts the board anew, the owner's
  /// choice carried over.
  func open(_ project: Project, epoch: Int) {
    let desk = desks[project.id]
    if let desk, desk.epoch == epoch, desk.reading || desk.survey != nil { return }
    if desk?.epoch != epoch {
      edit(project.id) { desk in
        desk.epoch = epoch
        desk.survey = nil
        // The answer of a history brought back belongs to the earlier inventory.
        if desk.history?.running == false { desk.history = nil }
      }
    }
    read(project)
  }
  /// «Обновить разбор», the read after a run and before a plan asked anew: always a new read,
  /// and the answer of one that began earlier is discarded. The board stays as it is until
  /// the new survey answers.
  @discardableResult func refresh(_ project: Project) -> Task<Void, Never>? { read(project) }
  @discardableResult private func read(_ project: Project) -> Task<Void, Never>? {
    guard let scope = scope?(project) else { return nil }
    let id = project.id
    var pass = 0
    // The text an earlier look still works on is of no use, unless a question waits for it.
    if let earlier = desks[id]?.brief, waits?(id) != true { earlier.call.cancel() }
    edit(id) { desk in
      desk.pass += 1
      pass = desk.pass
      desk.reading = true
      desk.failure = nil
      desk.dropped = 0
      desk.refusals = [:]
      desk.brief = nil
    }
    let args = ["survey"] + scope + config
    let scan = scope.firstIndex(of: "--scan").map { scope[$0 + 1] }
    func write(_ change: (inout Desk) -> Void) {
      guard desks[id]?.pass == pass else { return }
      edit(id, change)
    }
    let both = wants?(project, nil) == true
    return Task {
      do {
        // The quick look will read the engine's text of this survey: one look gives both.
        if both {
          try await look(project, args, scan: scan, pass: pass)
        } else {
          let survey = try JSONDecoder.wire.decode(
            Survey.self, from: try await run(args + ["--tails"]))
          if desks[id]?.pass == pass { take(survey, of: project, scan: scan) }
        }
      } catch {
        write { desk in
          desk.reading = false
          desk.failure = error.localizedDescription
        }
        return
      }
      await relist(project, scope: scope, pass: pass)
      write { $0.reading = false }
    }
  }
  /// The survey of the newest read is the board's, and whoever settles projects is told.
  private func take(_ survey: Survey, of project: Project, scan: String?) {
    edit(project.id) { desk in
      desk.replace(with: survey)
      desk.scan = scan
    }
    surveyed?(project, survey)
  }
  /// `survey --both --tails`: the survey with the tails is the board's as soon as the engine
  /// prints it, and the text for a model it prints next is kept for the quick look, which may
  /// still have changed its mind: then the engine stops at once. When no survey comes, the
  /// engine's words are the read's failure.
  private func look(_ project: Project, _ args: [String], scan: String?, pass: Int) async throws {
    let id = project.id
    let (printed, feed) = AsyncStream.makeStream(of: Data.self)
    let lines = self.lines
    let call = Task {
      defer { feed.finish() }
      return try await lines(args + ["--both", "--tails"]) { feed.yield($0) }
    }
    var next = printed.makeAsyncIterator()
    guard let first = await next.next() else {
      _ = try await call.value
      throw AppError("Движок не прислал разбор.")
    }
    let survey: Survey
    do { survey = try JSONDecoder.wire.decode(Survey.self, from: first) } catch {
      call.cancel()
      throw error
    }
    // A read that began since writes the board, and this look's text is of no use; so is it
    // when the quick look no longer wants it: the engine stops at once.
    guard desks[id]?.pass == pass else {
      call.cancel()
      return
    }
    take(survey, of: project, scan: scan)
    guard wants?(project, survey) == true else {
      call.cancel()
      return
    }
    let told = Task { try Board.told(try await call.value) }
    edit(id) { desk in desk.brief = (desk.revision, told, call) }
  }
  /// The text for a model on the line after the survey's.
  private static func told(_ printed: Data) throws -> Data {
    struct Told: Decodable { let brief: String }
    let lines = printed.split(separator: 0x0A)
    guard lines.count > 1, let told = try? JSONDecoder.wire.decode(Told.self, from: lines[1])
    else { throw AppError("Движок не дал текст разбора для модели.") }
    return Data(told.brief.utf8)
  }
  /// The unfolded folders that are still there are read again, so that their children are
  /// what the disk holds now; a folder the engine no longer unfolds is folded with its ticks.
  private func relist(_ project: Project, scope: [String], pass: Int) async {
    let id = project.id
    for folder in desks[id]?.order ?? [] {
      guard let chain = desks[id]?.listings[folder]?.chain, desks[id]?.pass == pass else { return }
      let args = ["survey"] + scope + config + chain.flatMap { ["--inside", $0] }
      let found = try? JSONDecoder.wire.decode(Unfolded.self, from: try await run(args))
      guard desks[id]?.pass == pass else { return }
      edit(id) { desk in desk.relist(folder, found) }
    }
  }

  /// Unfolds a folder row, or folds it again. Its children are read once, with the chain of the
  /// folders above it; a refusal stays under the row in the engine's words.
  func unfold(_ row: String, in project: Project) async {
    guard let desk = desks[project.id], !desk.unfolding.contains(row),
      let scope = scope?(project)
    else { return }
    if desk.listings[row] != nil { return fold(row, in: project.id) }
    let chain = (desk.listing(holding: row)?.chain ?? []) + [row]
    edit(project.id) { desk in
      desk.unfolding.insert(row)
      desk.refusals[row] = nil
    }
    let args = ["survey"] + scope + config + chain.flatMap { ["--inside", $0] }
    // A survey read meanwhile makes this listing one of an earlier look.
    let pass = desk.pass
    func write(_ change: (inout Desk) -> Void) {
      guard desks[project.id]?.pass == pass else { return }
      edit(project.id, change)
    }
    do {
      let found = try JSONDecoder.wire.decode(Unfolded.self, from: try await run(args))
      write { desk in
        desk.listings[row] = Listing(rows: found.rows, more: found.more, chain: chain)
        desk.order.append(row)
        desk.open.insert(row)
      }
    } catch {
      write { $0.refusals[row] = error.localizedDescription }
    }
    write { _ = $0.unfolding.remove(row) }
  }
  /// Folds or unfolds a group, or a folder already read.
  func fold(_ id: String, in project: String) {
    edit(project) { desk in desk.open.formSymmetricDifference([id]) }
  }
  /// A row that can be unfolded: a folder of the project or outside it. Checkouts, Docker and
  /// the Git store are not folders of the board.
  func unfolds(_ row: Survey.Row, in desk: Desk, group: String) -> Bool {
    if desk.listings[row.id] != nil { return true }
    guard !["worktrees", "docker", "history"].contains(group), let path = row.path else {
      return false
    }
    if let known = folders[path] { return known }
    var directory: ObjCBool = false
    let found = FileManager.default.fileExists(atPath: path, isDirectory: &directory)
    folders[path] = found && directory.boolValue
    return found && directory.boolValue
  }
}

extension Survey.Presets {
  func ids(_ preset: Board.Preset) -> [String] { preset == .squeeze ? squeeze : code }
}
