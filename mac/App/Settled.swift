import Foundation

/// The projects the owner settled: by a run from the board that finished, or by «Оставить как
/// есть». A note holds while the project's composition does, so a project that grew again
/// reads as not settled. Each is `Settled/<project id>.json` in the app's folder.
@MainActor
final class Settled: ObservableObject {
  struct Note: Codable, Equatable {
    let project: String
    let at: Double
    /// One of: сжат, только код, разобран вручную, оставлен как есть, убран целиком, записан,
    /// выгружен.
    let what: String
    /// What the run freed.
    var freed: Int64?
    /// The composition the note holds for; `nil` until the survey after the run names it.
    var key: String?
  }
  /// A step through the projects, asked from the menu, the board or a run's receipt: the
  /// window takes it.
  struct Step: Equatable {
    let forward: Bool
    let id = UUID()
  }
  @Published private(set) var notes: [String: Note] = [:]
  @Published var step: Step?
  private let folder: URL

  init(folder: URL, board: Board) {
    self.folder = folder.appendingPathComponent("Settled", isDirectory: true)
    let files =
      (try? FileManager.default.contentsOfDirectory(
        at: self.folder, includingPropertiesForKeys: nil)) ?? []
    for file in files where file.pathExtension == "json" {
      guard let data = try? Data(contentsOf: file),
        let note = try? JSONDecoder.wire.decode(Note.self, from: data), note.key != nil
      else {
        // A note no survey ever confirmed, or one that does not read, does not outlive a launch.
        try? FileManager.default.removeItem(at: file)
        continue
      }
      notes[note.project] = note
    }
    board.ended = { [weak self] run, receipt in self?.ran(run, receipt) }
    board.surveyed = { [weak self] project, survey in self?.surveyed(project.id, survey) }
  }

  /// A run that did all it was asked settles its project, named by what went: a chip's set
  /// exactly, or rows ticked by hand. The survey read after it names the composition the note
  /// holds for.
  func ran(_ run: Board.Run, _ receipt: TrimReceipt?) {
    guard let receipt, receipt.finished, receipt.changed || run.kind == .whole else { return }
    let what =
      run.kind == .whole
      ? "убран целиком"
      : run.preset == .squeeze ? "сжат" : run.preset == .code ? "только код" : "разобран вручную"
    write(
      Note(
        project: run.project.id, at: Date().timeIntervalSince1970, what: what,
        freed: receipt.freed, key: nil))
  }
  /// «Оставить как есть»: settled as it stands, for the composition on screen.
  func keep(_ project: String, survey: Survey) {
    write(
      Note(
        project: project, at: Date().timeIntervalSince1970, what: "оставлен как есть",
        key: GlanceKey.composition(project, survey)))
  }
  /// A record of the project was written: «записан», for the composition on screen.
  func recorded(_ project: String, survey: Survey?) {
    write(
      Note(
        project: project, at: Date().timeIntervalSince1970, what: "записан",
        key: survey.map { GlanceKey.composition(project, $0) }))
  }
  /// A finished export settles the project as «выгружен», for the composition on screen.
  func exported(_ project: String, survey: Survey?) {
    let key = survey.map { GlanceKey.composition(project, $0) }
    write(Note(project: project, at: Date().timeIntervalSince1970, what: "выгружен", key: key))
  }
  /// A survey of the project arrived: a note waiting for its composition takes it, and a note
  /// for another composition is dropped.
  func surveyed(_ project: String, _ survey: Survey) {
    guard var note = notes[project] else { return }
    let key = GlanceKey.composition(project, survey)
    if note.key == nil {
      note.key = key
      write(note)
    } else if note.key != key {
      notes[project] = nil
      try? FileManager.default.removeItem(at: file(project))
    }
  }
  /// «Разобран 19 дек.: сжат, освобождено 52,5 ГБ».
  func line(_ project: String) -> String? {
    guard let note = notes[project] else { return nil }
    let day = Date(timeIntervalSince1970: note.at).formatted(
      .dateTime.day().month(.abbreviated).locale(Wording.locale))
    let freed = note.freed.flatMap { $0 > 0 ? ", освобождено " + Wording.size($0) : nil } ?? ""
    return "Разобран \(day): " + note.what + freed
  }
  /// The next project in the sidebar's order that is not settled, after `current` and around,
  /// and `current` itself when it is the only one left; `nil` when none is.
  func next(after current: String?, in projects: [Project], forward: Bool) -> Project? {
    let order = forward ? projects : projects.reversed()
    let at = current.flatMap { id in order.firstIndex { $0.id == id } }
    let around = at.map { Array(order[($0 + 1)...] + order[..<$0] + [order[$0]]) } ?? order
    return around.first { notes[$0.id] == nil }
  }
  /// The inventory was read: the notes of projects it no longer has go, and so do their quick
  /// looks.
  func prune(keeping projects: [Project]) {
    let kept = Set(projects.map(\.id))
    for gone in notes.keys where !kept.contains(gone) {
      notes[gone] = nil
      try? FileManager.default.removeItem(at: file(gone))
    }
    let triage = GlanceMemory.folder(folder.deletingLastPathComponent())
    let names = Set(projects.map { GlanceKey.name($0.id) + ".json" })
    let files =
      (try? FileManager.default.contentsOfDirectory(at: triage, includingPropertiesForKeys: nil))
      ?? []
    for file in files where !names.contains(file.lastPathComponent) {
      try? FileManager.default.removeItem(at: file)
    }
  }

  private func file(_ project: String) -> URL {
    folder.appendingPathComponent(GlanceKey.name(project) + ".json")
  }
  private func write(_ note: Note) {
    notes[note.project] = note
    try? FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    try? JSONEncoder.wire.encode(note).write(to: file(note.project), options: .atomic)
  }
}

extension Store {
  /// «Оставить как есть» on the board.
  func keepProject(_ project: Project) {
    guard boardIdle, let survey = board.desks[project.id]?.survey else { return }
    settled.keep(project.id, survey: survey)
  }
  /// «Следующий проект» and «Предыдущий проект», from anywhere: the window takes the step.
  func walk(forward: Bool = true) { settled.step = Settled.Step(forward: forward) }
  /// A new inventory: what the app keeps of projects it no longer lists goes.
  func forgetGone() {
    guard let projects = report?.projects else { return }
    settled.prune(keeping: projects)
  }
}
