import Foundation

/// The plan on screen: of what is ticked on a board, or of the whole project. The sheet takes a
/// plan, so both read the same; one confirmation runs exactly the plan it showed. Every question
/// takes the scope of the moment from the store.
extension Board {
  struct Sheet: Identifiable {
    enum Kind: Equatable { case trim, whole }
    /// Each sheet is its own: a run writes only into the sheet that started it.
    let id = UUID()
    let kind: Kind
    let project: Project
    var snapshot: Bool
    /// What the shown plan was asked for: the run sends the same.
    var asked: Choice?
    /// What stands in for the whole project once it is gone, and the choice the shown plan was
    /// asked with. `chosen` once the owner picked it himself, or came from a finished export.
    var keep: Keep?
    var keptAsked: Keep?
    var chosen = false
    /// The export file this sheet knows: from a finished export or picked by the owner.
    var file: String?
    /// The archive is set up, as the last plan said, or the survey before the first one;
    /// `nil` while neither has said. Until then nothing is chosen for the owner.
    var configured: Bool?
    var plan: TrimPlan?
    var asking = false
    /// The engine's refusal, word for word, or what became of a run.
    var failure: String?
    /// The run this sheet started.
    var run: UUID?
    var receipt: TrimReceipt?
    var pass = 0
    /// The engine said the survey is out of date: it is read again before the next plan.
    var stale: Bool { failure?.hasPrefix("Разбор устарел") == true }
  }

  /// A plan with something to cut, nothing in its way, its token, and no run going.
  func canConfirm(_ sheet: Sheet) -> Bool {
    // The whole project goes only under a choice on screen, the one its plan was asked with.
    guard running == nil, let plan = sheet.plan, !sheet.asking, sheet.failure == nil,
      sheet.receipt == nil, sheet.keptAsked == sheet.keep,
      (sheet.kind == .whole) == (sheet.keep != nil)
    else { return false }
    return plan.token != nil && plan.blockers.isEmpty && !plan.cuts.isEmpty
  }
  /// «Убрать выбранное»: the plan of what is ticked. The snapshot is on when the archive is set.
  func review(_ project: Project) {
    guard sheet == nil, running == nil, desks[project.id]?.cut.isEmpty == false else { return }
    let snapshot = desks[project.id]?.survey?.archive?.configured == true
    sheet = Sheet(kind: .trim, project: project, snapshot: snapshot)
    ask()
  }
  /// «Убрать целиком…»: the engine's plan for the whole project with what stands in for it: a
  /// snapshot when the archive is set up, nothing otherwise, or the export the owner just made.
  /// While nobody knows whether the archive is set up, nothing is chosen until a plan says.
  func reviewWhole(_ project: Project, keep: Keep? = nil) {
    guard sheet == nil, running == nil else { return }
    let configured = desks[project.id]?.survey?.archive?.configured
    var shown = Sheet(kind: .whole, project: project, snapshot: true)
    shown.configured = configured
    shown.keep = keep ?? configured.map { $0 ? .archive : .nothing }
    shown.chosen = keep != nil
    if case .export(let file) = keep { shown.file = file }
    sheet = shown
    ask()
  }
  func setSnapshot(_ on: Bool) {
    guard sheet?.kind == .trim, running == nil, sheet?.receipt == nil else { return }
    sheet?.snapshot = on
    ask()
  }
  /// «Запросить план заново». When the engine said the survey is out of date, the board is
  /// read again first.
  func askAgain() async {
    guard let shown = sheet else { return }
    if shown.stale { await refresh(shown.project)?.value }
    ask()
  }
  /// Asks the plan again, for the choice as it stands now.
  func ask() {
    guard var shown = sheet, running == nil, shown.receipt == nil else { return }
    let project = shown.project
    let choice = shown.kind == .trim ? self.choice(project.id, snapshot: shown.snapshot) : nil
    // A plan names its choice even before one is made: the engine's own default, the snapshot,
    // asked only to learn whether the archive is set up.
    let keep = shown.kind == .whole ? shown.keep ?? .archive : nil
    shown.pass += 1
    shown.asking = true
    shown.failure = nil
    shown.plan = nil
    sheet = shown
    let (pass, id) = (shown.pass, shown.id)
    guard let scope = scope?(project).map({ $0 + config }) else {
      sheet?.asking = false
      sheet?.failure = "Сначала запустите проверку."
      return
    }
    let trim = shown.kind == .trim
    Task {
      var plan: TrimPlan?
      var failure: String?
      do {
        let data =
          trim
          ? try await stream(["trim-plan"] + scope, try Choice.wire(choice)) { _ in }
          : try await run(["whole-plan"] + scope + (keep?.arguments ?? []))
        plan = try JSONDecoder.wire.decode(TrimPlan.self, from: data)
        if let keep, let made = plan?.keep, made != keep.word {
          plan = nil
          failure =
            "Движок составил план для другого способа сохранить проект. Запросите план заново."
        }
      } catch { failure = error.localizedDescription }
      guard sheet?.id == id, sheet?.pass == pass else { return }
      sheet?.plan = plan
      sheet?.asked = trim ? choice : nil
      sheet?.keptAsked = keep
      sheet?.failure = failure
      sheet?.asking = false
      if let plan, !trim { follow(plan) }
    }
  }
  func close() {
    guard running == nil || running?.sheet != sheet?.id else { return }
    sheet = nil
  }
}

extension Choice {
  /// The same choice is the same line of input, so the plan and its run read alike.
  static func wire(_ choice: Choice?) throws -> Data {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    return try encoder.encode(choice)
  }
}
