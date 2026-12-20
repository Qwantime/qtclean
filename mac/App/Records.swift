import AppKit
import Foundation

/// The records of projects that QtArchitect writes, «Записки»: whether the program is found,
/// the records kept, and the one being made in the sheet. The engine runs QtArchitect; this
/// keeps what the owner sees and asks the engine, injected as for the archive.
@MainActor
final class Records: ObservableObject {
  /// The sheet «Записка о проекте …»: the form, the run with its steps, then its outcome.
  struct Sheet: Identifiable {
    enum Phase: Equatable {
      /// «Только запись» reads the survey anew before it judges the record there is.
      case checking
      case form
      case running
      /// Written now, or, for «Только запись», a record that is current.
      case done(RecordResult, kept: Bool)
      case failed(String)
      case stopped
    }
    let id = UUID()
    let project: Project
    /// «Только запись»: once a whole record is there, removing the project is offered.
    let outcome: Bool
    var sessions: Bool
    /// Who makes the record, captured when the sheet opened: what is shown is what is sent.
    let provider: AgentProvider
    var model, effort: String
    /// Why «Только запись» makes a new record rather than taking the one there is.
    var note: String?
    var phase = Phase.form
    /// The steps passed, the model's calls to its tools, and how long it has waited.
    var steps: [String] = []
    var tools = 0
    var waited: String?
    var began: Date?
    var ended: Date?
    /// A run failed or was stopped: the button runs it again.
    var retries: Bool {
      switch phase {
      case .failed, .stopped: true
      default: false
      }
    }
    /// A whole record of «Только запись»: removing the project is the next step. It is whole
    /// only when it says so; one made now must also be of the project as it is, not a cached
    /// answer, and of this sheet's project. After a partial one nothing is offered: the owner
    /// reads what was dropped first.
    var offersRemoval: Bool {
      guard outcome, case .done(let result, let kept) = phase, result.partial == false else {
        return false
      }
      let name = ((result.file ?? "") as NSString).lastPathComponent
      return kept || (result.cached == false && name.hasPrefix(project.name + "-"))
    }
  }
  /// The record's own model and effort, kept apart from the agent's.
  static let modelKey = "recordModel"
  static let effortKey = "recordEffort"
  @Published private(set) var probe: RecordProbe?
  @Published private(set) var probeFailure: String?
  @Published private(set) var listing: RecordListing?
  @Published private(set) var listFailure: String?
  @Published var sheet: Sheet?
  /// What the pickers of the sheet show, and what a run sends.
  @Published var model: String {
    didSet { UserDefaults.standard.set(model, forKey: Self.modelKey) }
  }
  @Published var effort: String {
    didSet { UserDefaults.standard.set(effort, forKey: Self.effortKey) }
  }
  /// What opens once the sheet is gone, such as the whole-project sheet.
  var handoff: (() -> Void)?
  let folder: URL
  private let run: ([String]) async throws -> Data
  private let stream: Engine.Stream
  /// The scope of a project and of the inventory as the store has them now, and whether the
  /// board reads the project's survey anew: then the logs line is hidden and a run waits.
  var scope: ((Project) -> [String]?)?
  var reading: ((Project) -> Bool)?
  var survey: ((Project) -> Survey?)?
  var inventory: (() -> [String]?)?
  /// Told of a record written: the store settles the project and reads its board again.
  var written: ((Project) -> Void)?
  private var work: Task<Void, Never>?
  private var stopping = false

  init(folder: URL, run: @escaping ([String]) async throws -> Data, stream: @escaping Engine.Stream)
  {
    self.folder = folder
    self.run = run
    self.stream = stream
    let defaults = UserDefaults.standard
    model = defaults.string(forKey: Self.modelKey) ?? "sonnet"
    effort = defaults.string(forKey: Self.effortKey) ?? "medium"
  }
  private var config: [String] { ["--config", folder.path] }
  /// Where records go, as the probe or the list names it.
  var shelf: String? {
    listing?.folder ?? probe?.folder.map { ($0 as NSString).appendingPathComponent("Записки") }
  }

  /// Whether QtArchitect is found, and the folder of records and exports.
  func look() async { await save([]) }
  /// «Выбрать…» and «Выбрать программу…»: the choice goes into the settings through the
  /// engine, which refuses a path it cannot use in one sentence and then saves nothing.
  func choose(folder path: String) async { await save(["--folder", path]) }
  func choose(program path: String) async {
    // A path typed into the panel or dropped onto it gets past its filter: the name is checked
    // again before the engine is asked anything.
    guard (path as NSString).lastPathComponent == "qt-architect" else {
      probeFailure = "Это не QtArchitect: программа должна называться qt-architect."
      return
    }
    await save(["--program", path])
  }
  private func save(_ choice: [String]) async {
    do {
      probe = try JSONDecoder.wire.decode(
        RecordProbe.self, from: try await run(["record", "--probe"] + config + choice))
      probeFailure = nil
    } catch { probeFailure = RecordWords.line(error.localizedDescription) }
  }
  /// The records kept, with whether each project is still in the inventory.
  func list() async {
    do {
      listing = try JSONDecoder.wire.decode(
        RecordListing.self, from: try await run(["records"] + config + (inventory?() ?? [])))
      listFailure = nil
    } catch { listFailure = RecordWords.line(error.localizedDescription) }
  }

