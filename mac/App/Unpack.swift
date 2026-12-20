import AppKit
import UniformTypeIdentifiers

/// «Развернуть из файла…»: an export file read without its password, then unfolded into a new
/// or empty folder the owner chooses, with the password he types. Volumes go into Docker
/// volumes of the same name when ticked. The password leaves the app only as the engine's first
/// line of input, and the field is emptied as the run starts.
@MainActor
final class Unpack: ObservableObject, Identifiable {
  enum Phase: Equatable { case form, running, done, stopped }
  /// What the engine runner says when the engine ended without a word of its own.
  nonisolated static let silent = "Операция прервана."

  let id = UUID()
  let file: String
  @Published private(set) var manifest: ExportManifest?
  @Published private(set) var reading = true
  /// Why the file could not be read: it is not an export, or of a format this app does not know.
  @Published private(set) var said: String?
  @Published private(set) var target: String?
  @Published var password = ""
  /// The volumes to unfold, each into the Docker volume of its own name.
  @Published var volumes: Set<String> = []
  @Published private(set) var phase = Phase.form
  @Published private(set) var step: VaultStep?
  @Published private(set) var stopping = false
  /// The engine's refusal, word for word: a wrong password is its one sentence.
  @Published private(set) var failure: String?
  /// What became of the destination after a stop: the engine's words when it gave them, and
  /// what the disk shows.
  @Published private(set) var words: [String] = []
  @Published private(set) var receipt: Unpacked?
  var reveal: ([String]) -> Void = { paths in
    NSWorkspace.shared.activateFileViewerSelecting(paths.map { URL(fileURLWithPath: $0) })
  }
  private let run: ([String]) async throws -> Data
  private let stream: Engine.Stream
  private var work: Task<Void, Never>?
  /// The journal this run enters as it starts and leaves once its end is seen.
  weak var journal: Archive?
  private var line: CleanupRecord?

  init(file: String, run: @escaping ([String]) async throws -> Data, stream: @escaping Engine.Stream)
  {
    self.file = file
    self.run = run
    self.stream = stream
  }

  /// The manifest, without the password. No destination is taken from it: the file may come
  /// from anyone, and the owner chooses where it unfolds.
  func read() async {
    reading = true
    defer { reading = false }
    do {
      let data = try await run(["vault", "import", "--file", file, "--list"])
      manifest = try JSONDecoder.wire.decode(ExportManifest.self, from: data)
    } catch {
      said = error.localizedDescription
    }
  }
  func choose(_ path: String) { target = path }
  func toggle(_ volume: String) { volumes.formSymmetricDifference([volume]) }

  /// Why the folder cannot take the project, in one line: the engine's own rules.
  var place: String? {
    guard let target else { return "Выберите папку, куда развернуть проект." }
    let shown = (target as NSString).abbreviatingWithTildeInPath
    let parent = (target as NSString).deletingLastPathComponent
    guard Self.exists(parent) else {
      return "Папка " + (parent as NSString).abbreviatingWithTildeInPath
        + " не найдена: проект разворачивается в папку внутри существующей."
    }
    guard RestoreSheet.free(target) else {
      return "Папка " + shown
        + " не пуста. Выгрузка разворачивается только в новую или пустую папку."
    }
    return nil
  }
  var ready: Bool {
    phase == .form && manifest != nil && place == nil && !password.isEmpty
  }

