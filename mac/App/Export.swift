import AppKit

/// What `vault export` printed: the file and the note beside it, its size, what was saved and
/// its SHA-256.
struct Exported: Decodable {
  struct Part: Decodable {
    var id, kind, name: String?
  }
  let file, note: String
  /// The size of the file, and what was saved before deduplication and compression.
  let bytes, saved: Int64
  let sha256: String
  /// The project folder first, then one per Docker volume.
  @Lenient var snapshots: [Part]
  @Lenient var warnings: [String]
}

/// «Выгрузить…»: one project packed into one file under a password the owner types, with a
/// note beside it. The engine does the work; this keeps the form, the run and its receipt. The
/// password leaves the app only as the first line of the engine's input, and the fields are
/// emptied as the run starts.
@MainActor
final class Export: ObservableObject, Identifiable {
  /// A folder that «Без сборок и зависимостей» leaves out.
  struct Left: Equatable {
    let path: String
    var bytes: Int64?
  }
  /// A Docker volume of the project. One that cannot be read now says why and has no tick.
  struct Volume: Equatable, Identifiable {
    let name: String
    var bytes: Int64?
    var reason: String?
    var id: String { name }
  }
  enum Phase: Equatable { case form, running, done, stopped }
  /// The engine's own limits for a password typed by hand.
  static let shortest = ArchiveDraft.shortest
  static let longest = 1024
  static let stopped =
    "Выгрузка остановлена. Движок убрал всё, что успел записать: ни файла, ни заметки нет."
  /// Without the engine's plan nobody knows what a build brings back: nothing is left out.
  static let blind = "Не удалось узнать, что вернёт сборка: выгружается всё."

  let id = UUID()
  let project: Project
  /// The engine is asked what goes in: the folder's size, what a build brings back, the volumes.
  @Published private(set) var reading = true
  /// Why the engine could not say what goes in: then nothing is left out, and the report's
  /// volumes are listed without a tick.
  @Published private(set) var said: String?
  @Published private(set) var bytes: Int64?
  @Published private(set) var left: [Left] = []
  @Published private(set) var volumes: [Volume] = []
  /// The project's containers at work, as the plan names them for stopping before a snapshot.
  @Published private(set) var running: [String] = []
  @Published var lean = true
  @Published var skipped: Set<String> = []
  @Published private(set) var folder: String
  @Published private(set) var free: Int64?
  @Published var password = ""
  @Published var again = ""
  @Published private(set) var phase = Phase.form
  @Published private(set) var step: VaultStep?
  @Published private(set) var stopping = false
  /// The engine's refusal, word for word. The form stays as it was, but for the password.
  @Published private(set) var failure: String?
  @Published private(set) var receipt: Exported?
  @Published private(set) var copied = false
  /// The free bytes of the volume that holds a folder. A contract gives its own.
  var room: (String) -> Int64? = Export.room
  /// The clipboard and Finder. A contract records what they were given instead.
  var copy: (String) -> Void = { text in
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
  }
  var reveal: ([String]) -> Void = { paths in
    NSWorkspace.shared.activateFileViewerSelecting(paths.map { URL(fileURLWithPath: $0) })
  }
  /// Makes the folder when it is not there yet, as the default one may not be.
  var make: (String) throws -> Void = Export.makeFolder
  private weak var store: Store?
  /// The owner chose the folder himself: the default no longer replaces it.
  private var picked = false
  private var work: Task<Void, Never>?
  /// The folders this run made for the file, the deepest first: they go again, while empty,
  /// when no file came of it.
  private var made: [String] = []
  /// The run's line in the journal of the last cleanup, there while its end is not seen.
  private var line: CleanupRecord?

  init(project: Project, store: Store) {
    self.project = project
    self.store = store
    folder = NSHomeDirectory() + "/Documents/QtClean/Выгрузки"
    bytes = store.board.desks[project.id]?.survey?.bytes
    free = room(folder)
  }

