import SwiftUI

/// What `vault status` says: whether restic and the repository are ready and what it holds.
struct VaultStatus: Decodable, Equatable {
  struct Program: Decodable, Equatable {
    let found: Bool
    var version: String? = nil
  }
  let restic: Program
  let configured: Bool
  var repo, password, compression: String?
  let reachable: Bool
  /// Why the archive cannot be used, in the engine's words.
  var problem: String? = nil
  var snapshots: Int? = nil
  var lastSnapshot: String? = nil
  /// What the data takes on disk, what it is after deduplication, and what the snapshots
  /// would take if each were unfolded on its own.
  var storedBytes, uniqueBytes, logicalBytes: Int64?
}
struct VaultSnapshot: Decodable, Identifiable, Equatable {
  let id, shortId, time, kind: String
  var project, volume, label: String?
  let paths: [String]
  var files, bytes, addedBytes, storedBytes: Int64?
  var isVolume: Bool { kind == "volume" }
  /// The Git history cut from a project: it is nowhere else.
  var isHistory: Bool { kind == "history" }
  var date: Date? { Archive.moment(time) }
  /// What the snapshot is of, as the owner would name it.
  var subject: String {
    let name = project ?? paths.first.map(Archive.name) ?? ""
    if isHistory { return "история Git проекта " + name }
    return isVolume ? "том Docker " + (volume ?? "") : "проект " + name
  }
}
struct VaultBackup: Decodable {
  struct Saved: Decodable {
    let kind, id, shortId: String
    var volume: String? = nil
    let files, bytes, addedBytes, storedBytes: Int64
  }
  let project: String
  let snapshots: [Saved]
  let files, bytes, addedBytes, storedBytes: Int64
  let warnings: [String]
}
/// One line of progress the engine writes while it saves or unfolds.
struct VaultStep: Decodable, Equatable {
  let progress, item: String
  var percent: Double? = nil
  let bytesDone: Int64
  var totalBytes: Int64? = nil
}
/// Where a snapshot is unfolded.
enum VaultPlace: Equatable {
  case original
  case folder(String)
  case volume(String, replace: Bool)
  var arguments: [String] {
    switch self {
    case .original: ["--original"]
    case .folder(let path): ["--target", path]
    case .volume(let name, let replace): ["--volume", name] + (replace ? ["--replace"] : [])
    }
  }
}

/// The built-in archive: restic snapshots of project folders and their Docker volumes. The
/// engine does all the work. This keeps what the pages show and runs one operation at a time.
@MainActor
final class Archive: ObservableObject {
  enum Sheet: Identifiable {
    case setup
    case backup(Project)
    case restore(VaultSnapshot)
    /// A project packed into one file under a password, and such a file unfolded again.
    case export(Export)
    case unpack(Unpack)
    var id: String {
      switch self {
      case .setup: "setup"
      case .backup(let project): "backup/" + project.id
      case .restore(let snapshot): "restore/" + snapshot.id
      case .export(let export): "export/" + export.id.uuidString
      case .unpack(let unpack): "unpack/" + unpack.id.uuidString
      }
    }
  }
  /// The operation that runs now. Without a step its length is unknown.
  struct Job: Equatable {
    let title: String
    var step: VaultStep? = nil
  }
  /// How the last operation ended: its result, or the engine's refusal word for word.
  struct Outcome: Equatable {
    let failed: Bool
    let title: String
    var lines: [String] = []
    /// A folder to show in Finder.
    var place: String? = nil
  }
  @Published private(set) var status: VaultStatus?
  @Published private(set) var snapshots: [VaultSnapshot] = []
  /// Why the status could not be read at all.
  @Published private(set) var failure: String?
  @Published private(set) var loading = false
  @Published private(set) var job: Job?
  @Published var outcome: Outcome?
  @Published var sheet: Sheet?
  /// What the owner asked for as a sheet closed, such as the whole-project sheet after an
  /// export: it opens once this one is gone.
  var handoff: (() -> Void)?
  private var work: Task<Void, Never>?
  private var loaded = false
  let folder: URL
  let run: ([String]) async throws -> Data
  let stream: Engine.Stream

  init(folder: URL, run: @escaping ([String]) async throws -> Data, stream: @escaping Engine.Stream)
  {
    self.folder = folder
    self.run = run
    self.stream = stream
  }
  var configured: Bool { status?.configured == true }
  var usable: Bool { status.map { $0.configured && $0.reachable && $0.restic.found } ?? false }
  private var config: [String] { ["--config", folder.path] }