  func start() {
    guard ready, let target else { return }
    let typed = Data((password + "\n").utf8)
    password = ""
    var args = ["vault", "import", "--file", file, "--to", target]
    for volume in volumes.sorted() { args += ["--volume", volume + "=" + volume] }
    (phase, failure, step, stopping, receipt, words) = (.running, nil, nil, false, nil, [])
    line = Archive.unseen(
      "Разворот файла " + Archive.name(file), to: target, began: "начат")
    unseen()
    let stream = stream
    work = Task {
      do {
        let data = try await stream(args, typed) { [weak self] line in
          guard let step = try? JSONDecoder.wire.decode(VaultStep.self, from: line) else { return }
          Task { @MainActor in if self?.phase == .running { self?.step = step } }
        }
        finish(.success(data))
      } catch { finish(.failure(error)) }
    }
  }
  func stop() {
    guard phase == .running, !stopping else { return }
    stopping = true
    work?.cancel()
  }
  /// The run's line in the journal of the last cleanup, there while its end is not seen.
  func unseen() {
    if let line { journal?.remember(line) }
  }
  /// A receipt is the project back. Otherwise the engine's own sentence says what it said, and
  /// the disk says what became of the destination, whatever was said: the project takes its
  /// place before the volumes are filled, and may have done so before the run ended.
  private func finish(_ result: Result<Data, Error>) {
    work = nil
    step = nil
    if let line { journal?.forget(line) }
    line = nil
    switch result {
    case .success(let data):
      if let done = try? JSONDecoder.wire.decode(Unpacked.self, from: data) {
        receipt = done
        phase = .done
      } else {
        phase = .form
        failure = (["Движок закончил без квитанции."] + destination(nil)).joined(separator: " ")
      }
    case .failure(let error) where stopping:
      words = destination(Self.spoken(error))
      phase = .stopped
    case .failure(let error):
      phase = .form
      let said = Self.spoken(error)
      let silence = said == nil ? ["Движок закончил, ничего не сказав."] : []
      failure = (silence + destination(said)).joined(separator: " ")
    }
    stopping = false
  }
  /// The engine's own sentence, when it gave one: not the runner's word for its silence, nor
  /// the runtime's when a stop came before the engine started.
  private static func spoken(_ error: Error) -> String? {
    if error is CancellationError { return nil }
    let said = error.localizedDescription.trimmingCharacters(in: .whitespacesAndNewlines)
    return said.isEmpty || said == silent ? nil : said
  }
  /// The engine's sentence, if any, and what the disk shows of the destination: the project in
  /// place whatever was said, or, when nothing was said, the folder untouched.
  private func destination(_ said: String?) -> [String] {
    let lines = said.map { [$0] } ?? []
    guard let target else { return lines }
    let shown = (target as NSString).abbreviatingWithTildeInPath
    if !RestoreSheet.free(target) {
      return lines + ["В папке \(shown) уже лежит проект: он успел встать на место."]
    }
    return lines.isEmpty ? ["Папка \(shown) не тронута."] : lines
  }
  /// How the run ended: the project back with its figures, or a stop with what became of the
  /// destination.
  var outcome: Archive.Outcome? {
    if phase == .stopped {
      return Archive.Outcome(failed: true, title: "Разворот остановлен.", lines: words)
    }
    guard let receipt else { return nil }
    var title = "Проект развёрнут"
    if let files = receipt.files {
      title += ": " + files.formatted(.number.locale(Wording.locale)) + " "
        + numberWord(Int(files), "файл", "файла", "файлов")
    }
    if let bytes = receipt.bytes {
      title += (receipt.files == nil ? ": " : " · ") + Wording.size(bytes)
    }
    var lines = [(receipt.restored as NSString).abbreviatingWithTildeInPath]
    if !receipt.volumes.isEmpty {
      lines.append("Тома Docker заполнены: " + receipt.volumes.joined(separator: ", ") + ".")
    }
    return Archive.Outcome(failed: false, title: title + ".", lines: lines + receipt.warnings)
  }
  /// «Показать в Finder»: the project folder as it came back.
  func show() {
    guard let receipt else { return }
    reveal([receipt.restored])
  }

  nonisolated static func exists(_ folder: String) -> Bool {
    var directory: ObjCBool = false
    return FileManager.default.fileExists(atPath: folder, isDirectory: &directory)
      && directory.boolValue
  }
}

extension Archive {
  /// The app quits while an export or an import is at work: the engine is asked to stop, and
  /// `then` runs once it ended, or once `within` has passed. A run still at work then keeps
  /// its line in the journal, which the next launch shows. False when none is at work.
  func stopRun(within: Duration = .seconds(20), then: @escaping () -> Void) -> Bool {
    let run: (stop: () -> Void, ended: () -> Bool, unseen: () -> Void)
    switch sheet {
    case .export(let export) where export.phase == .running:
      run = (export.stop, { export.phase != .running }, export.unseen)
    case .unpack(let unpack) where unpack.phase == .running:
      run = (unpack.stop, { unpack.phase != .running }, unpack.unseen)
    default: return false
    }
    run.stop()
    Task {
      let deadline = ContinuousClock.now + within
      while !run.ended(), ContinuousClock.now < deadline {
        try? await Task.sleep(for: .milliseconds(50))
      }
      if !run.ended() { run.unseen() }
      then()
    }
    return true
  }
  /// «Развернуть из файла…» on the archive page: an export comes back without the archive,
  /// since it is a repository of its own.
  func unpackFile() {
    let message = "Файл .qtclean.tar, сделанный командой «Выгрузить…». Пароль спросится потом."
    if let file = NSOpenPanel.exportFile(message) { unpack(file) }
  }
  /// The file's own description first, before any password.
  func unpack(_ file: String) {
    guard sheet == nil else { return }
    let unpack = Unpack(file: file, run: run, stream: stream)
    unpack.journal = self
    sheet = .unpack(unpack)
    Task { await unpack.read() }
  }
}

extension NSOpenPanel {
  /// The system's panel for one export file, `.qtclean.tar`.
  static func exportFile(_ message: String) -> String? {
    let panel = NSOpenPanel()
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.allowsMultipleSelection = false
    panel.allowedContentTypes = [UTType(filenameExtension: "tar") ?? .data]
    panel.prompt = "Выбрать"
    panel.message = message
    return panel.runModal() == .OK ? panel.url?.path : nil
  }
  /// The system's panel for one folder, where a new one can be made.
  static func folder(_ prompt: String, message: String) -> String? {
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.canCreateDirectories = true
    panel.prompt = prompt
    panel.message = message
    return panel.runModal() == .OK ? panel.url?.path : nil
  }
}
