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
            id: SolOperator.key(pick), action: pick.id == b.id ? "suggest" : "execute",
            reason: "Подтверждено ядром")
        }
        if exec { precondition(!prompt.contains(SolOperator.key(b)) || allowExtra) }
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
        && store.history.first?.executor == SolClient.model)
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
      (try? SolOperator.decisions(
        .init(summary: "test", decisions: [alien]), for: [SolOperator.key(a)])) == nil)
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
              id: SolOperator.key(pick), action: "suggest", reason: "Эксклюзивная связь Compose")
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
    if ProcessInfo.processInfo.environment["QTCLEAN_TEST_SOL_OPERATOR"] == "1" {
      let sample = SolOperator.Item(
        id: "synthetic-cache-old", name: "Предыдущее поколение компиляции",
        location: "Demo/target/debug/incremental/example/old", operation: "В Корзину",
        project: "Demo",
        evidence:
          "Есть более новая завершённая сборка того же модуля. Проект единственный владелец. Тестовый объект.",
        selected: true, bytes: 4096)
      let response = try await SolOperator.reply(
        SolOperator.prompt(
          .init(phase: "execute", items: [sample], dependencies: [], completed: [])))
      let result = try SolOperator.decisions(response, for: [sample.id])
      guard let decision = result[sample.id] else {
        throw AppError("Модель не распознала тестовую операцию")
      }
      print("Live Sol structured dispatch with synthetic metadata: " + decision.action)
    }
    print(
      "Verified offline selection, optional Sol dispatch, held and unapproved extras, orphan Docker and date order."
    )
  }
}