  /// The status once per launch, and again after anything that changes the archive.
  func load(again: Bool = false) async {
    guard again || !loaded, !loading else { return }
    loading = true
    defer { loading = false }
    do {
      let status = try JSONDecoder.wire.decode(
        VaultStatus.self, from: try await run(["vault", "status"] + config))
      self.status = status
      failure = nil
      loaded = true
      snapshots =
        status.configured && status.reachable
        ? try JSONDecoder.wire.decode(
          [VaultSnapshot].self, from: try await run(["vault", "snapshots"] + config)) : []
    } catch {
      if !Task.isCancelled { failure = error.localizedDescription }
    }
  }
  /// Remembers the repository and creates it if needed. The password goes to the engine as
  /// one line of its input and never as an argument.
  func setup(repo: String, password: String?, compression: String) async throws {
    let args =
      ["vault", "setup"] + config
      + ["--repo", repo, "--password", password == nil ? "none" : "keychain"]
      + ["--compression", compression]
    _ = try await stream(args, password.map { Data(($0 + "\n").utf8) }) { _ in }
    await load(again: true)
  }
  /// Saves the project folder without the named folders, and the named Docker volumes.
  func backup(_ project: Project, excludes: [String], volumes: [String], label: String) {
    var args = ["vault", "backup"] + config + ["--project", project.path]
    for path in excludes { args += ["--exclude", path] }
    for volume in volumes { args += ["--volume", volume] }
    let note = label.trimmingCharacters(in: .whitespacesAndNewlines)
    if !note.isEmpty { args += ["--label", note] }
    operate("В архив: " + project.name, args, stopped: "Архивация остановлена.") { data in
      let saved = try JSONDecoder.wire.decode(VaultBackup.self, from: data)
      let ids = saved.snapshots.map(\.shortId).joined(separator: ", ")
      return Outcome(
        failed: false,
        title: (saved.snapshots.count == 1 ? "Снимок " : "Снимки ") + ids + " сохранены",
        lines: [
          "\(saved.files) "
            + numberWord(Int(saved.files), "файл", "файла", "файлов") + " · "
            + Wording.size(saved.bytes) + ". Архив вырос на " + Wording.size(saved.storedBytes)
            + "."
        ] + saved.warnings)
    }
  }
  func restore(_ snapshot: VaultSnapshot, to place: VaultPlace) {
    let args = ["vault", "restore"] + config + ["--snapshot", snapshot.id] + place.arguments
    operate(
      "Разворачиваем снимок " + snapshot.shortId, args,
      stopped: "Разворот остановлен. В папке назначения могла остаться часть файлов."
    ) { data in
      struct Done: Decodable {
        var target, volume: String?
        var entries, bytes: Int64?
        let verified, replaced: Bool
      }
      let done = try JSONDecoder.wire.decode(Done.self, from: data)
      let size = done.bytes.map { " · " + Wording.size($0) } ?? ""
      if let volume = done.volume {
        return Outcome(
          failed: false, title: "Снимок развёрнут в том " + volume,
          lines: [(done.replaced ? "Прежнее содержимое тома заменено" : "Том заполнен") + size + "."])
      }
      return Outcome(
        failed: false, title: "Снимок развёрнут",
        lines: [
          (done.target.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? "") + size
            + (done.verified ? ". Каждый файл прочитан и сверен со снимком." : ".")
        ], place: done.target)
    }
  }
  func verify(_ snapshot: VaultSnapshot? = nil) {
    let args = ["vault", "verify"] + config + (snapshot.map { ["--snapshot", $0.id] } ?? [])
    operate(
      snapshot.map { "Проверяем снимок " + $0.shortId } ?? "Проверяем хранилище", args,
      stopped: "Проверка остановлена."
    ) { data in
      struct Verified: Decodable {
        struct Listed: Decodable { let files, bytes: Int64 }
        let errors: Int
        var snapshot: Listed? = nil
      }
      let checked = try JSONDecoder.wire.decode(Verified.self, from: data)
      let subject = snapshot.map { "Снимок " + $0.shortId } ?? "Хранилище"
      guard checked.errors == 0 else {
        return Outcome(failed: true, title: subject + ": найдено ошибок: \(checked.errors)")
      }
      return Outcome(
        failed: false, title: subject + (snapshot == nil ? " в порядке" : " цел"),
        lines: checked.snapshot.map {
          [
            "\($0.files) " + numberWord(Int($0.files), "файл", "файла", "файлов") + " · "
              + Wording.size($0.bytes) + ". Структура хранилища проверена."
          ]
        } ?? ["Структура хранилища проверена, ошибок нет."])
    }
  }
  /// Removes one snapshot and the data only it needed. The engine lets a cut history go only
  /// when told so: the owner was asked apart for it.
  func forget(_ snapshot: VaultSnapshot) {
    let args =
      ["vault", "forget"] + config + ["--snapshot", snapshot.id]
      + (snapshot.isHistory ? ["--history"] : [])
    operate("Удаляем снимок " + snapshot.shortId, args, stopped: "Удаление остановлено.") { data in
      struct Forgotten: Decodable { let freedBytes: Int64 }
      let gone = try JSONDecoder.wire.decode(Forgotten.self, from: data)
      return Outcome(
        failed: false, title: "Снимок " + snapshot.shortId + " удалён",
        lines: ["Архив стал меньше на " + Wording.size(gone.freedBytes) + "."])
    }
  }
  func cancel() { work?.cancel() }

  /// One operation at a time: restic locks the repository anyway. Progress arrives from the
  /// engine's stderr while the interface stays free.
  private func operate(
    _ title: String, _ args: [String], stopped: String,
    result: @escaping (Data) throws -> Outcome
  ) {
    guard job == nil else { return }
    job = Job(title: title)
    outcome = nil
    work = Task {
      do {
        let data = try await stream(args, nil) { [weak self] line in
          guard let step = try? JSONDecoder.wire.decode(VaultStep.self, from: line) else { return }
          Task { @MainActor in if self?.job != nil { self?.job?.step = step } }
        }
        outcome = try result(data)
      } catch {
        outcome =
          Task.isCancelled || error is CancellationError
          ? Outcome(failed: true, title: stopped)
          : Outcome(failed: true, title: error.localizedDescription)
      }
      job = nil
      work = nil
      await load(again: true)
    }
  }

  /// restic writes a moment with a fraction of a second of any length.
  nonisolated static func moment(_ text: String) -> Date? {
    let whole = text.replacingOccurrences(
      of: #"\.\d+"#, with: "", options: .regularExpression)
    return ISO8601DateFormatter().date(from: whole)
  }
  nonisolated static func name(_ path: String) -> String { (path as NSString).lastPathComponent }
}
