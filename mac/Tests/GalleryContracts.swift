import AppKit
import SwiftUI

/// A report the size of a working Mac, so the renders show the interface as its owner sees it.
@MainActor
enum Fixture {
  static let home = NSHomeDirectory()
  static let now = Date().timeIntervalSince1970
  static let disk = DiskSpace(free: 138_420_000_000, total: 994_660_000_000)
  static let busyCache = home + "/.cache/uv"

  static func finding(
    _ id: String, _ rule: String, _ title: String, _ group: Category, _ verdict: Verdict,
    _ path: String?, _ gigabytes: Double, days: Double? = nil, cleanup: String? = nil,
    related: [String]? = nil, ticket: Bool = false
  ) -> Finding {
    Finding(
      id: id, rule: rule, title: title, group: group, verdict: verdict,
      path: path.map { home + "/" + $0 }, bytes: Int64(gigabytes * 1_000_000_000),
      partial: false, evidence: ["Найдено по правилу \(rule)."], cleanup: cleanup,
      action: ticket
        ? ObjectTicket(object: .init(kind: "docker_image", daemon: "desktop", id: id), token: id)
        : nil,
      related: related,
      assessment: days.map {
        Assessment(
          state: $0 > 30 ? .superseded : .current, at: now - $0 * 86400,
          reason: $0 > 30 ? "Сборку заменила более новая." : "Используется последней сборкой.")
      })
  }
  static let findings: [Finding] = [
    finding(
      "crm-target", "cargo-target", "Cargo · результаты сборки", .build, .review,
      "Work/harbor/target", 41.2, days: 12, cleanup: "cargo"),
    finding(
      "crm-modules", "node-modules", "Node.js · зависимости", .packages, .review,
      "Work/harbor/web/node_modules", 6.4, days: 45, cleanup: "dependency"),
    finding(
      "crm-next", "next-build", "Next.js · сборка", .build, .review, "Work/harbor/web/.next", 3.1,
      days: 52, cleanup: "webpack"),
    finding(
      "crm-backups", "backups", "Резервные копии", .workspace, .protected,
      "Work/harbor/migration/backups", 2.2, days: 20),
    finding(
      "crm-tree", "git-worktree", "Worktree · release-fix", .worktrees, .protected,
      "Work/trees/harbor-release", 0.96, days: 9),
    finding("crm-volume", "docker-volume", "harbor_pg", .docker, .protected, nil, 18.6),
    finding(
      "atlas-build", "swift-build", "SwiftPM · результаты сборки", .build, .review,
      "Work/atlas/.build", 8.7, days: 70),
    finding(
      "atlas-modules", "node-modules", "Node.js · зависимости", .packages, .review,
      "Work/atlas/site/node_modules", 2.1, days: 3, cleanup: "dependency"),
    finding(
      "atlas-runtime", "workspace-runtime", "Рабочие данные проекта", .workspace, .review,
      "Work/atlas/.runtime", 1.4, days: 6),
    finding(
      "studio-target", "cargo-target", "Cargo · результаты сборки", .build, .review,
      "Work/studio/target", 12.7, days: 2, cleanup: "cargo"),
    finding(
      "notes-venv", "python-env", "Python · окружение", .packages, .review, "Work/notes/.venv", 1.1,
      days: 96),
    finding(
      "pnpm", "pnpm-mac", "pnpm · хранилище пакетов", .packages, .rebuildable, "Library/pnpm/store",
      5.2, days: 1),
    finding(
      "uv", "uv-cache", "uv · кэш пакетов", .packages, .rebuildable, ".cache/uv", 3.9, days: 0.2),
    finding(
      "go", "go-mac", "Go · кэш компилятора", .packages, .rebuildable, "Library/Caches/go-build",
      2.3, days: 4),
    finding(
      "cargo", "cargo-cache", "Cargo · реестр пакетов", .packages, .rebuildable, ".cargo/registry",
      1.6, days: 8),
    finding(
      "playwright", "playwright-mac", "Playwright · браузеры", .packages, .rebuildable,
      "Library/Caches/ms-playwright", 1.1, days: 30),
    finding(
      "npm", "npm-content", "npm · объекты SHA-512", .packages, .rebuildable,
      ".npm/_cacache/content-v2/sha512", 0.64, days: 5, cleanup: "npm"),
    finding(
      "vm", "docker-vm", "Docker Desktop · диск виртуальной машины", .docker, .protected,
      "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw", 64),
    finding(
      "volumes", "docker-volumes", "Тома", .docker, .protected, nil, 31,
      related: ["crm-volume", "atlas-volume"]),
    finding(
      "images", "docker-images", "Образы", .docker, .protected, nil, 12.4, related: ["image-old"]),
    finding(
      "build", "docker-build", "Кэш сборки", .docker, .protected, nil, 7.8, related: ["layer-1"]),
    finding(
      "containers", "docker-containers", "Контейнеры", .docker, .protected, nil, 0.12, related: []),
    finding("atlas-volume", "docker-volume", "atlas_search", .docker, .protected, nil, 9.4),
    finding(
      "image-old", "docker-image", "postgres без тега", .docker, .review, nil, 1.3, ticket: true),
    finding(
      "layer-1", "docker-cache", "regular · zcpuelghwje2", .docker, .rebuildable, nil, 0.89,
      days: 40, ticket: true),
    finding(
      "codex-1", "codex-session", "Журнал сессии Codex", .agents, .protected,
      ".codex/sessions/2026/11/rollout-1.jsonl", 0.31, days: 14),
    finding(
      "codex-2", "codex-session", "Журнал сессии Codex", .agents, .protected,
      ".codex/sessions/2026/11/rollout-2.jsonl", 0.22, days: 21),
    finding(
      "claude-history", "claude-history", "Claude Code · история сеансов", .agents, .protected,
      ".claude/projects", 4.1, days: 1),
  ]
  static let projects: [Project] = [
    project(
      "harbor", ["crm-target", "crm-modules", "crm-next", "crm-backups", "crm-tree", "crm-volume"],
      sessions: 2),
    project("atlas", ["atlas-build", "atlas-modules", "atlas-runtime", "atlas-volume"]),
    project("studio", ["studio-target"]),
    project("notes", ["notes-venv"]),
    project("terminal-kit", []),
  ]
  static func project(_ name: String, _ ids: [String], sessions: Int = 0) -> Project {
    Project(
      id: name, path: home + "/Work/" + name,
      links: ids.map {
        .init(findingId: $0, relation: $0.hasSuffix("volume") ? "compose" : "directory")
      },
      sessions: (0..<sessions).map {
        .init(
          id: "0199-\(name)-\($0)", cwd: home + "/Work/" + name,
          agent: $0 == 0 ? "claude" : "codex",
          updatedAt: now - Double($0 + 1) * 86400, archived: false, related: Array(ids.prefix(2)))
      })
  }
  static var report: Report {
    Report(
      schema: 1, revision: "gallery", scanId: "gallery-scan", scannedAt: now - 1800,
      findings: findings, warnings: ["Docker ответил частично: размеры слоёв оценены."],
      projects: projects)
  }
  /// The fake engine of the gallery. It records what it was asked to move and moves nothing.
  @MainActor final class Engine {
    var moved: [(path: String, token: String)] = []
    /// Project roots: the real engine offers the whole project only as «Проект целиком».
    var roots = Set(projects.map(\.path))
    /// The folders whose contents the app asked for, one entry per engine call.
    var listed: [String] = []
    let vault = VaultStub()
    let sweep = SweepStub()
    func run(_ args: [String]) throws -> Data {
      func value(_ flag: String) -> String? {
        args.firstIndex(of: flag).map { args[$0 + 1] }
      }
      switch args.first {
      case "owner-preview":
        let rows = zip(args, args.dropFirst()).filter { $0.0 == "--path" }.map { _, path in
          var row: [String: Any] = ["path": path, "locked": false, "cautions": [String]()]
          if roots.contains(path) {
            row["reason"] =
              "Здесь находится проект \(path). Для него есть действие «Проект целиком»."
          } else if path == busyCache {
            row["reason"] = "Объект использует работающий процесс. Закройте его и повторите."
          } else {
            row["token"] = "ok:" + path
          }
          return row
        }
        return try JSONSerialization.data(withJSONObject: rows)
      case "choices":
        let root = value("--path") ?? ""
        return try JSONEncoder.wire.encode(
          ["debug/incremental/crm-1a2b/s-old", "debug/incremental/api-9f3c/s-old"].enumerated().map
          {
            CacheChoice(
              title: nil, reason: nil, path: root + "/" + $1,
              bytes: Int64(2_400_000_000 / ($0 + 1)),
              token: "leaf", assessment: findings[0].assessment)
          })
      case "recycle-path":
        guard let path = value("--path"), let token = value("--confirm") else {
          throw AppError("Нет пути или подтверждения")
        }
        moved.append((path, token))
        return try JSONEncoder.wire.encode(
          Outcome(
            moved: [
              .init(source: path, trash: home + "/.Trash/" + (path as NSString).lastPathComponent)
            ], stopped: nil))
      case "contents":
        // A project folder: tracked notes, an ignored output and a file Git keeps.
        let root = value("--path") ?? ""
        listed.append(root)
        let tracked = "Здесь есть файлы под контролем Git. Исходный код убирается через Git."
        let entries: [[String: Any]] = [
          ("output", "directory", 285_155_328, nil),
          ("docs", "directory", 118_784, tracked),
          ("README.md", "file", 12_288, tracked),
        ].map { name, kind, bytes, reason in
          [
            "name": name, "path": root + "/" + name, "kind": kind, "bytes": bytes,
            "partial": false, "modified": now - 86400, "locked": false,
            "cautions": [String](), "reason": reason ?? NSNull(),
            "token": reason == nil ? "ok:" + root + "/" + name : NSNull(),
          ]
        }
        return try JSONSerialization.data(withJSONObject: ["entries": entries, "limited": false])
      case "vault": return try vault.read(args)
      default: throw AppError("Галерея допускает только чтение")
      }
    }
  }
  static func store(_ engine: Engine, folder: URL, terminal: TerminalResources? = nil) -> Store {
    Store.contract(
      storage: folder, terminalResources: terminal, runner: { try engine.run($0) },
      streamer: { try await engine.vault.run($0, input: $1, line: $2) }, sweep: engine.sweep,
      disk: { disk })
  }
  /// Three days of agent turns in the ledger the engine would have written.
  static func writeLedger(to folder: URL) throws {
    let rows: [(Double, String, String, Int, Double)] = [
      (1, "harbor", "claude-opus-4", 182_000, 1.84), (2, "harbor", "claude-opus-4", 96_000, 0.92),
      (3, "atlas", "claude-sonnet-4", 61_000, 0.21),
      (2 * 86400, "atlas", "gpt-6.2-sol", 240_000, 1.37),
      (4 * 86400, "studio", "claude-opus-4", 310_000, 3.05),
      (20 * 86400, "harbor", "claude-sonnet-4", 520_000, 1.66),
    ]
    let lines = rows.map { age, name, model, tokens, cost in
      #"{"at":\#(Int(now - age)),"project":"\#(name)","name":"\#(name)","source":"terminal","agent":"claude","model":"\#(model)","effort":"high","input":\#(tokens / 4),"output":\#(tokens / 8),"cache_read":\#(tokens / 2),"cache_write":\#(tokens / 8),"cost_usd":\#(cost),"millis":14200,"steps":3}"#
    }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try Data((lines.joined(separator: "\n") + "\n").utf8).write(
      to: folder.appendingPathComponent("usage.jsonl"))
  }
}

