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
      backupInventories = [:]
      backupErrors = [:]
    }
  }
  private(set) var index = InventoryIndex(nil)
  let notebook: ReviewNotebook
  private var reviewChanges: AnyCancellable?
  @Published private(set) var backupInventories: [String: BackupInventory] = [:]
  @Published private(set) var backupErrors: [String: String] = [:]
  private var loadingBackups: Set<String> = []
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
  private let run: ([String]) async throws -> Data
  private let folder: URL
  private let preferences: UserDefaults

  init(
    load: Bool = true, defaults: UserDefaults = .standard, storage: URL? = nil,
    reviewer: @escaping ReviewNotebook.Reply = SolClient.ask,
    runner: @escaping ([String]) async throws -> Data = Engine.run
  ) {
    run = runner
    preferences = defaults
    folder =
      storage
      ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("QtClean", isDirectory: true)
    notebook = ReviewNotebook(folder: folder, load: load, reply: reviewer)
    roots = load ? defaults.stringArray(forKey: "roots") ?? [] : []
    rules = load ? defaults.string(forKey: "rules") : nil
    reviewChanges = notebook.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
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
    guard loadingBackups.insert(key).inserted else { return }
    defer { loadingBackups.remove(key) }
    backupErrors[item.id] = nil
    do {
      let bytes = try await run(["inspect-backups", "--path", path])
      let contents = try await Task.detached(priority: .utility) {
        try JSONDecoder.wire.decode(BackupInventory.self, from: bytes)
      }.value
      guard report?.scanId == scan else { return }
      backupInventories[item.id] = contents
    } catch {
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
        picks = picks.filter {
          $0.key != target.key && (target.relative != nil || $0.value.parentID != target.finding)
        }
      }
    } catch { issue = error.localizedDescription }
  }
  func canSelect(_ pick: Pick) -> Bool {
    !finished.contains(pick.id) && notebook.entries[pick.parentID]?.mark?.holds != true
      && notebook.entries[pick.id]?.mark?.holds != true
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

  func choices(for item: Finding, days: Int, eligibleOnly: Bool = false) async throws
    -> CacheListing
  {
    guard let path = item.path, let kind = item.cleanup, let scan = report?.scanId else {
      throw AppError("Нет актуальной проверки")
    }
    let quickList = eligibleOnly && kind == "dependency"
    let key = "\(item.id)/\(days)/\(quickList)"
    if let previous = choiceCache[key] { return previous }
    var args = ["choices", "--kind", kind, "--path", path, "--days", String(days)]
    if quickList { args.append("--eligible-only") }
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
    var updated = picks
    for pick in available {
      if remove { updated.removeValue(forKey: pick.id) } else { updated[pick.id] = pick }
    }
    picks = updated
  }
  func toggle(_ pick: Pick) {
    guard busy == nil, canSelect(pick) else { return }
    if picks.removeValue(forKey: pick.id) == nil { picks[pick.id] = pick }
  }
  var selected: [Pick] {
    picks.values.sorted { $0.detail.localizedStandardCompare($1.detail) == .orderedAscending }
  }
  var selectedSize: String {
    let known = picks.values.compactMap(\.bytes)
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
    let batch = selected
    guard !batch.isEmpty, batch.allSatisfy(canSelect), busy == nil else { return }
    reviewing = false
    stopping = false
    message = nil
    operation("Очистка", mayCancel: false) {
      var transfers: [Outcome.Transfer] = []
      var completed = 0
      var records: [CleanupRecord] = []
      defer {
        self.progress = nil
        self.stopping = false
      }
      for item in batch {
        if self.stopping { break }
        self.progress = (completed, batch.count, item.name)
        switch item.source {
        case .duplicate(let root, let relative, let token):
          let data = try await self.run([
            "recycle-copy", "--path", root, "--item", relative, "--confirm", token,
          ])
          let outcome = try JSONDecoder.wire.decode(Outcome.self, from: data)
          let expected = URL(fileURLWithPath: root).appendingPathComponent(relative).path
          guard outcome.moved.count == 1, outcome.moved[0].source == expected else {
            throw AppError(outcome.stopped ?? "Копия осталась на месте.")
          }
          transfers += outcome.moved
        case .file(let kind, let root, let days, let choice):
          let data = try await self.run([
            "recycle", "--kind", kind, "--path", root, "--days", String(days), "--item",
            choice.path, "--confirm", choice.token,
          ])
          let outcome = try JSONDecoder.wire.decode(Outcome.self, from: data)
          guard outcome.moved.count == 1, outcome.moved[0].source == choice.path else {
            throw AppError(outcome.stopped ?? "Объект остался на месте.")
          }
          transfers += outcome.moved
        case .object(let ticket):
          let encoded = String(decoding: try JSONEncoder.wire.encode(ticket), as: UTF8.self)
          _ = try await self.run(["remove-object", "--ticket", encoded])
        }
        self.picks.removeValue(forKey: item.id)
        self.finished.insert(item.id)
        completed += 1
        records.append(
          CleanupRecord(id: item.id, name: item.name, detail: item.detail, effect: item.effect))
        self.history = records
        try self.persist(try JSONEncoder.wire.encode(records), name: "last-cleanup.json")
        self.progress = (completed, batch.count, item.name)
        self.message = "Обработано \(completed) из \(batch.count)."
        if !transfers.isEmpty {
          let receipt = Outcome(moved: transfers, stopped: nil)
          self.receipt = receipt
          try self.persist(try JSONEncoder.wire.encode(receipt), name: "last-move.json")
        }
      }
      if self.stopping {
        self.message =
          "Остановлено после \(completed) из \(batch.count). Остальные объекты остались в выборе."
      } else {
        self.progress = (completed, batch.count, "Обновляем находки")
        try await self.refresh()
      }
    }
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
