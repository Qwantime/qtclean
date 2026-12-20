import AppKit

/// A plan carried out: one at a time, the app's busy state while it goes, with the engine's
/// progress, a stop the engine heeds between steps, and the receipt it prints however it ended.
extension Board {
  /// A plan that runs: the sheet that started it, the plan it carries out, where it stands.
  struct Run {
    let id = UUID()
    let sheet: UUID
    let project: Project
    let snapshot: Bool
    let plan: TrimPlan
    /// The whole project or the ticked rows, and the chip whose set was exactly what went.
    var kind = Sheet.Kind.trim
    var preset: Preset?
    /// The snapshot's progress, and the step the engine is on once the snapshot is proven.
    var saving: VaultStep?
    var at: RunLine?
    var stopping = false
    /// When the engine was last heard of: a line, or the stop asked for.
    var heard = Date()
    /// Asked to stop, the engine stayed silent past the grace: the owner may end it outright.
    var overdue = false
    /// The app waits for this run to quit.
    var quitting = false
    /// Until the engine names its first step, the snapshot is what runs.
    var inSnapshot: Bool { snapshot && at == nil }
  }
  static let interrupted = "Запуск прерван. Что успело уйти, покажет обновлённый разбор."

  /// Runs the plan on screen with the token it showed, and waits for its end. The scope is the
  /// store's of the moment: the token seals the inventory's shape, not the scan.
  func confirm() async {
    guard let shown = sheet, canConfirm(shown), let plan = shown.plan, let token = plan.token,
      let scope = scope?(shown.project)
    else { return }
    // The whole project goes with the choice its plan was asked with, and only the archive's
    // choice takes a snapshot first.
    let keep = shown.kind == .whole ? shown.keptAsked : nil
    let run = Run(
      sheet: shown.id, project: shown.project,
      snapshot: shown.kind == .whole ? keep == .archive : shown.snapshot,
      plan: plan, kind: shown.kind, preset: exact(shown.project.id))
    running = run
    sheet?.run = run.id
    let verb = shown.kind == .trim ? "trim-apply" : "whole-remove"
    let args = [verb] + scope + config + (keep?.arguments ?? []) + ["--confirm", token]
    let input = try? shown.asked.map { try Choice.wire($0) }
    let (stream, id) = (self.stream, run.id)
    let task = Task {
      try await stream(args, input) { [weak self] line in
        Task { @MainActor in self?.heard(line, in: id) }
      }
    }
    work = task
    Task { [weak self] in
      let result = await task.result
      self?.finish(id, result)
    }
    // Until the run ends, also when the owner ends an engine that does not.
    await withCheckedContinuation { waiting = $0 }
  }
  private func heard(_ line: Data, in run: UUID) {
    guard running?.id == run else { return }
    running?.heard = Date()
    running?.overdue = false
    if let at = try? JSONDecoder.wire.decode(RunLine.self, from: line), at.progress == "step" {
      running?.at = at
    } else if let saving = try? JSONDecoder.wire.decode(VaultStep.self, from: line) {
      running?.saving = saving
    }
  }
  /// Asks the engine to stop: during the snapshot nothing is removed, after it the step in hand
  /// is finished. The run then ends with the engine's receipt.
  func stop() {
    guard let run = running, !run.stopping else { return }
    running?.stopping = true
    running?.heard = Date()
    work?.cancel()
    watch(run.id)
  }
  /// After the stop, the engine has the grace to answer: a line or its end. Silent past it,
  /// the run may be ended outright; a quit does so by itself.
  private func watch(_ id: UUID) {
    Task {
      while let run = running, run.id == id {
        let left = grace - .seconds(Date().timeIntervalSince(run.heard))
        guard left <= .zero else {
          try? await Task.sleep(for: left)
          continue
        }
        // A line that comes later takes the offer back; silence again brings it back.
        if !run.overdue { running?.overdue = true }
        if run.quitting { return abandon() }
        try? await Task.sleep(for: grace)
      }
    }
  }
  /// «Прервать сейчас»: the engine that stayed silent after the stop is ended in the middle of
  /// its step, and the run ends as interrupted; the new survey shows what went.
  func abandon() {
    guard let run = running, run.overdue else { return }
    kill()
    finish(run.id, .failure(CancellationError()))
  }
  /// Quitting while a plan runs: the run is asked to stop and the app ends with its receipt,
  /// or once the engine stayed silent past the grace.
  func quit(then: @escaping () -> Void) {
    guard running != nil else { return then() }
    ending.append(then)
    running?.quitting = true
    if running?.overdue == true { return abandon() }
    stop()
  }
  /// The end of a run, however it ended: the receipt goes into the sheet that started the run,
  /// into the journal, and the board is read again. A run that took something starts the
  /// choice anew; after one that took nothing the ticks stay for another try.
  private func finish(_ id: UUID, _ result: Result<Data, Error>) {
    guard let run = running, run.id == id else { return }
    running = nil
    work = nil
    var receipt: TrimReceipt?
    var failure: String?
    switch result {
    case .success(let data):
      receipt = try? JSONDecoder.wire.decode(TrimReceipt.self, from: data)
      if receipt == nil { failure = Self.interrupted }
    case .failure(let error):
      failure =
        run.stopping || error is CancellationError ? Self.interrupted : error.localizedDescription
    }
    if sheet?.run == id {
      sheet?.receipt = receipt
      sheet?.failure = failure
    }
    ran?(receipt)
    ended?(run, receipt)
    if receipt?.changed == true {
      edit(run.project.id) { desk in
        for gone in desk.cut.union(desk.unlock) { desk.drop(gone) }
        desk.preset = nil
      }
    }
    refresh(run.project)
    let resume = waiting
    waiting = nil
    resume?.resume()
    let after = ending
    ending = []
    for then in after { then() }
  }