extension NativeContracts {
  /// Renders every screen of the redesign and holds its contracts: the overview offers the
  /// quick cleanup the engine allows, the deck follows the disk and the selection, the
  /// settings write the keys the agent reads.
  @MainActor static func testGallery(folder: URL) async throws {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: temp) }
    try Fixture.writeLedger(to: temp)
    let engine = Fixture.Engine()
    let store = Fixture.store(engine, folder: temp)
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let large = NSSize(width: 1160, height: 740)
    let small = NSSize(width: 730, height: 490)

    try await render(
      Inventory(store: store), to: shot("home-first-run"), appearance: .aqua, size: large)
    store.report = Fixture.report
    store.history = [
      .init(
        id: Fixture.home + "/Library/Caches/Homebrew", name: "Homebrew · загрузки",
        detail: "~/Library/Caches/Homebrew", effect: "В Корзину"),
      .init(
        id: Fixture.home + "/Work/atlas/dist", name: "dist", detail: "~/Work/atlas/dist",
        effect: "В Корзину", executor: "opus"),
    ]
    store.receipt = Outcome(
      moved: [
        .init(
          source: Fixture.home + "/Library/Caches/Homebrew",
          trash: Fixture.home + "/.Trash/Homebrew")
      ],
      stopped: nil)

    // The overview: the quick cleanup starts from the sweep's smart rows, and its button names
    // what they free at once.
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 740), styleMask: [.borderless],
      backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    for _ in 0..<100 where button("quick-clean", in: host)?.isEnabled != true {
      try await Task.sleep(for: .milliseconds(20))
    }
    // The tools among the smart rows are the caches the inventory calls rebuildable.
    let allowed = Fixture.findings.filter {
      $0.verdict == .rebuildable && $0.path != nil && $0.path != Fixture.busyCache
    }
    let total = allowed.compactMap(\.bytes).reduce(0, +)
    await store.soundings.take()
    guard let quick = button("quick-clean", in: host), quick.isEnabled,
      quick.title == "Освободить " + Finding.format(store.sweep.now),
      store.sweep.ticked == Set(SweepStub.smart), store.depths.ready == store.sweep.now,
      store.depths.disk == Fixture.disk, store.soundings.spentToday > 2.9
    else {
      throw AppError(
        "Обзор не показал быструю очистку: \(button("quick-clean", in: host)?.title ?? "нет кнопки"), "
          + (store.message ?? ""))
    }
    try await render(Inventory(store: store), to: shot("home"), appearance: .darkAqua, size: large)
    try await render(
      Inventory(store: store), to: shot("home-light-system"), appearance: .aqua, size: large)
    try await render(
      Inventory(store: store), to: shot("home-narrow"), appearance: .darkAqua, size: small)

    // The deck: silent without a selection, armed by one.
    guard let confirm = button("confirm-selection", in: host), !confirm.isEnabled,
      confirm.title == "Очистить выбранное"
    else { throw AppError("Дек без выбора должен молчать") }
    let found = store.depths.found
    let leaf = CacheChoice(
      title: nil, reason: nil, path: Fixture.home + "/Work/studio/target/debug/incremental/old",
      bytes: 1_200_000_000, token: "leaf")
    let pick = Pick(Fixture.findings.first { $0.id == "studio-target" }!, entry: leaf, days: 3)!
    store.toggle(pick)
    try await Task.sleep(for: .milliseconds(60))
    guard let armed = button("confirm-selection", in: host), armed.isEnabled,
      armed.title == "В Корзину", store.selectionEffects == "Можно восстановить из Корзины"
    else { throw AppError("Дек не отозвался на выбор") }
    for project in store.index.projects { _ = try await store.loadOffer(project) }
    try await render(
      Inventory(store: store, destination: .project("studio"), tab: .links),
      to: shot("list-selection"), appearance: .darkAqua, size: large)
    try await render(
      Inventory(store: store, destination: .project("studio"), tab: .links),
      to: shot("list-selection-narrow"),
      appearance: .darkAqua, size: small)
    store.toggle(pick)

    // One press sends exactly the ticked rows; the tools among them leave the sediment.
    quick.performClick(nil)
    for _ in 0..<300
    where store.busy != nil || store.sweep.sweeping || engine.sweep.inputs.isEmpty {
      try await Task.sleep(for: .milliseconds(10))
    }
    struct Take: Decodable { let take: [String] }
    let took = try engine.sweep.inputs.map {
      try JSONDecoder().decode(Take.self, from: Data($0.utf8)).take
    }
    precondition(
      took == [SweepStub.smart] && engine.moved.isEmpty && allowed.allSatisfy(store.hasLeft)
        && store.picks.isEmpty && store.freed == total && store.depths.found == found - total
        && store.history.count == SweepStub.smart.count,
      "Быстрая очистка обошла выбор или не дошла до ядра")
    try await render(
      Inventory(store: store), to: shot("home-after-cleanup"), appearance: .darkAqua, size: large)
    // A folder the owner or the agent removed takes the findings inside it out of the
    // project's weight, whether it left by its id or by its path.
    let crm = store.index.projects.first { $0.id == "harbor" }!
    let web = Fixture.findings.filter { ["crm-modules", "crm-next"].contains($0.id) }
    let weightBefore = store.weight(crm)
    store.finished.insert(Fixture.home + "/Work/harbor/web")
    precondition(
      web.allSatisfy(store.hasLeft)
        && store.weight(crm) == weightBefore - web.compactMap(\.bytes).reduce(0, +),
      "Вложенные находки остались в весе проекта")
    try await store.refreshFixture(Fixture.report)
    store.message = nil
    for project in store.index.projects { _ = try await store.loadOffer(project) }

    // The existing screens in the theme.
    for (name, view) in [
      ("project-cleanup", Inventory(store: store, destination: .project("harbor"), tab: .cleanup)),
      ("project-sessions", Inventory(store: store, destination: .project("harbor"), tab: .sessions)),
      ("docker", Inventory(store: store, destination: .docker)),
      ("shared", Inventory(store: store, destination: .shared)),
      ("all", Inventory(store: store, destination: .all)),
      ("finding", Inventory(store: store, destination: .project("harbor"), finding: "crm-target")),
    ] {
      try await render(view, to: shot(name), appearance: .darkAqua, size: large)
    }
    try await testProjectFolder(store, shot: shot)
    let summary = ["docker-volumes", "docker-images", "docker-build", "docker-containers"]
      .compactMap { rule in Fixture.findings.first { $0.rule == rule } }
    try await render(
      DockerOverview(store: store, dockerSummary: summary) { _, _ in }.nightWater(),
      to: shot("docker-technical"), appearance: .darkAqua, size: NSSize(width: 928, height: 632))
    store.setMark(.keep, target: ReviewTarget(Fixture.findings.first { $0.id == "crm-backups" }!))
    store.setMark(
      .later, target: ReviewTarget(Fixture.findings.first { $0.id == "atlas-runtime" }!))
    try await render(
      Inventory(store: store, destination: .triage), to: shot("triage"), appearance: .darkAqua,
      size: large)
    store.setMark(nil, target: ReviewTarget(Fixture.findings.first { $0.id == "crm-backups" }!))
    store.setMark(nil, target: ReviewTarget(Fixture.findings.first { $0.id == "atlas-runtime" }!))
    // A running check: the chip turns live and the waterline carries the sonar.
    store.busy = "Идёт проверка"
    try await render(
      Inventory(store: store), to: shot("home-scanning"), appearance: .darkAqua, size: large)
    store.busy = nil
    try await render(
      Inventory(store: store, destination: .project("harbor"), tab: .cleanup),
      to: shot("project-cleanup-narrow"), appearance: .darkAqua, size: small)
    store.toggle(pick)
    try await render(
      QueueSheet(store: store), to: shot("sheet-queue"), appearance: .darkAqua,
      size: NSSize(width: 575, height: 440))
    store.toggle(pick)
    try await render(
      HistorySheet(store: store), to: shot("sheet-history"), appearance: .darkAqua,
      size: NSSize(width: 560, height: 380))

    // Settings: every tab renders, and the look does not follow the system appearance.
    for tab in SettingsTab.allCases {
      try await render(
        SettingsView(store: store, tab: tab), to: shot("settings-\(tab)"), appearance: .darkAqua,
        size: NSSize(width: 640, height: 520))
    }
    try await render(
      SettingsView(store: store, tab: .agent), to: shot("settings-agent-light-system"),
      appearance: .aqua, size: NSSize(width: 640, height: 520))
    let dark = try Data(contentsOf: shot("settings-agent"))
    let light = try Data(contentsOf: shot("settings-agent-light-system"))
    precondition(dark == light, "Тема зависит от системного оформления")

    // The settings write the keys the agent client and the terminal read.
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", "agentEffort", "agentAccess"]
    let before = keys.map { defaults.string(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    store.chooseAgent(.codex, model: nil)
    precondition(
      defaults.string(forKey: "agentProvider") == "codex"
        && defaults.string(forKey: "agentModel") == nil
        && AgentClient.provider == .codex && AgentClient.model == AgentProvider.codex.defaultModel)
    store.chooseAgent(.claude, model: "sonnet")
    store.tuneAgent("agentEffort", "xhigh", restart: true)
    store.tuneAgent("agentAccess", "read", restart: false)
    precondition(
      defaults.string(forKey: "agentProvider") == "claude"
        && defaults.string(forKey: "agentModel") == "sonnet"
        && defaults.string(forKey: "agentEffort") == "xhigh"
        && defaults.string(forKey: "agentAccess") == "read"
        && AgentClient.effort == "xhigh" && AgentClient.access == "read")
    store.autoRefresh = false
    store.refreshMinutes = 5
    precondition(
      defaults.bool(forKey: "autoRefresh") == false
        && defaults.integer(forKey: "refreshMinutes") == 5)
    defaults.removeObject(forKey: "autoRefresh")
    defaults.removeObject(forKey: "refreshMinutes")
    print(
      "The overview freed exactly the caches the engine allowed, the deck followed the disk and the selection, the settings kept the agent's keys."
    )
  }
}

