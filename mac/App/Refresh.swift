import SwiftUI
import WidgetKit

/// What the quiet refresh knows between its runs.
struct Freshness {
  /// A quiet check that runs now. Only the freshness chip shows it.
  var running: Task<Void, Never>?
  /// A newer inventory that waits: applying it would drop what the owner selected.
  var held: (data: Data, report: Report, moves: Int)?
  /// When the last check of any kind ended. The first one after launch is due at once.
  var checked = Date.distantPast
  /// A refresh asked for by an event, such as the end of a cleanup.
  var wanted: Date?
  /// Why the last quiet check brought nothing.
  var failure: String?
  /// Objects that left through the app. A check that ran across a move is out of date.
  var moves = 0
  /// Earlier scans of the same shape in this session. Notes made for them still fit.
  var kin: Set<String> = []
}

/// The full check the owner asks for and the quiet one that keeps the report fresh.
extension Store {
  func scan() {
    message = nil
    operation("Идёт проверка") { try await self.refresh() }
  }
  /// The engine keeps sizes between checks in the app folder and measures again only what
  /// the volume's change journal names. `fresh` measures everything.
  private func checkArguments(fresh: Bool, quick: Bool) -> [String] {
    try? FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    var args = ["scan", "--memory", folder.path]
    if fresh { args.append("--fresh") }
    if quick { args.append("--quick") }
    for root in roots { args += ["--root", root] }
    if let rules { args += ["--rules", rules] }
    return args
  }
  /// The full check: everything is measured again and the owner starts from a clean report.
  func refresh() async throws {
    freshness.running?.cancel()
    let data = try await run(checkArguments(fresh: true, quick: quick))
    let updated = try Report.parse(data)
    try persist(data, name: "last.json")
    freshness.held = nil
    freshness.checked = Date()
    freshness.failure = nil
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

  /// A changed inventory waits for the selection: the chip offers to apply it.
  var holdsChanges: Bool { freshness.held != nil && !picks.isEmpty }
  /// Whether this scan is the one on screen or an earlier one of the same shape.
  func isCurrent(_ scan: String) -> Bool {
    scan == report?.scanId || freshness.kin.contains(scan)
  }

  /// The window calls this every second. A quiet check starts when its time has come and
  /// nothing stands in its way: the app is in front, nothing runs, no sheet is open and no
  /// agent waits for an answer.
  func refreshIfDue(_ now: Date = Date()) {
    settle()
    let timed =
      autoRefresh && now.timeIntervalSince(freshness.checked) >= Double(refreshMinutes) * 60
    let asked = freshness.wanted.map { now >= $0 } ?? false
    guard timed || asked, report != nil, busy == nil, terminals.asks.waiting.isEmpty, atRest()
    else { return }
    refreshQuietly()
  }
  /// Something left the disk: the sizes are checked again in a moment.
  func refreshSoon(after seconds: Double = 2) {
    freshness.wanted = Date().addingTimeInterval(seconds)
  }
  /// One quiet check at a time. It never takes the busy state: the page stays as it is.
  @discardableResult func refreshQuietly() -> Task<Void, Never> {
    if let running = freshness.running { return running }
    freshness.wanted = nil
    let scan = report?.scanId
    let moves = freshness.moves
    let args = checkArguments(fresh: false, quick: report?.quick == true)
    let task = Task {
      var fresh: (data: Data, report: Report)?
      var failure: String?
      do {
        let data = try await run(args)
        fresh = (data, try Report.parse(data))
      } catch { failure = error.localizedDescription }
      freshness.running = nil
      // A full check that replaced the report meanwhile is newer than this one.
      guard !Task.isCancelled, report?.scanId == scan else { return }
      freshness.checked = Date()
      freshness.failure = failure
      guard let fresh else { return }
      freshness.held = (fresh.data, fresh.report, moves)
      settle()
    }
    freshness.running = task
    return task
  }
  /// Applies the waiting inventory when that loses nothing, or when the owner said so.
  func settle(force: Bool = false) {
    guard let held = freshness.held, busy == nil, !reviewing, agentDraft == nil, proposals == nil,
      board.sheet == nil, board.running == nil
    else { return }
    let same = held.report.shape != nil && held.report.shape == report?.shape
    // A Docker permit names the scan it was given for and does not outlive it.
    let bound = picks.values.contains { $0.method == .docker }
    guard (same && !bound) || picks.isEmpty || force else { return }
    freshness.held = nil
    // What left during the check may still stand in its result: the next one is the truth.
    guard held.moves == freshness.moves else { return refreshSoon(after: 1) }
    let soft = same && !bound
    do {
      try persist(held.data, name: "last.json")
      let earlier = report?.scanId
      if soft {
        // Same shape: every token the app holds is still valid.
        inventory = held.report
        if let earlier { freshness.kin.insert(earlier) }
        rebindNotes()
      } else {
        report = held.report
        picks = [:]
        loadNotes(for: held.report)
      }
      // A row hidden after a move stays hidden only while the report still lists it. A part
      // of a listed folder stays hidden while the listing loaded before the move is kept, and
      // so does a part of a folder listing the app holds, such as a project's own folder.
      finished = finished.filter { gone in
        index.items[gone] != nil
          || folders.keys.contains { gone.hasPrefix($0 + "/") }
          || held.report.findings.contains { item in
            guard let path = item.path else { return false }
            return path == gone || path.hasPrefix(gone + "/")
              || (soft && gone.hasPrefix(path + "/"))
          }
      }
      freed = index.weight(finished.filter { index.items[$0] != nil })
      checkInbox()
      Task { await updateWidget() }
    } catch { freshness.failure = error.localizedDescription }
  }
}
