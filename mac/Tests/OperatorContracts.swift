import Foundation

extension NativeContracts {
  @MainActor static func testOperator(project: Project, source: Finding) async throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    let report = Report(
      schema: 1, revision: "test", scanId: "test", scannedAt: 1, findings: [source], warnings: [],
      projects: [project])
    func entry(_ name: String) -> CacheChoice {
      CacheChoice(
        title: name, reason: nil, path: source.path! + "/" + name, bytes: 80, token: "proof-" + name
      )
    }
    let a = Pick(source, entry: entry("chosen"), days: 3)!
    let b = Pick(source, entry: entry("extra"), days: 3)!
    var dispatched: [String] = []
    var phases: [String] = []
    var allowExtra = false
    let store = Store(
      load: false, storage: folder,
      operatorReply: { prompt in
        let exec = prompt.contains("\"phase\":\"execute\"")
        phases.append(exec ? "execute" : "review")
        let permitted = exec ? [a] : [a, b]
        let decisions = permitted.map { pick in
          AgentReply.Decision(
            id: AgentOperator.key(pick), action: pick.id == b.id ? "suggest" : "execute",
            reason: "Подтверждено ядром")
        }
        if exec { precondition(!prompt.contains(AgentOperator.key(b)) || allowExtra) }
        return AgentReply(summary: "Проверены две сборки.", decisions: decisions)
      },
      runner: { args in
        switch args.first {
        case "choices": return try JSONEncoder.wire.encode([entry("chosen"), entry("extra")])
        case "scan": return try JSONEncoder.wire.encode(report)
        case "recycle":
          let path = args[args.firstIndex(of: "--item")! + 1]
          dispatched.append(path)
          return try JSONEncoder.wire.encode(
            Outcome(moved: [.init(source: path, trash: nil)], stopped: nil))
        default: throw AppError("Unexpected tool")
        }
      })
    store.report = report
    store.toggle(a)
    store.prepareAgent()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    guard let draft = store.agentDraft else {
      throw AppError("Проверка операций не открылась · " + (store.issue ?? ""))
    }
    precondition(
      phases == ["review"] && dispatched.isEmpty && store.picks.count == 1
        && draft.lines.first(where: { $0.id == b.id })?.decision == "suggest")
    store.acceptAgent(draft, chosen: [a.id], execute: true)
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    precondition(
      phases == ["review", "execute"] && dispatched == [a.id]
        && store.history.first?.executor == FindingAdvisor.model)
    // A finished object stays hidden until the owner checks the inventory again.
    store.toggle(a)
    precondition(store.picks.isEmpty)
    try await store.refresh()
    // The model may withhold even an owner-confirmed item.
    allowExtra = true
    store.toggle(a)
    store.prepareAgent()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    guard let second = store.agentDraft else { throw AppError("Повторная проверка не открылась") }
    store.acceptAgent(second, chosen: [a.id, b.id], execute: true)
    while store.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    precondition(dispatched == [a.id, a.id] && store.picks.keys.contains(b.id))
    let alien = AgentReply.Decision(id: "outside", action: "execute", reason: "hold")
    precondition(
      (try? AgentOperator.decisions(
        .init(summary: "test", decisions: [alien]), for: [AgentOperator.key(a)])) == nil)
    let docker = Finding(
      id: "image", rule: "docker-image", title: "fixture", group: .docker, verdict: .review,
      path: nil, bytes: 8, partial: false, evidence: [], cleanup: nil,
      action: .init(object: .init(kind: "docker_image", daemon: "test", id: "img"), token: "t"))
    let pick = Pick(docker)!
    store.toggle(pick)
    precondition(store.picks[pick.id] == nil && !store.canSelect(pick))
    precondition(
      InventoryOrder.oldest.before(1, nil, 0, 50, "z", "a")
        && InventoryOrder.newest.before(2, 1, 0, 50, "z", "a"))
    let compose = Project(
      id: "owner", path: "/Fixture/Project",
      links: [.init(findingId: docker.id, relation: "compose_label")], sessions: [])
    let inventory = Report(
      schema: 1, revision: "t", scanId: "docker-scan", scannedAt: 1, findings: [docker],
      warnings: [], projects: [compose])
    var dockerActions = 0
    let reviewStore = Store(
      load: false, storage: folder,
      operatorReply: { _ in
        .init(
          summary: "Один проект.",
          decisions: [
            .init(
              id: AgentOperator.key(pick), action: "suggest", reason: "Эксклюзивная связь Compose")
          ])
      },
      runner: { args in
        switch args.first {
        case "project-docker":
          return Data(
            #"{"candidates":[{"id":"image","fingerprint":"live"}],"resources":[],"warning":null}"#
              .utf8)
        case "remove-project-docker":
          let grant = try JSONDecoder.wire.decode(
            DockerPermit.self, from: Data(args[args.firstIndex(of: "--permit")! + 1].utf8))
          precondition(
            grant.fingerprint == "live" && grant.project == compose.id
              && grant.scan == inventory.scanId && grant.id == pick.id)
          dockerActions += 1
          return Data(#"{"removed":true}"#.utf8)
        case "scan": return try JSONEncoder.wire.encode(inventory)
        default: throw AppError("Обход проверки Docker")
        }
      })
    reviewStore.report = inventory
    precondition(!reviewStore.canSelect(pick))
    reviewStore.prepareAgent(project: compose, dockerOnly: true)
    while reviewStore.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    guard let dockerDraft = reviewStore.agentDraft else { throw AppError("Нет проверки Docker") }
    precondition(
      reviewStore.picks.isEmpty && dockerActions == 0 && !dockerDraft.lines[0].wasSelected)
    reviewStore.acceptAgent(dockerDraft, chosen: [pick.id], execute: false)
    precondition(dockerActions == 0 && reviewStore.picks.count == 1)
    reviewStore.confirmSelection()
    while reviewStore.busy != nil { try await Task.sleep(for: .milliseconds(5)) }
    precondition(
      dockerActions == 1 && reviewStore.history.count == 1 && reviewStore.dockerPermits.isEmpty)
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_LIVE_OPERATOR"] == "1" {
      try await testLiveOperator()
    }
    print(
      "Verified offline selection, optional agent dispatch, held and unapproved extras, orphan Docker and date order."
    )
  }
}

