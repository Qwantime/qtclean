import Combine
import SwiftUI

@MainActor
final class Store: ObservableObject {
  /// The inventory on screen. Assigning one starts anew: everything that was loaded,
  /// offered or permitted for the previous one goes.
  var report: Report? {
    get { inventory }
    set {
      inventory = newValue
      epoch += 1
      forgetGone()
      choiceCache.removeAll()
      for task in computingOffers.values { task.cancel() }
      computingOffers = [:]
      offers = [:]
      tailFindings = [:]
      dockerPermits = [:]
      rootPreviews = [:]
      agentDraft = nil
      backupInventories = [:]
      backupErrors = [:]
      priorDates = [:]
      ownerOptions = [:]
      folders = [:]
      freshness.kin = []
    }
  }
  /// A quiet refresh of the same shape replaces only this: sizes, totals, order and the
  /// moment change, and what the owner chose and opened stays.
  @Published var inventory: Report? { didSet { index = InventoryIndex(inventory) } }
  /// Counts the inventories that started anew. What was loaded for one epoch holds until the
  /// next, across any number of quiet refreshes.
  private(set) var epoch = 0
  @Published var freshness = Freshness()
  /// Owner decisions the engine currently allows, keyed by path.
  @Published private(set) var ownerOptions: [String: OwnerOption] = [:]
  @Published private(set) var folders: [String: FolderListing] = [:]
  /// The check each listing was read after, and the newest read of each folder: only that one
  /// may write, so a slow earlier read never covers a later one.
  private var folderReads: [String: (scan: Double?, read: Int)] = [:]
  func savedScope() throws -> [String] {
    guard let scan = report?.scanId else { throw AppError("Сначала запустите проверку.") }
    return ["--report", folder.appendingPathComponent("last.json").path, "--scan", scan]
  }
  private func ownerPreview(_ paths: [String], unlock: Bool) async throws {
    guard !paths.isEmpty, report != nil else { return }
    let asked = epoch
    struct Row: Decodable {
      let path: String
      let token: String?
      let locked: Bool
      let reason: String?
      let cautions: [String]
    }
    var args = ["owner-preview"] + (try savedScope())
    for path in paths { args += ["--path", path] }
    if unlock { args.append("--unlock") }
    let rows = try JSONDecoder.wire.decode([Row].self, from: try await run(args))
    guard epoch == asked else { return }
    for row in rows {
      ownerOptions[row.path] = .init(
        token: row.token, locked: row.locked, reason: row.reason, cautions: row.cautions)
    }
  }
  /// One engine pass for every folder of a project that has no narrower cleanup rule.
  func loadOwnerOptions(_ items: [Finding]) async {
    let paths = items.filter(\.ownerDecides).compactMap(\.path).filter { ownerOptions[$0] == nil }
    do { try await ownerPreview(paths, unlock: false) } catch {
      if !Task.isCancelled {
        message = "Варианты для папок недоступны. " + error.localizedDescription
      }
    }
  }
  func loadFolder(_ path: String, reload: Bool = false) async throws -> FolderListing {
    if !reload, let known = folders[path] { return known }
    let asked = epoch
    let scan = report?.scannedAt
    let read = (folderReads[path]?.read ?? 0) + 1
    folderReads[path] = (folderReads[path]?.scan, read)
    let data = try await run(["contents"] + (try savedScope()) + ["--path", path])
    let listing = try JSONDecoder.wire.decode(FolderListing.self, from: data)
    guard epoch == asked, folderReads[path]?.read == read else { throw CancellationError() }
    folderReads[path] = (scan, read)
    folders[path] = listing
    // A deliberate unlock outlives a refresh of the list.
    for entry in listing.entries where ownerOptions[entry.path]?.token == nil {
      ownerOptions[entry.path] = entry.option
    }
    return listing
  }
  /// A folder's listing as of the latest check, quiet ones too. The disk changes under the
  /// agent and other programs, so a listing read before the check is read again.
  func loadCurrentFolder(_ path: String) async throws {
    if folders[path] != nil, folderReads[path]?.scan == report?.scannedAt { return }
    _ = try await loadFolder(path, reload: true)
  }
  func unlock(_ path: String) {
    operation("Снимаем замок") { try await self.ownerPreview([path], unlock: true) }
  }
  private(set) var index = InventoryIndex(nil)
  @Published private(set) var priorDates: [String: Assessment] = [:]
  func assessment(_ item: Finding) -> Assessment? { item.assessment ?? priorDates[item.id] }
  func loadDates() async {
    guard readsSavedReports, let report, !report.findings.contains(where: { $0.assessment != nil })
    else { return }
    let saved = folder.appendingPathComponent("last.json")
    guard FileManager.default.fileExists(atPath: saved.path) else { return }
    let asked = epoch
    do {
      let bytes = try await run(["dates", "--report", saved.path, "--scan", report.scanId])
      let dates = try JSONDecoder.wire.decode([String: Assessment].self, from: bytes)
      if epoch == asked { priorDates = dates }
    } catch {
      if !Task.isCancelled && epoch == asked {
        message = "Даты старого отчёта недоступны. Полная проверка обновит их."
      }
    }
  }
  /// The app folder: reports, notes, journals, the usage ledger and the archive settings.
  nonisolated static let home = FileManager.default
    .urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    .appendingPathComponent("QtClean", isDirectory: true)
  let terminals: ProjectTerminals
  private var terminalChanges: AnyCancellable?
  let notebook: ReviewNotebook
  private var reviewChanges: AnyCancellable?
  @Published private(set) var backupInventories: [String: BackupInventory] = [:]
  @Published private(set) var backupErrors: [String: String] = [:]
  private var loadingBackups: [String: Task<BackupInventory, Error>] = [:]
  @Published var notes: [String: String] = [:]
  @Published var history: [CleanupRecord] = []
  @Published var receipt: Outcome?
  private var choiceCache: [String: CacheListing] = [:]
  @Published var picks: [String: Pick] = [:] {
    // A changed inventory waits for the selection to go.
    didSet { if picks.isEmpty, freshness.held != nil { settle() } }
  }
  @Published var reviewing = false
  @Published var finished: Set<String> = []
  /// Bytes that left during this inventory. The sediment drops before the next check.
  @Published var freed: Int64 = 0
  @Published var progress: (done: Int, total: Int, name: String)?
  @Published var stopping = false
  @Published var suggestions: [String: Annotations.Note] = [:]
  @Published var historical: Set<String> = []
  @Published var proposals: Annotations?
  @Published var pendingCount = 0
  @Published var busy: String?
  @Published var message: String?
  @Published var issue: String?
  @Published var roots: [String]
  @Published var rules: String?
  @Published var days = 3
  @Published var quick = false
  /// The report refreshes itself every `refreshMinutes` while this is on.
  @Published var autoRefresh: Bool {
    didSet { preferences.set(autoRefresh, forKey: "autoRefresh") }
  }
  @Published var refreshMinutes: Int {
    didSet { preferences.set(refreshMinutes, forKey: "refreshMinutes") }
  }
  let soundings: Soundings
  let archive: Archive
  /// The owner's own large files and copies: a search apart from the inventory.
  let files: FileHunt
  private var fileChanges: AnyCancellable?
  /// The quick clean: the ordinary junk of the home folder by group, apart from the inventory.
  let sweep: Sweep
  private var sweepChanges: AnyCancellable?
  /// The board of each project: its survey, what the owner ticked and the plan on screen.
  let board: Board
  private var boardChanges: AnyCancellable?
  /// The model's quick look at each board, and the projects the owner settled.
  let glance: Glance
  let settled: Settled
  /// The records of projects QtArchitect writes.
  let records: Records
  private var judgeChanges: AnyCancellable?
  private var task: Task<Void, Never>?
  private var cancellable = false
  var canCancel: Bool { busy != nil && cancellable }
  var tailFindings: [String: (Finding, Project)] = [:]
  var executionReasons: [String: String] = [:]
  var computingOffers: [String: Task<ProjectOffer, Error>] = [:]
  @Published var offers: [String: ProjectOffer] = [:]
  @Published var rootPreviews: [String: RootPreview] = [:]
  @Published var agentDraft: AgentDraft?
  @Published var dockerPermits: [String: DockerPermit] = [:]
  let operatorReply: (String) async throws -> AgentReply
  let run: ([String]) async throws -> Data
  /// The app is in front and shows no sheet, so a quiet refresh may start.
  let atRest: @MainActor () -> Bool
  let folder: URL
  let preferences: UserDefaults
  private let readsSavedReports: Bool