extension Store {
  /// A fresh inventory for the gallery, as a real check would deliver it.
  fileprivate func refreshFixture(_ report: Report) async throws {
    self.report = report
    finished = []
    freed = 0
    picks = [:]
  }
}

extension NativeContracts {
  /// A project page lists the project's own folder first, also when nothing in it is a finding,
  /// and a list folds two and more session logs of the agents into one line.
  @MainActor static func testProjectFolder(_ store: Store, shot: (String) -> URL) async throws {
    let large = NSSize(width: 1160, height: 740)
    let empty = store.index.projects.first { $0.id == "terminal-kit" }!
    let page = { (project: Project) in
      Place(
        store: store, nav: Navigation(route: .project(project.id), chosenTab: .links),
        destination: .project(project.id), order: .largest)
    }
    _ = try await store.loadFolder(empty.path)
    let rows = page(empty).rows
    precondition(
      rows.map(\.id) == [empty.folderID] && rows[0].path == empty.path
        && rows[0].bytes == 285_155_328 + 118_784 + 12_288,
      "Проект без находок не показал свою папку: \(rows.map(\.id))")
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    precondition(
      page(harbor).rows.first?.id == harbor.folderID && page(harbor).rows.count > 1,
      "Папка проекта не стоит первой среди его связей")
    var cleanup = Navigation(route: .project(harbor.id))
    cleanup.tab = .cleanup
    precondition(
      Place(store: store, nav: cleanup, destination: .project(harbor.id), order: .largest).rows
        .allSatisfy { $0.id != harbor.folderID }, "Папка проекта попала в список очистки")
    // A choice inside the folder belongs to its project.
    let output = store.folders[empty.path]!.entries[0]
    let pick = Pick(
      parent: rows[0], path: output.path, name: output.name, bytes: output.bytes,
      option: output.option)!
    precondition(store.projectFor(pick)?.id == empty.id, "Выбор в папке проекта потерял проект")
    try await renderOwnFolder(shot: shot)

    let all = Place(store: store, nav: Navigation(route: .all), destination: .all, order: .largest)
    let logs = Set(["codex-1", "codex-2"])
    let folded = all.lines(all.rows, open: false)
    let groups = folded.compactMap { line -> [String]? in
      if case .sessions(let items) = line { return items.map(\.id) }
      return nil
    }
    precondition(
      groups.count == 1 && Set(groups[0]) == logs && !folded.contains { logs.contains($0.id) },
      "Журналы сессий не свернулись в одну строку: \(groups)")
    let unfolded = all.lines(all.rows, open: true)
    let at = unfolded.firstIndex { $0.id == Place.Line.sessionsID }!
    precondition(
      unfolded.count == folded.count + 2
        && Set(unfolded[(at + 1)...(at + 2)].map(\.id)) == logs,
      "Раскрытая группа не показала журналы под собой")
    try await render(
      Inventory(store: store, destination: .all, unfolded: [Place.Line.sessionsID]),
      to: shot("all-sessions-open"), appearance: .darkAqua, size: large)
    print("A project page shows its own folder first, and session logs fold into one line.")
  }
  /// A folder only unfolds when it exists, so this page stands on a disposable folder under home.
  @MainActor static func renderOwnFolder(shot: (String) -> URL) async throws {
    let manager = FileManager.default
    let bench = URL(fileURLWithPath: Fixture.home)
      .appendingPathComponent("Library/Caches/dev.qtclean.bench/gallery-" + UUID().uuidString)
    let storage = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer {
      try? manager.removeItem(at: bench)
      try? manager.removeItem(at: storage)
    }
    let root = bench.appendingPathComponent("notes-only")
    try manager.createDirectory(at: root, withIntermediateDirectories: true)
    let claude = Fixture.finding(
      "claude-notes", "claude-sessions", "Сессии Claude Code", .agents, .protected,
      ".claude/projects/-notes-only", 0.04, days: 2)
    let logs = Fixture.findings.filter { $0.rule == "codex-session" } + [claude]
    let project = Project(
      id: "notes-only", path: root.path,
      links: logs.map { .init(findingId: $0.id, relation: "session_log") }, sessions: [])
    let engine = Fixture.Engine()
    engine.roots.insert(root.path)
    let store = Fixture.store(engine, folder: storage)
    store.report = Report(
      schema: 1, revision: "gallery", scanId: "gallery-scan", scannedAt: Fixture.now - 1800,
      findings: Fixture.findings + [claude], warnings: [], projects: [project])
    let large = NSSize(width: 1160, height: 740)
    try await render(
      Inventory(store: store, destination: .project(project.id), tab: .links),
      to: shot("project-folder"),
      appearance: .darkAqua, size: large)
    // Only an unfolded folder reads its listing, and it reads it once.
    guard store.folders[root.path]?.entries.count == 3, engine.listed == [root.path] else {
      throw AppError("Папка проекта не раскрылась сама или читалась не один раз: \(engine.listed)")
    }
    guard let option = store.ownerOptions[root.path], option.token == nil, option.reason != nil
    else { throw AppError("Корень проекта стал выбираемым") }
    try await render(
      Inventory(
        store: store, destination: .project(project.id), tab: .links,
        unfolded: [Place.Line.sessionsID]),
      to: shot("project-sessions-open"), appearance: .darkAqua, size: large)
  }
}