  /// «Записка…», or «Только запись», which first reads the survey anew and shows a current
  /// record rather than making another. The provider is the agent's of this moment.
  func open(_ project: Project, survey: Survey?, outcome: Bool) {
    guard sheet == nil else { return }
    let provider = AgentClient.provider
    let models = Self.models(provider)
    var next = Sheet(
      project: project, outcome: outcome, sessions: (survey?.logs?.count ?? 0) > 0,
      provider: provider, model: models.contains(model) ? model : models[0], effort: effort)
    if outcome { next.phase = .checking }
    sheet = next
    Task { await look() }
  }
  /// The survey read for «Только запись» answered, or `nil` when it failed: the judgement is
  /// made on that answer only, and without one a new record is made.
  func checked(_ survey: Survey?, for id: UUID) {
    guard sheet?.id == id, sheet?.phase == .checking else { return }
    guard let survey else {
      sheet?.phase = .form
      sheet?.note = "Проект не удалось прочитать заново, поэтому записка составляется заново."
      return
    }
    let judged = Self.judge(survey, fresh: true)
    sheet?.sessions = (survey.logs?.count ?? 0) > 0
    sheet?.note = judged.note
    sheet?.phase = judged.current.map { .done($0, kept: true) } ?? .form
  }
  /// The pickers: the sheet sends what they show, and the choice is kept for the next record.
  func pick(model: String? = nil, effort: String? = nil) {
    if let model {
      sheet?.model = model
      self.model = model
    }
    if let effort {
      sheet?.effort = effort
      self.effort = effort
    }
  }
  /// Whether the project's record is current: the project is a Git repository of its own, its
  /// last commit is known and not later than the record, nothing is changed or untracked, the
  /// survey was read after the board last changed, and the record's disk answered. In every
  /// other case «Только запись» makes a new one, and says why when it can.
  static func judge(_ survey: Survey?, fresh: Bool) -> (current: RecordResult?, note: String?) {
    guard let record = survey?.record else { return (nil, nil) }
    if record.unknown == true { return (nil, "Записка есть, но её диск не отвечает.") }
    let git = survey?.git
    guard git?.repository == true, git?.enclosing == nil else {
      return (
        nil,
        "Проект не под Git: изменился ли он после записки, узнать нельзя, поэтому записка составляется заново."
      )
    }
    guard fresh, let at = record.at, let file = record.file, let commit = git?.lastCommitAt,
      commit <= at, git?.changed == 0, git?.untracked == 0
    else { return (nil, nil) }
    return (RecordResult(file: file, title: record.title, partial: record.partial), nil)
  }
  func setSessions(_ on: Bool) {
    guard sheet?.phase == .form else { return }
    sheet?.sessions = on
  }
  /// The models a record may be made by, for a provider.
  static func models(_ provider: AgentProvider) -> [String] {
    provider == .claude ? ["fable", "opus", "sonnet", "haiku"] : [AgentProvider.codex.defaultModel]
  }