  /// The default folder from the records settings, and what goes in from the engine's plan of
  /// the whole project: the plan with a snapshot names the folders a build brings back and the
  /// project's volumes, as an export that may stand in for the snapshot must hold them.
  func read() async {
    guard let store else { return }
    reading = true
    defer { reading = false }
    let config = ["--config", store.folder.path]
    struct Probe: Decodable { let folder: String }
    if let data = try? await store.run(["record", "--probe"] + config),
      let probe = try? JSONDecoder.wire.decode(Probe.self, from: data), !picked
    {
      choose((probe.folder as NSString).appendingPathComponent("Выгрузки"), picked: false)
    }
    do {
      let scope = try store.scopeArgs(project) + config + Board.Keep.archive.arguments
      let data = try await store.run(["whole-plan"] + scope)
      take(try JSONDecoder.wire.decode(TrimPlan.self, from: data))
    } catch {
      said = error.localizedDescription
      // A folder the report counts as a build may be one Git keeps, such as a committed
      // vendor/: only the engine's plan tells, so without it everything goes in.
      left = []
      lean = false
      let reason = "Docker не опрошен: том сейчас не прочитать."
      volumes = store.archiveVolumes(project).map {
        Volume(name: $0.title, bytes: $0.bytes, reason: reason)
      }
    }
  }
  private func take(_ plan: TrimPlan) {
    bytes = plan.bytes ?? bytes
    left = (plan.archive?.excluded ?? []).map { Left(path: $0.path, bytes: $0.bytes) }
    let steps = plan.steps.filter { $0.kind == "volume" }
    var found = (plan.archive?.volumes ?? []).map { name in
      Volume(name: name, bytes: steps.first { $0.name == name }?.bytes)
    }
    // The plan stops a container at work before its snapshot, and says so in the step.
    running = plan.steps.filter {
      $0.kind == "container" && $0.effect?.hasPrefix("Остановить") == true
    }.compactMap(\.name)
    for stay in plan.stays where stay.kind == "volume" {
      guard let name = stay.name, !found.contains(where: { $0.name == name }) else { continue }
      found.append(Volume(name: name, reason: stay.reason))
    }
    // Docker did not answer: the volumes the report links to the project cannot be read now.
    let silent =
      plan.stays.contains { $0.kind == "docker" }
      || plan.blockers.contains { $0.reason?.hasPrefix("Docker не запущен") == true }
    if silent, let store {
      let known = Set(found.map(\.name))
      for volume in store.archiveVolumes(project) where !known.contains(volume.title) {
        let reason = "Docker не запущен: том сейчас не прочитать."
        found.append(Volume(name: volume.title, bytes: volume.bytes, reason: reason))
      }
    }
    volumes = found
  }

  /// The folder the file and its note go to.
  func choose(_ path: String, picked: Bool = true) {
    folder = path
    self.picked = self.picked || picked
    free = room(path)
  }
  func toggle(_ volume: String) { skipped.formSymmetricDifference([volume]) }
  /// The volumes that go in: those Docker can read and the owner left ticked.
  var chosen: [Volume] { volumes.filter { $0.reason == nil && !skipped.contains($0.name) } }
  /// What is saved: the folder without what a build brings back when that is left out, and
  /// the ticked volumes. Unknown while the folder's size is.
  var saved: Int64? {
    guard let bytes else { return nil }
    let out = lean ? left.compactMap(\.bytes).reduce(0, +) : 0
    return max(0, bytes - out) + chosen.compactMap(\.bytes).reduce(0, +)
  }
  /// The engine keeps a repository and then the file: about twice what is saved.
  var need: Int64? { saved.map { $0 * 2 } }
  /// A container at work while ticked volumes are read: such an export does not stand in for a
  /// snapshot. The plan does not say which container uses which volume, so none is named.
  var hot: String? {
    guard !running.isEmpty, !chosen.isEmpty else { return nil }
    let who = running.count == 1 ? "Контейнер проекта работает" : "Контейнеры проекта работают"
    let what = chosen.count == 1 ? "том будет прочитан" : "тома будут прочитаны"
    return who + ": " + what
      + " на ходу, и такая выгрузка не заменит снимок при удалении проекта. Остановите контейнеры, если потом хотите убрать проект."
  }
  /// The folder lies inside the project, so the file would go with it.
  var inside: Bool {
    let (root, there) = (Self.real(project.path), Self.real(folder))
    return there == root || there.hasPrefix(root + "/")
  }
  /// Why the folder cannot take the file, in one line.
  var place: String? {
    if inside {
      return "Папка внутри проекта: файл ушёл бы вместе с ним. Выберите папку вне проекта."
    }
    guard let need, let free, free < need else { return nil }
    return "Не хватает места: нужно около " + Wording.size(need) + ", свободно "
      + Wording.size(free) + ". Недостаёт " + Wording.size(need - free) + "."
  }
  /// Why the password cannot be taken, in one line: the engine's own rules, counted as it
  /// counts, by code point.
  var lock: String? {
    let count = password.unicodeScalars.count
    if count < Self.shortest {
      return "Пароль: не короче \(Self.shortest) символов. Сейчас \(count)."
    }
    if count > Self.longest { return "Пароль: не длиннее \(Self.longest) символов." }
    let control = password.unicodeScalars.contains { $0.properties.generalCategory == .control }
    if control { return "Пароль пишется в одну строку, без управляющих символов." }
    if password != password.trimmingCharacters(in: .whitespacesAndNewlines) {
      return "Пароль без пробелов в начале и в конце."
    }
    return password == again ? nil : "Пароли не совпадают."
  }
  var ready: Bool { phase == .form && !reading && place == nil && lock == nil }

