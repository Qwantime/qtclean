import Foundation

/// The confirmed selection goes to the engine one object at a time.
extension Store {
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
          self.freshness.moves += 1
          // A permit covers one removal.
          self.dockerPermits[item.id] = nil
          self.picks.removeValue(forKey: item.id)
          self.finished.insert(item.id)
          self.freed += item.bytes ?? 0
          records.append(
            .init(
              id: item.id, name: item.name, detail: item.detail, effect: item.effect,
              executor: assisted ? FindingAdvisor.model : nil))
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
        // Finished rows are already hidden. A quiet check follows and brings the new sizes.
        self.message = "Убрано: \(records.count). Размеры обновятся через несколько секунд."
      }
      await self.soundings.take()
      if !records.isEmpty { self.refreshSoon() }
    }
  }
  /// The agent moved an object through the engine after the owner's approval.
  func recordAgentMove(_ move: Outcome.Transfer) {
    freshness.moves += 1
    refreshSoon()
    finished.insert(move.source)
    picks.removeValue(forKey: move.source)
    // The lists show findings by id. A finding at the moved path or inside it left with it.
    for item in report?.findings ?? [] {
      guard let path = item.path, path == move.source || path.hasPrefix(move.source + "/") else {
        continue
      }
      if path == move.source { freed += item.bytes ?? 0 }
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
    Task { await soundings.take() }
  }
}