  init(
    load: Bool = true, defaults: UserDefaults = .standard, storage: URL? = nil,
    terminalResources: TerminalResources? = .bundled,
    reviewer: @escaping ReviewNotebook.Reply = FindingAdvisor.ask,
    operatorReply: @escaping (String) async throws -> AgentReply = AgentOperator.reply,
    runner: @escaping ([String]) async throws -> Data = Engine.run,
    streamer: @escaping Engine.Stream = Engine.stream(_:input:line:),
    liner: Engine.Lines? = Engine.runLines(_:line:),
    world: SweepWorld = .live,
    disk: @escaping () -> DiskSpace? = DiskSpace.measure,
    atRest: @escaping @MainActor () -> Bool = {
      NSApp.isActive && !NSApp.windows.contains { $0.attachedSheet != nil }
    }
  ) {
    terminals = ProjectTerminals(resources: terminalResources)
    self.operatorReply = operatorReply
    run = runner
    self.atRest = atRest
    readsSavedReports = load
    preferences = defaults
    folder = storage ?? Self.home
    notebook = ReviewNotebook(folder: folder, load: load, reply: reviewer)
    soundings = Soundings(ledger: folder.appendingPathComponent("usage.jsonl"), disk: disk)
    archive = Archive(folder: folder, run: runner, stream: streamer)
    files = FileHunt(run: runner)
    sweep = Sweep(stream: streamer, world: world)
    board = Board(folder: folder, run: runner, stream: streamer, lines: liner)
    glance = Glance(board: board)
    settled = Settled(folder: folder, board: board)
    records = Records(folder: folder, run: runner, stream: streamer)
    autoRefresh = load ? defaults.object(forKey: "autoRefresh") as? Bool ?? true : true
    refreshMinutes = load ? max(1, defaults.object(forKey: "refreshMinutes") as? Int ?? 1) : 1
    roots = load ? defaults.stringArray(forKey: "roots") ?? [] : []
    rules = load ? defaults.string(forKey: "rules") : nil
    reviewChanges = notebook.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
    fileChanges = files.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
    sweepChanges = sweep.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
    boardChanges = board.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
    judgeChanges = glance.objectWillChange.merge(with: settled.objectWillChange)
      .merge(with: records.objectWillChange)
      .sink { [weak self] in self?.objectWillChange.send() }
    wireRecords()
    board.ran = { [weak self] in self?.recordPlan($0) }
    board.scope = { [weak self] in try? self?.scopeArgs($0) }
    terminalChanges = objectWillChange.debounce(for: .milliseconds(75), scheduler: RunLoop.main)
      .sink { [weak self] _ in
        guard let self else { return }
        self.terminals.syncOpen(store: self)
      }
    if load, let data = try? Data(contentsOf: folder.appendingPathComponent("last-cleanup.json")) {
      history = (try? JSONDecoder.wire.decode([CleanupRecord].self, from: data)) ?? []
    }
    if load, let data = try? Data(contentsOf: folder.appendingPathComponent("last-move.json")) {
      receipt = try? JSONDecoder.wire.decode(Outcome.self, from: data)
    }
    if load, let data = try? Data(contentsOf: folder.appendingPathComponent("last.json")),
      let last = try? Report.parse(data)
    {
      restore(last)
      loadNotes(for: last)
      checkInbox()
    }
  }