extension NativeContracts {
  /// Exercise the real provider, scoped Rust command, Finder receipt and restoration on a disposable project.
  @MainActor static func testLiveOperator() async throws {
    let fm = FileManager.default
    let base = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent(
      "build", isDirectory: true
    )
    .appendingPathComponent("qtclean-operator-" + UUID().uuidString, isDirectory: true)
    try fm.createDirectory(at: base, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: base) }
    let project = base.resolvingSymlinksInPath().appendingPathComponent("Demo")
    let support = base.appendingPathComponent("QtClean")
    let profile = project.appendingPathComponent(".next/cache/webpack/client-production")
    try fm.createDirectory(at: profile, withIntermediateDirectories: true)
    try fm.createDirectory(at: support, withIntermediateDirectories: true)
    let old = profile.appendingPathComponent("index.pack.old")
    let current = profile.appendingPathComponent("index.pack")
    let original = Data("old test index".utf8)
    try original.write(to: old)
    try Data("current test index".utf8).write(to: current)
    try fm.setAttributes(
      [.modificationDate: Date(timeIntervalSinceNow: -10 * 86400)], ofItemAtPath: old.path)
    try Data("{}".utf8).write(to: project.appendingPathComponent("package.json"))
    try Data(".next/\n".utf8).write(to: project.appendingPathComponent(".gitignore"))
    _ = try await Engine.run(
      ["init", "-q"], using: URL(fileURLWithPath: "/usr/bin/git"), directory: project)
    let binary = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent(
      "target/release/qtclean")
    let scanArgs = ["scan", "--root", project.path, "--workspace-only", "--no-docker"]
    let report = try await Engine.run(scanArgs, using: binary)
    try report.write(to: support.appendingPathComponent("last.json"))
    let store = Store(
      load: false, storage: support,
      runner: { args in
        // All scan calls and all mutations in this test belong to this fixture.
        if args.first == "scan" { return try await Engine.run(scanArgs, using: binary) }
        guard ["choices", "recycle"].contains(args.first),
          let pathFlag = args.firstIndex(of: "--path"),
          args[pathFlag + 1] == project.appendingPathComponent(".next").path
        else { throw AppError("Команда вышла за границы тестового проекта") }
        if args.first == "recycle" {
          guard let flag = args.firstIndex(of: "--item"), args[flag + 1] == old.path else {
            throw AppError("Тест разрешает одну ротацию webpack")
          }
        }
        return try await Engine.run(args, using: binary)
      })
    store.report = try Report.parse(report)
    guard let root = store.index.projects.first(where: { $0.path == project.path }) else {
      throw AppError("Тестовый проект не найден")
    }
    let offer = try await store.loadOffer(root)
    guard let pick = offer.items.first(where: { $0.pick.filePath == old.path })?.pick else {
      throw AppError("Тестовая ротация не найдена")
    }
    store.toggle(pick)
    store.prepareAgent()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(50)) }
    guard let draft = store.agentDraft,
      draft.lines.contains(where: { $0.id == pick.id && $0.decision == "execute" }),
      fm.fileExists(atPath: old.path)
    else {
      throw AppError(store.issue ?? "Агент сохранил тестовый объект во время разбора.")
    }
    store.acceptAgent(draft, chosen: [pick.id], execute: true)
    while store.busy != nil { try await Task.sleep(for: .milliseconds(50)) }
    guard let moved = store.receipt?.moved.first, moved.source == old.path, let trash = moved.trash
    else {
      throw AppError(store.issue ?? "Нет квитанции о выполнении тестовой операции.")
    }
    try fm.moveItem(at: URL(fileURLWithPath: trash), to: old)
    guard try Data(contentsOf: old) == original, fm.fileExists(atPath: current.path),
      store.history.first?.executor == FindingAdvisor.model
    else { throw AppError("Не удалось проверить восстановление тестовой ротации.") }
    print(
      "The live agent dispatched one real Rust operation. The disposable webpack rotation was restored from Finder Trash; its current index was preserved."
    )
  }
}
