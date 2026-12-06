import Combine
import SwiftUI
import WidgetKit

@MainActor
final class Store: ObservableObject {
  @Published var report: Report? {
    didSet {
      index = InventoryIndex(report)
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
    }
  }
  /// Owner decisions the engine currently allows, keyed by path.
  @Published private(set) var ownerOptions: [String: OwnerOption] = [:]
  @Published private(set) var folders: [String: FolderListing] = [:]
  func savedScope() throws -> [String] {
    guard let scan = report?.scanId else { throw AppError("Сначала запустите проверку.") }
    return ["--report", folder.appendingPathComponent("last.json").path, "--scan", scan]
  }
  private func ownerPreview(_ paths: [String], unlock: Bool) async throws {
    guard !paths.isEmpty, let scan = report?.scanId else { return }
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
    guard report?.scanId == scan else { return }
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
    guard let scan = report?.scanId else { throw AppError("Сначала запустите проверку.") }
    let data = try await run(["contents"] + (try savedScope()) + ["--path", path])
    let listing = try JSONDecoder.wire.decode(FolderListing.self, from: data)
    guard report?.scanId == scan else { throw CancellationError() }
    folders[path] = listing
    // A deliberate unlock outlives a refresh of the list.
    for entry in listing.entries where ownerOptions[entry.path]?.token == nil {
      ownerOptions[entry.path] = entry.option
    }
    return listing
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
    do {
      let bytes = try await run(["dates", "--report", saved.path, "--scan", report.scanId])
      let dates = try JSONDecoder.wire.decode([String: Assessment].self, from: bytes)
      if self.report?.scanId == report.scanId { priorDates = dates }
    } catch {
      if !Task.isCancelled && self.report?.scanId == report.scanId {
        message = "Даты старого отчёта недоступны. Полная проверка обновит их."
      }
    }
  }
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
  @Published var picks: [String: Pick] = [:]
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
  let folder: URL
  let preferences: UserDefaults
  private let readsSavedReports: Bool

  init(
    load: Bool = true, defaults: UserDefaults = .standard, storage: URL? = nil,
    terminalResources: TerminalResources? = .bundled,
    reviewer: @escaping ReviewNotebook.Reply = SolClient.ask,
    operatorReply: @escaping (String) async throws -> AgentReply = SolOperator.reply,
    runner: @escaping ([String]) async throws -> Data = Engine.run,
    disk: @escaping () -> DiskSpace? = DiskSpace.measure
  ) {
    terminals = ProjectTerminals(resources: terminalResources)
    self.operatorReply = operatorReply
    run = runner
    readsSavedReports = load
    preferences = defaults
    folder =
      storage
      ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("QtClean", isDirectory: true)
    notebook = ReviewNotebook(folder: folder, load: load, reply: reviewer)
    soundings = Soundings(ledger: folder.appendingPathComponent("usage.jsonl"), disk: disk)
    autoRefresh = load ? defaults.object(forKey: "autoRefresh") as? Bool ?? true : true
    refreshMinutes = load ? max(1, defaults.object(forKey: "refreshMinutes") as? Int ?? 1) : 1
    roots = load ? defaults.stringArray(forKey: "roots") ?? [] : []
    rules = load ? defaults.string(forKey: "rules") : nil
    reviewChanges = notebook.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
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
    guard item.hasBackupInventory, let path = item.path, let scan = report?.scanId,
      reload || backupInventories[item.id] == nil
    else { return }
    let key = scan + "/" + item.id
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
      guard report?.scanId == scan else { return }
      backupInventories[item.id] = contents
    } catch {
      loadingBackups[key] = nil
      guard report?.scanId == scan else { return }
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
  func ownerAllows(_ pick: Pick) -> Bool {
    guard !finished.contains(pick.id), notebook.entries[pick.parentID]?.mark?.holds != true,
      notebook.entries[pick.id]?.mark?.holds != true, (index.owners[pick.parentID]?.count ?? 0) <= 1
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
  func scan() {
    message = nil
    operation("Идёт проверка") { try await self.refresh() }
  }

  func refresh() async throws {
    var args = ["scan"]
    if quick { args.append("--quick") }
    for root in roots { args += ["--root", root] }
    if let rules { args += ["--rules", rules] }
    let data = try await self.run(args)
    let updated = try Report.parse(data)
    try persist(data, name: "last.json")
    report = updated
    finished = []
    freed = 0
    picks = [:]
    loadNotes(for: updated)
    checkInbox()
    await updateWidget()
  }
  func updateWidget() async {
    guard let summary = report?.summary else { return }
    do {
      if ScanSummary.isConfigured {
        try await Task.detached(priority: .utility) { try summary.save() }.value
      }
      WidgetCenter.shared.reloadTimelines(ofKind: "QtCleanSummary")
    } catch { issue = "Отчёт готов. Общие настройки виджета недоступны." }
  }

  func choices(for item: Finding, days: Int, eligibleOnly: Bool = false, reload: Bool = false)
    async throws
    -> CacheListing
  {
    guard let path = item.path, let kind = item.cleanup, let scan = report?.scanId else {
      throw AppError("Нет актуальной проверки")
    }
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
    guard report?.scanId == scan else { throw CancellationError() }
    let result = CacheListing(item: item, days: days, entries: entries)
    if choiceCache.count >= 48 { choiceCache.removeAll(keepingCapacity: true) }
    choiceCache[key] = result
    return result
  }
  func toggleAll(_ visible: [Pick]) {
    guard busy == nil else { return }
    let available = visible.filter(canSelect)
    let remove = available.allSatisfy { picks[$0.id] != nil }
    if remove {
      for pick in available { picks.removeValue(forKey: pick.id) }
    } else {
      addPicks(available)
    }
  }
  func toggle(_ pick: Pick) {
    guard busy == nil else { return }
    if picks.removeValue(forKey: pick.id) != nil { return }
    guard canSelect(pick) else { return }
    addPicks([pick])
  }
  func persist(_ data: Data, name: String) throws {
    try FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    let url = folder.appendingPathComponent(name)
    try data.write(to: url, options: .atomic)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
  }
}