  /// «Составить»: the engine runs QtArchitect with exactly the provider, model and effort the
  /// sheet shows, the session logs only when their line is on screen and ticked, and for
  /// «Только запись» without QtArchitect's cache. While the survey is read anew it waits.
  func start() {
    guard var shown = sheet, ![.running, .checking].contains(shown.phase),
      reading?(shown.project) != true, let scope = scope?(shown.project)
    else { return }
    let (provider, model, effort) = (shown.provider, shown.model, shown.effort)
    var args = ["record"] + scope + config
    if shown.sessions && logsShown(shown.project) { args.append("--sessions") }
    args += ["--provider", provider.rawValue, "--model", model, "--effort", effort]
    if shown.outcome { args.append("--fresh") }
    shown.phase = .running
    (shown.steps, shown.tools, shown.waited) = ([], 0, nil)
    (shown.began, shown.ended) = (Date(), nil)
    sheet = shown
    stopping = false
    let (id, stream) = (shown.id, self.stream)
    work = Task {
      var phase: Sheet.Phase
      var result: RecordResult?
      do {
        let data = try await stream(args, nil) { [weak self] line in
          guard let step = try? JSONDecoder.wire.decode(RecordStep.self, from: line) else {
            return
          }
          Task { @MainActor in self?.heard(step, in: id) }
        }
        result = try? JSONDecoder.wire.decode(RecordResult.self, from: data)
        phase =
          result?.file != nil
          ? .done(result!, kept: false) : .failed("QtArchitect не назвал файл записки.")
      } catch let refusal as EngineRefusal {
        result = try? JSONDecoder.wire.decode(RecordResult.self, from: refusal.output)
        let words = RecordWords.line(result?.said ?? result?.error?.message)
          ?? RecordWords.line(refusal.localizedDescription) ?? "Записка не составлена."
        // A stop always comes back as `cancelled`, also one that did not come from the sheet.
        phase = stopping || result?.error?.kind == "cancelled" ? .stopped : .failed(words)
      } catch {
        phase = stopping ? .stopped : .failed(RecordWords.line(error.localizedDescription) ?? "")
      }
      finish(id, phase, result, agent: provider.rawValue, model: model, effort: effort)
    }
  }
  /// The logs line is on screen: the survey is not read anew and counts logs for the record.
  func logsShown(_ project: Project) -> Bool {
    reading?(project) != true && (survey?(project)?.logs?.count ?? 0) > 0
  }
  /// «Остановить»: the engine stops QtArchitect, and no record is claimed.
  func stop() {
    guard sheet?.phase == .running else { return }
    stopping = true
    work?.cancel()
  }
  /// The app quits while a record is made: it is stopped as «Остановить» does, and `then` runs
  /// once the engine ended, within twenty seconds. False when none is made.
  func stopRun(then: @escaping () -> Void) -> Bool {
    guard sheet?.phase == .running else { return false }
    stop()
    Task {
      for _ in 0..<400 where sheet?.phase == .running {
        try? await Task.sleep(for: .milliseconds(50))
      }
      then()
    }
    return true
  }
  func close() {
    guard sheet?.phase != .running else { return }
    sheet = nil
  }
  /// «Убрать проект с этого Mac…»: once this sheet is gone, the whole-project sheet opens.
  func leave(_ store: Store) {
    guard let project = sheet?.project, sheet?.offersRemoval == true else { return }
    handoff = { [weak store] in store?.handOver(project) }
    close()
  }
  /// The sheet is gone: what it handed over to opens a turn of the main actor later, as the
  /// export's does, so that its presentation is not dropped with the closing one.
  func dismissed() {
    let next = handoff
    handoff = nil
    Task { @MainActor in next?() }
  }
  /// «Открыть»: a record opens only when it is a regular `.md` file inside the records folder,
  /// or inside the folder of a record the engine still lists from a folder used earlier;
  /// anything else is shown in Finder instead.
  func open(file: String) {
    if opens(file) {
      NSWorkspace.shared.open(URL(fileURLWithPath: file))
    } else {
      reveal(file)
    }
  }
  /// Whether «Открыть» opens the file rather than showing it in Finder.
  func opens(_ file: String) -> Bool {
    let listed = listing?.records.contains { $0.file == file } == true
    let earlier = listed ? (file as NSString).deletingLastPathComponent : nil
    return Self.openable(file, in: shelf) || Self.openable(file, in: earlier)
  }
  static func openable(_ file: String, in shelf: String?) -> Bool {
    guard let shelf else { return false }
    let real = { (path: String) in URL(fileURLWithPath: path).resolvingSymlinksInPath().path }
    let (place, root) = (real(file), real(shelf))
    let regular =
      (try? FileManager.default.attributesOfItem(atPath: place)[.type] as? FileAttributeType)
      == .typeRegular
    return regular && place.hasPrefix(root + "/") && (place as NSString).pathExtension == "md"
  }

  private func heard(_ step: RecordStep, in id: UUID) {
    guard sheet?.id == id, sheet?.phase == .running else { return }
    if step.event == "tool" { sheet?.tools += 1 }
    if step.event == "waiting" { sheet?.waited = step.text }
    let word =
      step.event == "error"
      ? "Ошибка: " + (RecordWords.line(step.text) ?? "без пояснения") : RecordWords.step(step.event)
    if let word, sheet?.steps.last != word { sheet?.steps.append(word) }
  }
  /// The run ended: what it cost goes to the ledger whatever came of it; a record written
  /// settles the project.
  private func finish(
    _ id: UUID, _ phase: Sheet.Phase, _ result: RecordResult?, agent: String, model: String,
    effort: String
  ) {
    let tools = sheet?.id == id ? sheet?.tools ?? 0 : 0
    if let usage = result?.usage {
      UsageLedger.append(
        UsageLedger.line(
          record: usage, agent: agent, model: result?.model ?? model, effort: effort,
          steps: tools),
        to: folder.appendingPathComponent("usage.jsonl"))
    }
    let project = sheet?.id == id ? sheet?.project : nil
    if sheet?.id == id {
      sheet?.phase = phase
      sheet?.ended = Date()
    }
    work = nil
    if case .done = phase, let project { written?(project) }
    Task { await list() }
  }
}