  private func restore(_ snapshot: Report) { report = snapshot }

  func inspectBackups(_ item: Finding, reload: Bool = false) async {
    guard item.hasBackupInventory, let path = item.path, report != nil,
      reload || backupInventories[item.id] == nil
    else { return }
    let asked = epoch
    let key = "\(asked)/" + item.id
    let work: Task<BackupInventory, Error>
    if let pending = loadingBackups[key] {
      work = pending
    } else {
      let runner = run
      work = Task {
        let bytes = try await runner(["inspect-backups", "--path", path])
        return try await Task.detached(priority: .utility) {
          try JSONDecoder.wire.decode(BackupInventory.self, from: bytes)
        }.value
      }
      loadingBackups[key] = work
    }
    backupErrors[item.id] = nil
    do {
      let contents = try await work.value
      loadingBackups[key] = nil
      guard epoch == asked else { return }
      backupInventories[item.id] = contents
    } catch {
      loadingBackups[key] = nil
      guard epoch == asked else { return }
      backupInventories[item.id] = nil
      backupErrors[item.id] = error.localizedDescription
    }
  }
  func setMark(_ mark: OwnerMark?, target: ReviewTarget) {
    guard busy == nil else { return }
    do {
      try notebook.mark(mark, for: target)
      if mark?.holds == true {
        picks = picks.filter { canSelect($0.value) }
      }
    } catch { issue = error.localizedDescription }
  }
  /// A part of a listed folder can be a finding of its own, linked to several projects.
  private func sharedByPath(_ pick: Pick) -> Bool {
    guard case .path(let path, _, _) = pick.source, let id = index.located[path] else {
      return false
    }
    return (index.owners[id]?.count ?? 0) > 1
  }
  func ownerAllows(_ pick: Pick) -> Bool {
    guard !finished.contains(pick.id), notebook.entries[pick.parentID]?.mark?.holds != true,
      notebook.entries[pick.id]?.mark?.holds != true,
      (index.owners[pick.parentID]?.count ?? 0) <= 1, !sharedByPath(pick)
    else { return false }
    guard let path = pick.filePath else { return true }
    for entry in notebook.entries.values where entry.mark?.holds == true {
      guard
        let folder = (index.items[entry.target.finding] ?? tailFindings[entry.target.finding]?.0)?
          .path
      else { continue }
      let held =
        entry.target.relative.map { (folder as NSString).appendingPathComponent($0) } ?? folder
      if path == held || path.hasPrefix(held + "/") || held.hasPrefix(path + "/") { return false }
    }
    return true
  }
  /// A project's leftovers without what already left during this inventory.
  func weight(_ project: Project) -> Int64 {
    guard !finished.isEmpty else { return index.weights[project.id, default: 0] }
    let ids = index.ids(in: project)
    let left = ids.filter { id in index.items[id].map { !hasLeft($0) } ?? false }
    return left.count == ids.count ? index.weights[project.id, default: 0] : index.weight(left)
  }
  /// A finding that is gone: removed itself, or lying at or under something removed.
  /// `finished` holds finding ids and, for the owner's and the agent's moves, raw paths.
  func hasLeft(_ item: Finding) -> Bool {
    if finished.contains(item.id) { return true }
    guard let path = item.path else { return false }
    return finished.contains { gone in
      guard let root = index.items[gone]?.path ?? (gone.hasPrefix("/") ? gone : nil) else {
        return false
      }
      return path == root || path.hasPrefix(root + "/")
    }
  }
  func canSelect(_ pick: Pick) -> Bool {
    guard ownerAllows(pick) else { return false }
    if case .project(let p, let token) = pick.source {
      return rootPreviews[p.id]?.token == token && !projectHasHold(p)
    }
    if pick.method == .docker { return validPermit(pick) != nil }
    return true
  }

