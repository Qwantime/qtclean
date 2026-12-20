import AppKit
import SwiftUI

@main
enum NativeContracts {
  @MainActor
  static func main() async throws {
    _ = NSApplication.shared
    NSApp.setActivationPolicy(.prohibited)
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "agent" {
      let folder = URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent()
      try await testAgentAsks(shot: folder.appendingPathComponent("agent-waiting.png"))
      try await testApprovalRows(folder: folder)
      try await testRetireRequests(folder: folder)
      try await testUsageRecords(folder: folder)
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "gallery" {
      try await testGallery(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "files" {
      try await testFiles(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "archive" {
      try await testArchive(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "board" {
      try await testBoard(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "records" {
      try await testRecords(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "proposal" {
      try await testProposals(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "refresh" {
      try await testQuietRefresh(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "export" {
      try await testExport(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_ONLY"] == "sweep" {
      try await testSweep(
        folder: URL(fileURLWithPath: CommandLine.arguments[1]).deletingLastPathComponent())
      return
    }
    let store = Store.contract(
      runner: { args in
        if args.first == "owner-preview" {
          let rows = zip(args, args.dropFirst()).filter { $0.0 == "--path" }.map {
            ["path": $0.1, "token": "owner", "locked": false, "cautions": [String]()] as [String: Any]
          }
          return try JSONSerialization.data(withJSONObject: rows)
        }
        guard args.first == "choices" || args.first == "inspect-backups" else {
          throw AppError("Визуальная проверка допускает только чтение")
        }
        if CommandLine.arguments.count > 2 {
          let binary = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("target/release/qtclean")
          return try await Engine.run(args, using: binary)
        }
        return try JSONEncoder.wire.encode([
          CacheChoice(
            title: nil, reason: nil,
            path: "/Work/Projects/Studio/target/debug/incremental/studio-1/s-build", bytes: 2048,
            token: "preview")
        ])
      })
    let items = [
      Finding(
        id: "1", rule: "cargo-target", title: "Cargo · результаты сборки", group: .build,
        verdict: .review,
        path: "/Work/Projects/Studio/target", bytes: 12_683_409_920, partial: false,
        evidence: [
          "Каталог сборки Cargo.",
          "План включает старые сессии инкрементальной компиляции. Последняя сборка каждого модуля сохраняется.",
        ], cleanup: "cargo"),
      Finding(
        id: "2", rule: "docker-build", title: "Docker · сборочный кэш", group: .docker,
        verdict: .review,
        path: nil, bytes: 7_800_000_000, partial: false, evidence: ["Оценка BuildKit."],
        cleanup: nil),
      Finding(
        id: "3", rule: "pnpm-mac", title: "pnpm · хранилище пакетов", group: .packages,
        verdict: .rebuildable,
        path: "/Library/pnpm/store", bytes: 2_640_000_000, partial: false, evidence: [],
        cleanup: nil),
      Finding(
        id: "4", rule: "git-worktree", title: "Worktree · preview", group: .worktrees,
        verdict: .protected,
        path: "/Work/Trees/private-checkout", bytes: 964_000_000, partial: false,
        evidence: ["Ветка: private-branch", "В копии есть игнорируемые файлы."], cleanup: nil),
      Finding(
        id: "5", rule: "swift-build", title: "SwiftPM · результаты сборки", group: .build,
        verdict: .review,
        path: "/Work/Projects/Terminal/.build", bytes: 685_000_000, partial: false, evidence: [],
        cleanup: nil),
    ]
    let report = Report(
      schema: 1, revision: "fixture", scanId: "scan-1", scannedAt: 1_764_763_200, findings: items,
      warnings: [])
    let brief = try JSONEncoder.wire.encode(AgentBrief(report, includeBranches: false))
    let compact = String(decoding: brief, as: UTF8.self)
    precondition(!compact.contains("/Work") && !compact.contains("private-branch"))
    let notes = Annotations(
      schema: 1, scanId: report.scanId, notes: [.init(id: "4", text: "Сохранить рабочие файлы")])
    _ = try Annotations.validate(JSONEncoder.wire.encode(notes), for: report)
    for invalid in [
      Annotations(schema: 1, scanId: "old", notes: notes.notes),
      Annotations(schema: 1, scanId: report.scanId, notes: notes.notes + notes.notes),
    ] {
      let data = try JSONEncoder.wire.encode(invalid)
      precondition((try? Annotations.validate(data, for: report)) == nil)
    }
    let data = try JSONEncoder.wire.encode(report)
    let decoded = try Report.parse(data)
    precondition(decoded.summary == report.summary)
    if CommandLine.arguments.count > 2 {
      let local = try Report.parse(Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2])))
      if CommandLine.arguments.count > 3 {
        let notes = try Annotations.validate(
          Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[3])), for: local)
        print("Validated notes for this scan: \(notes.notes.count)")
      }
    }
    // The preferences daemon can keep an emptied domain as a file. One fixed name bounds that
    // to a single leftover instead of one per run.
    let suiteName = "dev.qtclean.contract"
    let suite = UserDefaults(suiteName: suiteName)!
    defer { suite.removePersistentDomain(forName: suiteName) }
    try report.summary.save(to: suite)
    precondition(ScanSummary.read(from: suite) == report.summary)
    var sample = report
    sample.projects = [
      Project(
        id: "studio", path: "/Work/Projects/Studio",
        links: [
          .init(findingId: "1", relation: "directory"), .init(findingId: "4", relation: "worktree"),
        ],
        sessions: [
          .init(
            id: "thread-01", cwd: "/Work/Projects/Studio", updatedAt: 1_764_763_200,
            archived: false, related: ["4"])
        ])
    ]
    store.report = sample
    let vm = Finding(
      id: "vm", rule: "docker-vm", title: "Docker", group: .docker, verdict: .protected,
      path: nil, bytes: 9_000_000_000, partial: false, evidence: [], cleanup: nil)
    let vmContext = ReviewContext(
      item: vm, file: nil, inventory: nil, error: nil, index: store.index, mark: nil)
    precondition(
      vmContext.linkedCount == 1 && vmContext.linkedResources.first?.rule == "docker-build"
        && vmContext.linkedResources.first?.bytes == 7_800_000_000)
    precondition(store.index.projects.count == 1 && store.index.owners["4"]?.count == 1)
    let choice = CacheChoice(
      title: nil, reason: nil, path: "/Work/Projects/Studio/target/debug/incremental/session",
      bytes: 2048, token: "fixture")
    let pick = Pick(items[0], entry: choice, days: 3)!
    precondition(store.picks.isEmpty)
    store.toggle(pick)
    precondition(store.picks.count == 1)
    store.reviewing = true
    store.reviewing = false
    store.toggle(pick)
    precondition(store.picks.isEmpty)
    let proposed = Annotations(
      schema: 1, scanId: sample.scanId,
      notes: [.init(id: "4", text: "Требует проверки", projectId: "studio", sessionId: "thread-01")]
    )
    _ = try Annotations.validate(JSONEncoder.wire.encode(proposed), for: sample)
    if CommandLine.arguments.count > 2 {
      let local = try Report.parse(Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2])))
      if local.projects?.isEmpty == false { store.report = local }
    }
    let target = URL(fileURLWithPath: CommandLine.arguments[1])
    if let project = store.index.projects.first, let first = store.index.ids(in: project).first {
      try await render(
        Inventory(store: store, destination: .project(project.id), finding: first), to: target,
        appearance: .aqua)
    }
    try await render(
      Inventory(store: store, destination: .docker),
      to: target.deletingLastPathComponent().appendingPathComponent("docker-dark.png"),
      appearance: .darkAqua)
    if let project = store.index.projects.first,
      let f = store.report?.findings.first(where: {
        store.index.ids(in: project).contains($0.id) && $0.group == .docker
      })
    {
      try await render(
        Inventory(store: store, destination: .project(project.id), finding: f.id),
        to: target.deletingLastPathComponent().appendingPathComponent("project-dark.png"),
        appearance: .darkAqua)
    }
    try await render(
      Inventory(store: store),
      to: target.deletingLastPathComponent().appendingPathComponent("compact.png"),
      appearance: .aqua, size: NSSize(width: 780, height: 520))
    try await testOperator(project: sample.projects![0], source: items[0])
    try await testQueue(items[0])
    try await testTwoPresses(report: sample, source: items[0])
    try await testOwnerFolder(
      shot: target.deletingLastPathComponent().appendingPathComponent("owner-folder.png"))
    try await testFindingReview(
      at: target.deletingLastPathComponent().appendingPathComponent("review-dark.png"))
    try await testGallery(folder: target.deletingLastPathComponent())
    try await testQuietRefresh(folder: target.deletingLastPathComponent())
    try await testArchive(folder: target.deletingLastPathComponent())
    try await testFiles(folder: target.deletingLastPathComponent())
    try await testSweep(folder: target.deletingLastPathComponent())
    try await testBoard(folder: target.deletingLastPathComponent())
    try await testProposals(folder: target.deletingLastPathComponent())
    try await testRecords(folder: target.deletingLastPathComponent())
    try await testExport(folder: target.deletingLastPathComponent())
    try testDialogJournals()
    try await testAgentAsks(
      shot: target.deletingLastPathComponent().appendingPathComponent("agent-waiting.png"))
    try await testApprovalRows(folder: target.deletingLastPathComponent())
    try await testRetireRequests(folder: target.deletingLastPathComponent())
    try await testUsageRecords(folder: target.deletingLastPathComponent())
    if let id = ProcessInfo.processInfo.environment["QTCLEAN_TEST_REVIEW_ID"],
      let f = store.index.items[id], let p = store.index.owners[id]?.first
    {
      await store.inspectBackups(f)
      _ = try await store.loadOffer(p)
      try await render(
        Inventory(store: store, destination: .project(p.id), tab: .links),
        to: target.deletingLastPathComponent().appendingPathComponent("project-links-local.png"),
        appearance: .darkAqua, size: NSSize(width: 1160, height: 720))
      try await render(
        Inventory(store: store, destination: .project(p.id), finding: id),
        to: target.deletingLastPathComponent().appendingPathComponent("review-local.png"),
        appearance: .darkAqua,
        size: NSSize(width: 1350, height: 780))
    }
    try await testProjectTerminalAndChoices(folder:target.deletingLastPathComponent(),
      live:ProcessInfo.processInfo.environment["QTCLEAN_TEST_LIVE_PROJECT"] == "1")
    print("Native contracts passed.")
  }
  @MainActor
  static func testQueue(_ source: Finding) async throws {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: temp) }
    var requests: [String] = []
    let store = Store(
      load: false, storage: temp,
      runner: { args in
        precondition(args.first == "recycle")
        let path = args[args.firstIndex(of: "--item")! + 1]
        requests.append(path)
        if requests.count == 2 { throw AppError("Файл изменился") }
        return try JSONEncoder.wire.encode(
          Outcome(moved: [.init(source: path, trash: nil)], stopped: nil))
      })
    store.confirmSelection()
    precondition(store.busy == nil && requests.isEmpty)
    for name in ["a", "b", "c"] {
      let entry = CacheChoice(
        title: nil, reason: nil, path: "/fixture/" + name, bytes: 25, token: name)
      store.toggle(Pick(source, entry: entry, days: 3)!)
    }
    precondition(!store.reviewing && store.confirmationTitle == "В Корзину")
    store.confirmSelection()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    precondition(
      requests == ["/fixture/a", "/fixture/b"] && store.history.count == 1 && store.picks.count == 2
        && store.issue != nil)
    let reloaded = Store(load: true, storage: temp)
    precondition(reloaded.history.first?.detail == "/fixture/a")
  }
  @MainActor
  static func button(_ id: String, in view: NSView) -> NSButton? {
    if let button = view as? NSButton, button.identifier?.rawValue == id { return button }
    for child in view.subviews { if let match = button(id, in: child) { return match } }
    return nil
  }

  @MainActor
  static func testTwoPresses(report: Report, source: Finding) async throws {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: temp) }
    let path = source.path! + "/debug/incremental/unit-1/old"
    let sample = CacheChoice(title: nil, reason: nil, path: path, bytes: 1024, token: "demo")
    var actions: [String] = []
    let store = Store(
      load: false, storage: temp,
      runner: { args in
        switch args.first {
        case "choices": return try JSONEncoder.wire.encode([sample])
        case "recycle":
          let which = args[args.firstIndex(of: "--item")! + 1]
          actions.append(which)
          return try JSONEncoder.wire.encode(
            Outcome(moved: [.init(source: which, trash: nil)], stopped: nil))
        case "scan": return try JSONEncoder.wire.encode(report)
        default: throw AppError("Неожиданное действие теста")
        }
      })
    store.report = report
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1120, height: 660), styleMask: [.borderless],
      backing: .buffered, defer: false)
    let host = NSHostingView(
      rootView: Inventory(
        store: store, destination: (report.projects?.first).map { .project($0.id) }, tab: .links))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    for _ in 0..<80 {
      if button("choose-proposal", in: host) != nil { break }
      try await Task.sleep(for: .milliseconds(20))
    }
    guard let choice = button("choose-proposal", in: host), choice.isEnabled else {
      throw AppError("В открытом проекте нет готового предложения")
    }
    choice.performClick(nil)
    try await Task.sleep(for: .milliseconds(40))
    guard store.picks.count == 1 && actions.isEmpty && !store.reviewing,
      let confirm = button("confirm-selection", in: host), confirm.isEnabled,
      confirm.title == "В Корзину"
    else { throw AppError("Второй клик недоступен") }
    confirm.performClick(nil)
    for _ in 0..<100 {
      if store.history.count == 1 && store.busy == nil { break }
      try await Task.sleep(for: .milliseconds(10))
    }
    precondition(actions == [path] && store.picks.isEmpty && store.history.count == 1)
    print("Two native control presses selected and confirmed one synthetic file.")
  }
  @MainActor
  static func render<V: View>(
    _ view: V, to target: URL, appearance: NSAppearance.Name,
    size: NSSize = NSSize(width: 1120, height: 655)
  ) async throws {
    let host = NSHostingView(
      rootView: view.environment(\.colorScheme, appearance == .darkAqua ? .dark : .light))
    let window = NSWindow(
      contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.appearance = NSAppearance(named: appearance)
    window.contentView = host
    window.orderBack(nil)
    try await Task.sleep(for: .milliseconds(450))
    host.layoutSubtreeIfNeeded()
    window.displayIfNeeded()
    guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else {
      throw AppError("Снимок недоступен")
    }
    host.cacheDisplay(in: host.bounds, to: rep)
    try rep.representation(using: .png, properties: [:])!.write(to: target)
    window.orderOut(nil)
  }
}