  /// «Вернуть историю»: the history QtClean cut comes back from the server or the archive.
  func restoreHistory(_ project: Project) {
    guard desks[project.id]?.history?.running != true, let scope = scope?(project) else { return }
    edit(project.id) { $0.history = Restore() }
    let args = ["history-restore"] + scope + config
    Task {
      var back = Restore(running: false)
      do {
        let data = try await stream(args, nil) { [weak self] line in
          guard let step = try? JSONDecoder.wire.decode(VaultStep.self, from: line) else { return }
          Task { @MainActor in self?.edit(project.id) { $0.history?.step = step } }
        }
        let commits = try JSONDecoder.wire.decode(Restored.self, from: data).commits
        back.said =
          commits.map {
            "История возвращена: \($0) " + numberWord($0, "коммит", "коммита", "коммитов") + "."
          }
          ?? "История возвращена."
      } catch {
        back.failed = true
        back.said = error.localizedDescription
      }
      edit(project.id) { $0.history = back }
      if !back.failed { refresh(project) }
    }
  }
}
/// The app's answer to «Завершить» while a plan runs: the run is asked to stop after its step
/// in hand, and the app ends once its receipt is in the journal, never with the engine left
/// running alone. An engine silent past the grace is ended outright, so the quit ends too.
@MainActor final class Ending: NSObject, NSApplicationDelegate {
  weak var store: Store?
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    guard let store else { return .terminateNow }
    let waits = Self.wait(store) { sender.reply(toApplicationShouldTerminate: true) }
    return waits ? .terminateLater : .terminateNow
  }
  /// What must end before the app does: an export or an import, whose engine removes what it
  /// wrote; a record, stopped as «Остановить» does so that QtArchitect is not left running;
  /// a board's run, after its step in hand. `then` runs once it ended. False when none runs.
  static func wait(_ store: Store, then: @escaping () -> Void) -> Bool {
    if store.archive.stopRun(then: then) { return true }
    if store.records.stopRun(then: then) { return true }
    guard store.board.running != nil else { return false }
    // What the app waits for, where the owner looks while it is busy.
    store.busy = "Выход после шага: движок заканчивает его и присылает квитанцию"
    store.board.quit(then: then)
    return true
  }
}