  /// Starts the engine. The password goes as the first line of its input and the fields are
  /// emptied at once: the app keeps it nowhere.
  func start() {
    guard ready, let store else { return }
    let typed = Data((password + "\n").utf8)
    password = ""
    again = ""
    var args = [
      "vault", "export", "--config", store.folder.path, "--project", project.path, "--to", folder,
    ]
    if lean { for path in left.map(\.path) { args += ["--exclude", path] } }
    for volume in chosen { args += ["--volume", volume.name] }
    (phase, failure, step, stopping, receipt, copied) = (.running, nil, nil, false, nil, false)
    made = Self.missing(folder)
    line = Archive.unseen(
      "Выгрузка проекта " + project.name, to: folder, began: "начата")
    unseen()
    let (stream, to, make) = (store.board.stream, folder, make)
    work = Task {
      do {
        try make(to)
        let data = try await stream(args, typed) { [weak self] line in
          guard let step = try? JSONDecoder.wire.decode(VaultStep.self, from: line) else { return }
          Task { @MainActor in if self?.phase == .running { self?.step = step } }
        }
        finish(.success(data))
      } catch { finish(.failure(error)) }
    }
  }
  /// «Остановить»: the engine ends and removes what it wrote.
  func stop() {
    guard phase == .running, !stopping else { return }
    stopping = true
    work?.cancel()
  }
  /// A receipt is the file, also when a stop came too late to matter; an end without one that
  /// the engine called a success may have left the file too. Otherwise a stop claims nothing,
  /// and a refusal returns to the form. Without a receipt the folders made for the file go
  /// again, as far as they are empty.
  private func finish(_ result: Result<Data, Error>) {
    work = nil
    step = nil
    if let line { store?.archive.forget(line) }
    line = nil
    if case .success(let data) = result,
      let done = try? JSONDecoder.wire.decode(Exported.self, from: data)
    {
      (made, receipt, phase, stopping) = ([], done, .done, false)
      note(done)
      return
    }
    unmake()
    switch result {
    case .success:
      phase = .form
      failure = "Движок закончил без квитанции. Загляните в папку " + folder + "."
    case .failure where stopping:
      phase = .stopped
    case .failure(let error):
      phase = .form
      failure = error.localizedDescription
    }
    stopping = false
  }
  /// The folders this run made go again, the deepest first. Only an empty folder can go: the
  /// system's `rmdir` leaves one with anything in it.
  private func unmake() {
    for path in made { _ = Darwin.rmdir(path) }
    made = []
  }
  /// The export enters the journal and settles the project.
  private func note(_ done: Exported) {
    guard let store else { return }
    store.history.append(
      CleanupRecord(
        id: done.file, name: Archive.name(done.file),
        detail: (done.file as NSString).abbreviatingWithTildeInPath,
        effect: "Выгрузка проекта " + project.name))
    try? store.persist(try JSONEncoder.wire.encode(store.history), name: "last-cleanup.json")
    store.settled.exported(project.id, survey: store.board.desks[project.id]?.survey)
  }

  /// The run's line in the journal of the last cleanup, there while its end is not seen.
  func unseen() {
    if let line { store?.archive.remember(line) }
  }
  /// The SHA-256 onto the clipboard.
  func copySHA() {
    guard let receipt else { return }
    copy(receipt.sha256)
    copied = true
  }
  /// «Показать в Finder»: the file and its note, both selected.
  func show() {
    guard let receipt else { return }
    reveal([receipt.file, receipt.note])
  }
  /// «Убрать проект с этого Mac…»: once this sheet is gone, the whole-project sheet opens with
  /// this file standing in for the snapshot.
  func leave() {
    guard let receipt, let store else { return }
    let (project, file) = (project, receipt.file)
    // A turn later, so that this sheet is wholly gone before the board's opens.
    store.archive.handoff = { [weak store] in
      Task { @MainActor in store?.reviewWhole(project, keep: .export(file)) }
    }
    store.archive.sheet = nil
  }
}

extension Store {
  /// «Выгрузить…» on the board and in the project's menu.
  func exportProject(_ project: Project) {
    guard boardIdle, archive.sheet == nil else { return }
    let export = Export(project: project, store: self)
    archive.sheet = .export(export)
    Task { await export.read() }
  }
}
