import AppKit
import SwiftUI

extension NativeContracts {
  /// The report keeps itself fresh without taking the page from the owner. A scan of the
  /// same shape keeps the selection and its token. A changed one waits for the selection.
  @MainActor static func testQuietRefresh(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    func report(_ scan: String, shape: String, without gone: Set<String> = [], grown: Int64 = 0)
      -> Report
    {
      var next = Fixture.report
      next = Report(
        schema: 1, revision: next.revision, scanId: scan, scannedAt: Fixture.now,
        findings: next.findings.filter { !gone.contains($0.id) }.map { item in
          guard item.id == "pnpm", grown > 0 else { return item }
          return Finding(
            id: item.id, rule: item.rule, title: item.title, group: item.group,
            verdict: item.verdict, path: item.path, bytes: (item.bytes ?? 0) + grown,
            partial: false, evidence: item.evidence, cleanup: item.cleanup)
        }, warnings: [], projects: next.projects, shape: shape,
        volume: DiskSpace(free: 7, total: 100))
      return next
    }
    func onDisk() throws -> String {
      try Report.parse(Data(contentsOf: temp.appendingPathComponent("last.json"))).scanId
    }
    let engine = Fixture.Engine()
    var scans: [[String]] = []
    var previews = 0
    var next = report("scan-b", shape: "one", grown: 1_000_000_000)
    var front = true
    // The first scan lasts long enough for its tick to be rendered.
    var pace = 700
    let store = Store.contract(
      storage: temp, terminalResources: nil,
      runner: { args in
        if args.first == "scan" {
          scans.append(args)
          try await Task.sleep(for: .milliseconds(pace))
          return try JSONEncoder.wire.encode(next)
        }
        if args.first == "owner-preview" { previews += 1 }
        return try engine.run(args)
      }, disk: { nil }, atRest: { front })

    // A report saved by an older version has neither field. The engine's volume stands in
    // when the system gives no reading of its own.
    let old = try Report.parse(JSONEncoder.wire.encode(Fixture.report))
    let first = report("scan-a", shape: "one")
    let read = try Report.parse(JSONEncoder.wire.encode(first))
    precondition(old.shape == nil && old.volume == nil && read.shape == "one")
    try store.persist(JSONEncoder.wire.encode(first), name: "last.json")
    store.report = first
    precondition(store.depths.disk == DiskSpace(free: 7, total: 100), "Нет запасного объёма диска")

    let cache = Fixture.findings.first { $0.id == "pnpm" }!
    guard let pick = await store.cachePick(cache) else { throw AppError("Нет выбора для проверки") }
    store.toggle(pick)
    let epoch = store.epoch
    let asked = previews
    let found = store.depths.found

    // Two triggers at once run one scan, and the page never turns busy.
    let one = store.refreshQuietly()
    let two = store.refreshQuietly()
    precondition(store.busy == nil && store.freshness.running != nil)
    try await render(
      TopBar(store: store, crumbs: ["Обзор"]).nightWater(), to: folder.appendingPathComponent(
        "chip-quiet.png"), appearance: .darkAqua, size: NSSize(width: 560, height: 44))
    await one.value
    await two.value
    pace = 40
    guard scans.count == 1, let args = scans.first, args.contains("--memory"),
      args.contains(temp.path), !args.contains("--fresh"), store.busy == nil
    else { throw AppError("Тихая проверка запущена не так: \(scans)") }
    // Same shape: sizes and the scan id are new, the pick, its token and what was loaded stay.
    guard store.report?.scanId == "scan-b", try onDisk() == "scan-b", store.epoch == epoch,
      store.picks[pick.id]?.token == pick.token, store.canSelect(pick), previews == asked,
      store.ownerOptions[cache.path!]?.token == pick.token,
      store.depths.found == found + 1_000_000_000, store.isCurrent("scan-a"),
      store.freshness.running == nil
    else { throw AppError("Мягкое обновление потеряло выбор или не обновило размеры") }

    // A different shape with a pick is held: the report on screen and on disk stay as they are.
    store.finished = ["uv", "go"]
    next = report("scan-c", shape: "two", without: ["uv"])
    await store.refreshQuietly().value
    guard store.report?.scanId == "scan-b", try onDisk() == "scan-b", store.holdsChanges,
      store.picks[pick.id] != nil, scans.count == 2
    else { throw AppError("Изменённый отчёт применён поверх выбора") }
    try await render(
      TopBar(store: store, crumbs: ["Обзор"]).nightWater(), to: folder.appendingPathComponent(
        "chip-held.png"), appearance: .darkAqua, size: NSSize(width: 560, height: 44))
    try await render(
      Inventory(store: store), to: folder.appendingPathComponent("home-held-changes.png"),
      appearance: .darkAqua, size: NSSize(width: 1160, height: 740))
    // It is applied by itself once the selection is empty. A row hidden after a move drops
    // out of the hidden set when the new report no longer has it.
    store.toggle(pick)
    guard store.report?.scanId == "scan-c", try onDisk() == "scan-c", !store.holdsChanges,
      store.epoch == epoch + 1, store.ownerOptions.isEmpty, store.finished == ["go"],
      store.index.items["uv"] == nil
    else { throw AppError("Отложенный отчёт не применён после снятия выбора") }

    // The owner may apply a held report at once: the selection goes with the old report.
    guard let again = await store.cachePick(cache) else {
      throw AppError("Нет выбора после обновления")
    }
    store.toggle(again)
    next = report("scan-d", shape: "three", without: ["uv", "go"])
    await store.refreshQuietly().value
    precondition(store.holdsChanges && store.report?.scanId == "scan-c")
    store.settle(force: true)
    precondition(store.report?.scanId == "scan-d" && store.picks.isEmpty && !store.holdsChanges)

    // The timer: only with the app in front, nothing running and no request waiting.
    let before = scans.count
    store.freshness.checked = .distantPast
    front = false
    store.refreshIfDue()
    precondition(store.freshness.running == nil, "Проверка началась в фоне")
    front = true
    store.busy = "Очистка"
    store.refreshIfDue()
    precondition(store.freshness.running == nil, "Проверка началась во время операции")
    store.busy = nil
    store.autoRefresh = false
    store.refreshIfDue()
    precondition(store.freshness.running == nil, "Проверка началась при выключенном обновлении")
    // The end of a cleanup asks for a refresh whatever the timer says.
    store.refreshSoon(after: 0)
    store.refreshIfDue()
    guard let asked = store.freshness.running else { throw AppError("Нет проверки после очистки") }
    await asked.value
    store.autoRefresh = true
    store.freshness.checked = .distantPast
    store.refreshIfDue()
    guard let timed = store.freshness.running else { throw AppError("Таймер не запустил проверку") }
    await timed.value
    precondition(scans.count == before + 2 && store.busy == nil)
    UserDefaults.standard.removeObject(forKey: "autoRefresh")

    // A cleanup asks for the refresh itself, and a check that ran across a move is dropped.
    guard let last = await store.cachePick(cache) else { throw AppError("Нет выбора для очистки") }
    next = report("scan-e", shape: "three", without: ["uv", "go"])
    let across = store.refreshQuietly()
    store.toggle(last)
    store.confirmSelection()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(10)) }
    await across.value
    store.refreshIfDue(Date().addingTimeInterval(-60))
    guard store.report?.scanId == "scan-d", store.freshness.wanted != nil,
      store.finished.contains(last.id), engine.moved.map(\.path) == [cache.path!]
    else { throw AppError("Проверка, начатая до переноса, применена после него") }

    // The button and ⌘R measure everything, with the busy state the owner knows.
    next = report("scan-f", shape: "four", without: ["uv", "go", "pnpm"])
    store.scan()
    precondition(store.busy == "Идёт проверка")
    while store.busy != nil { try await Task.sleep(for: .milliseconds(10)) }
    guard let full = scans.last, full.contains("--fresh"), full.contains("--memory"),
      store.report?.scanId == "scan-f", store.finished.isEmpty, store.freed == 0
    else { throw AppError(store.issue ?? "Полная проверка запущена не так") }
    print(
      "A quiet refresh ran one scan for two triggers and never set busy; the same shape kept a pick and its token; a changed shape waited for the selection."
    )
  }
}

extension Store {
  /// The selection a list row makes for a cache: the engine's token for the folder as it
  /// stands now.
  fileprivate func cachePick(_ item: Finding) async -> Pick? {
    await loadOwnerOptions([item])
    guard let path = item.path, let option = ownerOptions[path], !option.locked else { return nil }
    return Pick(parent: item, path: path, name: item.title, bytes: item.bytes, option: option)
  }
}
