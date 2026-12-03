import AppKit
import SwiftUI

@main
enum NativeContracts {
  @MainActor
  static func main() async throws {
    _ = NSApplication.shared
    NSApp.setActivationPolicy(.prohibited)
    let store = Store(load: false)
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
    let suiteName = "dev.qtclean.contract." + UUID().uuidString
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
    try render(Inventory(store: store), to: target, appearance: .aqua)
    try render(
      Inventory(store: store, destination: .docker),
      to: target.deletingLastPathComponent().appendingPathComponent("docker-dark.png"),
      appearance: .darkAqua)
    if let project = store.index.projects.first,
      let f = store.report?.findings.first(where: {
        store.index.ids(in: project).contains($0.id) && $0.group == .docker
      })
    {
      try render(
        Inventory(store: store, destination: .project(project.id), finding: f.id),
        to: target.deletingLastPathComponent().appendingPathComponent("project-dark.png"),
        appearance: .darkAqua)
    }
    try render(
      Inventory(store: store),
      to: target.deletingLastPathComponent().appendingPathComponent("compact.png"),
      appearance: .aqua, size: NSSize(width: 780, height: 520))
    try await testQueue(items[0])
    print("Native contracts passed.")
  }
  @MainActor
  static func testQueue(_ source: Finding) async throws {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: temp) }
    var requests: [String] = []
    let store = Store(load: false, storage: temp) { args in
      precondition(args.first == "recycle")
      let path = args[args.firstIndex(of: "--item")! + 1]
      requests.append(path)
      if requests.count == 2 { throw AppError("Файл изменился") }
      return try JSONEncoder.wire.encode(
        Outcome(moved: [.init(source: path, trash: nil)], stopped: nil))
    }
    for name in ["a", "b", "c"] {
      let entry = CacheChoice(
        title: nil, reason: nil, path: "/fixture/" + name, bytes: 25, token: name)
      store.toggle(Pick(source, entry: entry, days: 3)!)
    }
    store.applySelection()
    precondition(store.busy == nil && requests.isEmpty)
    store.reviewing = true
    store.applySelection()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    precondition(
      requests == ["/fixture/a", "/fixture/b"] && store.history.count == 1 && store.picks.count == 2
        && store.issue != nil)
    let reloaded = Store(load: true, storage: temp)
    precondition(reloaded.history.first?.detail == "/fixture/a")
  }
  @MainActor
  static func render<V: View>(
    _ view: V, to target: URL, appearance: NSAppearance.Name,
    size: NSSize = NSSize(width: 1120, height: 655)
  ) throws {
    let host = NSHostingView(
      rootView: view.environment(\.colorScheme, appearance == .darkAqua ? .dark : .light))
    let window = NSWindow(
      contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.appearance = NSAppearance(named: appearance)
    window.contentView = host
    window.orderBack(nil)
    RunLoop.main.run(until: Date().addingTimeInterval(0.18))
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