extension Store {
  /// Nothing on a board is pressed while a sheet is open, a plan runs or the app is busy: the
  /// board's own sheet, a record's, an export's or an import's, so that no second sheet is
  /// asked for underneath. A finished export does not hold the board: its own «Убрать проект
  /// с этого Mac…» hands over to the board's sheet.
  var boardIdle: Bool {
    guard busy == nil, board.running == nil, board.sheet == nil, records.sheet == nil else {
      return false
    }
    switch archive.sheet {
    case nil: return true
    case .export(let export): return export.phase == .done
    default: return false
    }
  }
  /// The board of a project: its survey with the tails, once per inventory shape.
  func openBoard(_ project: Project) { board.open(project, epoch: epoch) }
  func refreshBoard(_ project: Project) { board.refresh(project) }
  func unfoldBoard(_ project: Project, row: String) async { await board.unfold(row, in: project) }
  func reviewBoard(_ project: Project) {
    guard busy == nil else { return }
    board.review(project)
  }
  func reviewWhole(_ project: Project, keep: Board.Keep? = nil) {
    guard busy == nil else { return }
    board.reviewWhole(project, keep: keep)
  }
  /// The run is the app's busy state, as any cleanup: a check, a quiet refresh and another
  /// cleanup wait for it.
  func confirmBoard() {
    guard let shown = board.sheet, board.canConfirm(shown) else { return }
    operation("Разбор проекта", mayCancel: false) { await self.board.confirm() }
  }
  func restoreHistory(_ project: Project) { board.restoreHistory(project) }
  /// What a run did enters the journal like any cleanup, the Git store's steps included. What
  /// left drops out of the lists, and a quiet check always follows: also a run that ended
  /// without a receipt may have taken something.
  func recordPlan(_ done: TrimReceipt?) {
    freshness.moves += 1
    refreshSoon()
    Task { await soundings.take() }
    guard let done else { return }
    var records: [CleanupRecord] = []
    for move in done.moved {
      leave(move.source)
      records.append(record(move.source, effect: "В Корзину"))
    }
    for gone in done.removed {
      guard let place = gone.path ?? gone.name else { continue }
      if gone.path != nil { leave(place) }
      let docker = ["container", "volume", "image", "network", "docker"].contains(gone.kind ?? "")
      let effect =
        docker
        ? "Docker удалил объект" : gone.kind == "worktree" ? "Git убрал рабочую копию" : "Убрано"
      records.append(record(place, effect: effect))
    }
    let store = ((done.root ?? "") as NSString).appendingPathComponent(".git")
    if done.history?.compact != nil { records.append(record(store, effect: "История упакована")) }
    if done.history?.shallow != nil { records.append(record(store, effect: "История обрезана")) }
    guard !records.isEmpty else { return }
    history += records
    if !done.moved.isEmpty {
      receipt = Outcome(moved: (receipt?.moved ?? []) + done.moved, stopped: nil)
    }
    try? persist(try JSONEncoder.wire.encode(history), name: "last-cleanup.json")
    try? persist(try JSONEncoder.wire.encode(receipt), name: "last-move.json")
  }
  private func record(_ place: String, effect: String) -> CleanupRecord {
    CleanupRecord(
      id: place, name: (place as NSString).lastPathComponent,
      detail: (place as NSString).abbreviatingWithTildeInPath, effect: effect)
  }
  /// A path that left: it and every finding at or under it.
  private func leave(_ path: String) {
    finished.insert(path)
    for item in report?.findings ?? [] {
      guard let at = item.path, at == path || at.hasPrefix(path + "/") else { continue }
      if at == path { freed += item.bytes ?? 0 }
      finished.insert(item.id)
    }
  }
}
