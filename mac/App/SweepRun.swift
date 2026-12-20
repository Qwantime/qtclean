import Foundation

/// The quick clean's part of the store: when the engine is asked to look, and the run that
/// takes the ticked rows by id on one press. Looks and runs never overlap: a run drops a look
/// in flight, no look starts while it goes, and a fresh one follows it.
extension Store {
  /// Every sweep reads the saved inventory, and stays quiet about the folders macOS asks
  /// about until the owner said «Проверить».
  func sweepScope() -> [String] {
    ((try? savedScope()) ?? []) + (sweep.asked ? [] : ["--quiet"])
  }
  /// The overview asks when it appears: the last look is ten minutes old, or the inventory
  /// started anew since it, as after «Проверить Mac».
  func sweepIfDue() {
    if sweep.due(epoch: epoch) { sweepNow() }
  }
  /// Looks again now. It changes nothing on the disk.
  func sweepNow() {
    guard report != nil else { return }
    sweep.begin(sweepScope(), epoch: epoch)
  }
  /// The owner's «Проверить» for groups a quiet look left: macOS may ask once per folder, and
  /// later looks include those folders.
  func sweepAsk() {
    guard report != nil, !sweep.taking else { return }
    sweep.halt()
    sweep.ask()
    sweepNow()
  }
  /// The one button of the card, the page and the deck. Emptying the Trash first looks again
  /// and asks with what that look found; anything else goes at once.
  func freeSweep() {
    guard busy == nil, report != nil, !sweep.sweeping, !sweep.taking, !sweep.take.isEmpty
    else { return }
    sweep.refusal = nil
    sweep.notice = nil
    guard sweep.emptying != nil else {
      let screened = sweep.screen(sweep.chosen)
      return takeSweep(screened.send, skipped: screened.skipped)
    }
    let scope = sweepScope()
    let at = epoch
    Task {
      await sweep.look(scope, epoch: at)
      guard sweep.failure == nil else { return }
      guard busy == nil else {
        sweep.notice = "QtClean занят другой работой: очистка не началась."
        return
      }
      if sweep.emptying != nil { return sweep.freeze(sweep.screen(sweep.chosen)) }
      // The Trash cannot be ticked any more: say why, and the rest goes without it.
      sweep.notice = "Корзина не очищена: " + sweep.trashTrouble
      let screened = sweep.screen(sweep.chosen)
      if !screened.send.isEmpty || !screened.skipped.isEmpty {
        takeSweep(screened.send, skipped: screened.skipped)
      }
    }
  }
  /// The sheet's «Очистить»: exactly the rows it was opened for, and only while no look
  /// arrived since; what runs is looked at once more, as at any press. While the store is busy
  /// it does nothing and the sheet stays.
  func confirmSweep() {
    guard busy == nil, !sweep.taking else { return }
    guard let frozen = sweep.frozen, frozen.look == sweep.looks else { return sweep.cancel() }
    sweep.cancel()
    let screened = sweep.screen(frozen.rows)
    takeSweep(screened.send, skipped: frozen.skipped + screened.skipped)
  }
  private func takeSweep(_ picks: [Sweep.Pick], skipped: [String]) {
    guard busy == nil else { return }
    guard !picks.isEmpty else { return sweep.finish(nil, chosen: [], skipped: skipped) }
    let scope = sweepScope()
    message = nil
    sweep.halt()
    sweep.taking = true
    operation("Очистка", mayCancel: false) {
      let receipt: SweepReceipt
      do {
        receipt = try await self.sweep.apply(picks.map(\.row.id), scope: scope)
      } catch {
        // The run may have changed the disk before it failed: look again, and refresh.
        self.sweep.refusal = error.localizedDescription
        self.sweep.taking = false
        self.freshness.moves += 1
        self.refreshSoon()
        self.sweepNow()
        return
      }
      self.sweep.finish(receipt, chosen: picks, skipped: skipped)
      self.record(receipt, chosen: picks)
      self.sweep.taking = false
      self.sweepNow()
      await self.soundings.take()
    }
  }
  /// The run in the journal like any cleanup. The inventory's findings it deleted leave the
  /// lists and the sediment, and a quiet check follows. What a run moves joins what still lies
  /// in the Trash; once the Trash is emptied, what was moved into it before is gone and no
  /// longer said to lie there.
  private func record(_ receipt: SweepReceipt, chosen: [Sweep.Pick]) {
    let rows = Dictionary(chosen.map { ($0.row.path, $0) }) { first, _ in first }
    let byID = Dictionary(chosen.map { ($0.row.id, $0) }) { first, _ in first }
    func entry(_ path: String, _ effect: String) -> CleanupRecord {
      CleanupRecord(
        id: path,
        name: rows[path].map { sweepTitle($0.row, in: $0.group) }
          ?? (path as NSString).lastPathComponent,
        detail: (path as NSString).abbreviatingWithTildeInPath, effect: effect)
    }
    var records = receipt.deleted.compactMap { deleted -> CleanupRecord? in
      if let path = deleted.path { return entry(path, "Удалено") }
      // An object without a place on disk, such as Docker's build cache.
      guard let id = deleted.id, let pick = byID[id] else { return nil }
      return CleanupRecord(
        id: id, name: sweepTitle(pick.row, in: pick.group), detail: pick.group.title,
        effect: "Удалено")
    }
    records += receipt.moved.map { entry($0.source, "В Корзину") }
    let emptied = (receipt.emptied?.count ?? 0) > 0
    if emptied, let trash = chosen.first(where: { $0.group.way == .empty }) {
      let count = receipt.emptied?.count ?? 0
      records.append(
        CleanupRecord(
          id: trash.row.path, name: "Корзина",
          detail: "\(count) " + numberWord(count, "объект", "объекта", "объектов"),
          effect: "Корзина очищена"))
    }
    if !records.isEmpty {
      history = records
      try? persist(JSONEncoder.wire.encode(records), name: "last-cleanup.json")
    }
    if !receipt.moved.isEmpty {
      // The Trash is emptied before anything is moved into it in the same run.
      let earlier = emptied ? [] : self.receipt?.moved ?? []
      self.receipt = Outcome(moved: earlier + receipt.moved, stopped: nil)
      try? persist(JSONEncoder.wire.encode(self.receipt), name: "last-move.json")
    } else if emptied {
      self.receipt = nil
      try? FileManager.default.removeItem(at: folder.appendingPathComponent("last-move.json"))
    }
    for gone in receipt.deleted.compactMap(\.path) {
      for item in report?.findings ?? [] {
        guard let path = item.path, path == gone || path.hasPrefix(gone + "/"),
          !finished.contains(item.id)
        else { continue }
        if path == gone { freed += item.bytes ?? 0 }
        finished.insert(item.id)
      }
    }
    freshness.moves += 1
    refreshSoon()
  }

  /// The inventory's finding a row of the tools or of Xcode is.
  func sweepFinding(_ row: SweepRow, in group: SweepGroup) -> Finding? {
    guard group.ofFindings else { return nil }
    return index.located[row.path].flatMap { index.items[$0] }
  }
  /// How a row is named: the finding's title, the application's name, the Trash's count, or
  /// the name the engine gave.
  func sweepTitle(_ row: SweepRow, in group: SweepGroup) -> String {
    if let item = sweepFinding(row, in: group) { return item.title }
    if group.way == .empty, let count = Int(row.name) {
      return "\(count) " + numberWord(count, "объект", "объекта", "объектов")
    }
    if group.ofApps, let named = sweep.named(row) { return named }
    return row.name
  }
}