  func operation(
    _ label: String, mayCancel: Bool = true, _ body: @escaping @MainActor () async throws -> Void
  ) {
    guard busy == nil else { return }
    busy = label
    issue = nil
    cancellable = mayCancel
    task = Task {
      defer {
        busy = nil
        task = nil
        cancellable = false
      }
      do { try await body() } catch { if !Task.isCancelled { issue = error.localizedDescription } }
    }
  }

  func cancel() { if canCancel { task?.cancel() } }
  func choices(for item: Finding, days: Int, eligibleOnly: Bool = false, reload: Bool = false)
    async throws
    -> CacheListing
  {
    guard let path = item.path, let kind = item.cleanup, report != nil else {
      throw AppError("Нет актуальной проверки")
    }
    let asked = epoch
    let quickList = eligibleOnly && kind == "dependency"
    let key = "\(item.id)/\(days)/\(quickList)"
    if !reload, let previous = choiceCache[key] { return previous }
    var args = ["choices", "--kind", kind, "--path", path, "--days", String(days)]
    if quickList { args.append("--eligible-only") }
    if kind == "cargo" || kind == "webpack" { args.append("--build-status") }
    let data = try await run(args)
    try Task.checkCancellation()
    let entries = try await Task.detached(priority: .utility) {
      try JSONDecoder.wire.decode([CacheChoice].self, from: data)
    }.value
    guard epoch == asked else { throw CancellationError() }
    let result = CacheListing(item: item, days: days, entries: entries)
    if choiceCache.count >= 48 { choiceCache.removeAll(keepingCapacity: true) }
    choiceCache[key] = result
    return result
  }
  func persist(_ data: Data, name: String) throws {
    try FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    let url = folder.appendingPathComponent(name)
    try data.write(to: url, options: .atomic)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
  }
}
