import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers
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
  private func savedScope() throws -> [String] {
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
      if !Task.isCancelled { message = "Варианты для папок недоступны. " + error.localizedDescription }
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
  private let preferences: UserDefaults
  private let readsSavedReports: Bool

  init(
    load: Bool = true, defaults: UserDefaults = .standard, storage: URL? = nil,
    terminalResources: TerminalResources? = .bundled,
    reviewer: @escaping ReviewNotebook.Reply = SolClient.ask,
    operatorReply: @escaping (String) async throws -> AgentReply = SolOperator.reply,
    runner: @escaping ([String]) async throws -> Data = Engine.run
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
    let ids = index.ids(in: project)
    return finished.isDisjoint(with: ids)
      ? index.weights[project.id, default: 0] : index.weight(ids.subtracting(finished))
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
  var selected: [Pick] {
    picks.values.sorted { $0.detail.localizedStandardCompare($1.detail) == .orderedAscending }
  }
  var selectedSize: String {
    let known = picks.values.compactMap(\.bytes)
    if known.isEmpty { return "размер не определён" }
    return Finding.format(known.reduce(0, +)) + (known.count < picks.count ? " +" : "")
  }
  var confirmationTitle: String {
    let methods = Set(picks.values.map(\.method))
    if methods == [.trash] { return "В Корзину" }
    if methods == [.docker] { return "Удалить из Docker" }
    if methods == [.git] {
      return picks.count == 1 ? "Удалить worktree" : "Удалить worktree (\(picks.count))"
    }
    return "Очистить выбранное"
  }
  var selectionEffects: String {
    let counts = Dictionary(grouping: picks.values, by: \.method).mapValues(\.count)
    if counts.count == 1 {
      if counts[.trash] != nil { return "Можно вернуть из Корзины" }
      if counts[.docker] != nil { return "Docker удалит выбранные объекты сразу" }
      return "Git сохранит ветку и её коммиты"
    }
    return [
      (Pick.Method.trash, "в Корзину"), (.docker, "удалить из Docker"),
      (.git, "удалить из Git worktree"),
    ]
    .compactMap { method, name in counts[method].map { "\($0) " + name } }.joined(separator: " · ")

  }
  func confirmSelection() {
    guard selected.allSatisfy(canSelect) else {
      issue =
        "Состояние выбора изменилось. Перепроверьте Docker с \(AgentClient.name) или исключите защищённый объект."
      return
    }
    runBatch(selected, assisted: false)
  }

  private func execute(_ item: Pick) async throws -> [Outcome.Transfer] {
    var scope: [String] = []
    if item.method != .docker, let p = projectFor(item), let scan = report?.scanId {
      let auth = [
        "report": folder.appendingPathComponent("last.json").path, "scan": scan, "project": p.id,
        "parent": item.parentID,
      ]
      scope = ["--scope", String(decoding: try JSONEncoder().encode(auth), as: UTF8.self)]
    }
    var args: [String]
    switch item.source {
    case .path(let path, let token, let unlock):
      args =
        ["recycle-path"] + (try savedScope()) + ["--path", path, "--confirm", token]
        + (unlock ? ["--unlock"] : [])
    case .project(let project, let token):
      args = ["recycle-project"] + (try scopeArgs(project)) + ["--confirm", token]
    case .duplicate(let root, let relative, let token):
      args = ["recycle-copy", "--path", root, "--item", relative, "--confirm", token] + scope
    case .file(let kind, let root, let days, let choice):
      args =
        [
          "recycle", "--kind", kind, "--path", root, "--days", String(days), "--item", choice.path,
          "--confirm", choice.token,
        ] + scope
    case .object(let ticket):
      let encoded = String(decoding: try JSONEncoder.wire.encode(ticket), as: UTF8.self)
      if item.method == .docker {
        guard let p = projectFor(item), let permit = validPermit(item) else {
          throw AppError("Перепроверьте объект Docker с \(AgentClient.name).")
        }
        let grant = String(decoding: try JSONEncoder.wire.encode(permit), as: UTF8.self)
        args =
          ["remove-project-docker"] + (try scopeArgs(p)) + ["--ticket", encoded, "--permit", grant]
      } else {
        args = ["remove-object", "--ticket", encoded] + scope
      }
      struct Removal: Decodable { let removed: Bool }
      let data = try await run(args)
      guard try JSONDecoder().decode(Removal.self, from: data).removed else {
        throw AppError("Ядро не подтвердило операцию.")
      }
      return []
    }
    let data = try await run(args)
    let outcome = try JSONDecoder.wire.decode(Outcome.self, from: data)
    guard outcome.moved.count == 1, outcome.moved[0].source == item.filePath else {
      throw AppError(outcome.stopped ?? "Объект остался на месте.")
    }
    return outcome.moved
  }
  func runBatch(_ batch: [Pick], assisted: Bool) {
    guard !batch.isEmpty, batch.allSatisfy(canSelect), busy == nil else { return }
    reviewing = false
    stopping = false
    message = nil
    operation(assisted ? "\(AgentClient.name) выполняет выбор" : "Очистка", mayCancel: false) {
      var transfers: [Outcome.Transfer] = []
      var records: [CleanupRecord] = []
      defer {
        self.progress = nil
        self.stopping = false
      }
      for start in stride(from: 0, to: batch.count, by: 16) {
        if self.stopping { break }
        let chunk = Array(batch.dropFirst(start).prefix(16))
        self.progress = (
          records.count, batch.count,
          assisted ? "\(AgentClient.name) сверяет подтверждённые операции" : chunk[0].name
        )
        let calls = assisted ? try await self.dispatchAgent(chunk, completed: records) : chunk
        for item in calls {
          if self.stopping { break }
          guard self.canSelect(item), self.picks[item.id]?.token == item.token else {
            throw AppError("Выбор или состояние объекта изменились. Перепроверьте операцию.")
          }
          self.progress = (records.count, batch.count, item.name)
          transfers += try await self.execute(item)
          // A permit covers one removal.
          self.dockerPermits[item.id] = nil
          self.picks.removeValue(forKey: item.id)
          self.finished.insert(item.id)
          records.append(
            .init(
              id: item.id, name: item.name, detail: item.detail, effect: item.effect,
              executor: assisted ? SolClient.model : nil))
          self.history = records
          try self.persist(try JSONEncoder.wire.encode(records), name: "last-cleanup.json")
          if !transfers.isEmpty {
            let receipt = Outcome(moved: transfers, stopped: nil)
            self.receipt = receipt
            try self.persist(try JSONEncoder.wire.encode(receipt), name: "last-move.json")
          }
          self.message = "Обработано \(records.count) из \(batch.count)."
        }
      }
      if self.stopping || records.count < batch.count {
        self.message =
          "Выполнено \(records.count) из \(batch.count). Остальные объекты остались в выборе."
      } else {
        // A full inventory takes most of a minute. Finished rows are already hidden, so the
        // owner can go on and refresh when the totals matter.
        self.message =
          "Убрано: \(records.count). Размеры родительских папок обновит следующая проверка."
      }
    }
  }
  /// The agent moved an object through the engine after the owner's approval.
  func recordAgentMove(_ move: Outcome.Transfer) {
    finished.insert(move.source)
    picks.removeValue(forKey: move.source)
    // The lists show findings by id. A finding at the moved path or inside it left with it.
    for item in report?.findings ?? [] {
      guard let path = item.path, path == move.source || path.hasPrefix(move.source + "/") else {
        continue
      }
      finished.insert(item.id)
      picks.removeValue(forKey: item.id)
    }
    history.append(
      .init(
        id: move.source, name: (move.source as NSString).lastPathComponent,
        detail: (move.source as NSString).abbreviatingWithTildeInPath, effect: "В Корзину",
        executor: AgentClient.model))
    let moved = (receipt?.moved ?? []) + [move]
    receipt = Outcome(moved: moved, stopped: nil)
    try? persist(try JSONEncoder.wire.encode(history), name: "last-cleanup.json")
    try? persist(try JSONEncoder.wire.encode(receipt), name: "last-move.json")
  }
  func scope() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.allowsMultipleSelection = true
    panel.prompt = "Выбрать"
    if panel.runModal() == .OK {
      roots = panel.urls.map(\.path)
      preferences.set(roots, forKey: "roots")
    }
  }
  func defaultScope() {
    roots = []
    preferences.removeObject(forKey: "roots")
  }
  func catalog() {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.json]
    if panel.runModal() == .OK {
      rules = panel.url?.path
      preferences.set(rules, forKey: "rules")
    }
  }
  func defaultCatalog() {
    rules = nil
    preferences.removeObject(forKey: "rules")
  }

  func exportBrief(includeBranches: Bool) {
    guard let report else { return }
    let panel = NSSavePanel()
    panel.allowedContentTypes = [.json]
    panel.nameFieldStringValue = "qtclean-review.json"
    guard panel.runModal() == .OK, let url = panel.url else { return }
    do {
      try JSONEncoder.wire.encode(AgentBrief(report, includeBranches: includeBranches)).write(
        to: url, options: .atomic)
    } catch { issue = error.localizedDescription }
  }
  func importNotes() {
    guard let report else { return }
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.json]
    guard panel.runModal() == .OK, let url = panel.url else { return }
    do {
      let handle = try FileHandle(forReadingFrom: url)
      defer { try? handle.close() }
      let data = try handle.read(upToCount: 1024 * 1024 + 1) ?? Data()
      let parsed = try Annotations.validate(data, for: report)
      proposals = parsed
    } catch { issue = error.localizedDescription }
  }
  private var notesURL: URL { folder.appendingPathComponent("notes.json") }
  private func loadNotes(for report: Report) {
    notes = [:]
    historical = []
    suggestions = [:]
    guard let data = try? Data(contentsOf: notesURL),
      let saved = try? JSONDecoder.wire.decode(Annotations.self, from: data)
    else { return }
    if saved.scanId == report.scanId, let current = try? Annotations.validate(data, for: report) {
      setNotes(current)
      return
    }
    for n in saved.notes where index.items[n.id] != nil {
      notes[n.id] = n.text
      historical.insert(n.id)
    }
  }
  private func incoming() -> [Annotations.Note] {
    guard let report else { return [] }
    let url = folder.appendingPathComponent("Proposals")
    let files =
      (try? FileManager.default.contentsOfDirectory(
        at: url, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
    let sorted = files.sorted { a, b in
      let key = Set([URLResourceKey.contentModificationDateKey])
      return ((try? a.resourceValues(forKeys: key).contentModificationDate) ?? .distantPast)
        < ((try? b.resourceValues(forKeys: key).contentModificationDate) ?? .distantPast)
    }
    var merged: [String: Annotations.Note] = [:]
    for file in sorted where file.pathExtension == "json" {
      if let data = try? Data(contentsOf: file),
        let result = try? Annotations.validate(data, for: report)
      {
        for n in result.notes { merged[n.id] = n }
      }
    }
    return merged.values.filter { n in
      guard let saved = suggestions[n.id] else { return true }
      return saved.text != n.text || n.projectId != saved.projectId
        || n.sessionId != saved.sessionId
    }.sorted { $0.id < $1.id }
  }
  func checkInbox() { pendingCount = incoming().count }
  func staged() {
    guard let report else { return }
    let list = incoming()
    pendingCount = list.count
    if list.isEmpty {
      message = "Для этой проверки пока нет новых предложений MCP."
    } else {
      proposals = Annotations(schema: 1, scanId: report.scanId, notes: list)
    }
  }
  func accept(_ value: Annotations) {
    guard value.scanId == report?.scanId else { return }
    do {
      if let before = try? Data(contentsOf: notesURL),
        let old = try? JSONDecoder.wire.decode(Annotations.self, from: before),
        old.scanId != value.scanId,
        old.scanId.count == 64 && old.scanId.allSatisfy({ $0.isHexDigit })
      {
        try persist(before, name: "notes-" + old.scanId + ".json")
      }
      var merged = suggestions
      for n in value.notes { merged[n.id] = n }
      let result = Annotations(schema: 1, scanId: value.scanId, notes: Array(merged.values))
      try persist(try JSONEncoder.wire.encode(result), name: "notes.json")
      setNotes(result)
      checkInbox()
      proposals = nil
      message = "Принято пометок · \(value.notes.count)"
    } catch { issue = error.localizedDescription }
  }
  func copyMCP(paths: Bool) {
    guard let url = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else { return }
    let config: [String: Any] = [
      "mcpServers": [
        "qtclean": ["command": url.path, "args": paths ? ["mcp", "--local-paths"] : ["mcp"]]
      ]
    ]
    if let data = try? JSONSerialization.data(
      withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    {
      NSPasteboard.general.clearContents()
      NSPasteboard.general.setString(String(decoding: data, as: UTF8.self), forType: .string)
      message = "Настройка MCP скопирована."
    }
  }
  private func setNotes(_ value: Annotations) {
    historical = []
    suggestions = Dictionary(uniqueKeysWithValues: value.notes.map { ($0.id, $0) })
    notes = suggestions.mapValues(\.text)
  }
  private func persist(_ data: Data, name: String) throws {
    try FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    let url = folder.appendingPathComponent(name)
    try data.write(to: url, options: .atomic)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
  }
}
