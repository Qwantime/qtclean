import AppKit
import SwiftUI

extension NativeContracts {
  /// Walking through the projects: a run that finished settles its project for the
  /// composition the survey after it shows; «Оставить как есть» settles one without a run; a
  /// changed composition unsettles it; «Следующий проект» skips settled ones and says when
  /// none is left.
  @MainActor static func testSettled(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    engine.follows = true
    let store = engine.store(temp)
    let (board, marks) = (store.board, store.settled)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    let harbor = project("harbor")
    let day = Date().formatted(.dateTime.day().month(.abbreviated).locale(Wording.locale))

    // A run from the board that finished settles the project.
    store.openBoard(harbor)
    try await settled(board)
    board.choose(.squeeze, in: "harbor")
    store.reviewBoard(harbor)
    try await until { board.sheet?.plan != nil && board.sheet?.asking == false }
    store.confirmBoard()
    try await until { board.sheet?.receipt != nil && board.running == nil && store.busy == nil }
    guard let freed = board.sheet?.receipt?.freed, board.sheet?.receipt?.finished == true else {
      throw AppError("Запуск плана не дошёл до квитанции")
    }
    board.close()
    try await settled(board)
    guard let survey = board.desks["harbor"]?.survey, let note = marks.notes["harbor"],
      note.what == "сжат", note.freed == freed,
      note.key == GlanceKey.composition("harbor", survey),
      marks.line("harbor") == "Разобран \(day): сжат, освобождено " + Wording.size(freed)
    else { throw AppError("Законченный запуск не отметил проект: \(marks.notes)") }
    // The note outlives the launch.
    let blank = Board(folder: temp, run: { _ in Data() }, stream: { _, _, _ in Data() })
    let reread = Settled(folder: temp, board: blank)
    guard reread.notes["harbor"] == note else { throw AppError("Отметка не сохранилась на диске") }
    try await render(
      Inventory(store: store, destination: .project("harbor")),
      to: shot(folder, "project-board-settled"), appearance: .darkAqua,
      size: NSSize(width: 1160, height: 740))

    // «Оставить как есть» settles a project without a run; «Следующий проект» skips it.
    for id in ["atlas", "studio", "notes", "terminal-kit"] { store.openBoard(project(id)) }
    for id in ["atlas", "studio", "notes", "terminal-kit"] { try await settled(board, id) }
    store.keepProject(project("atlas"))
    let names = { (projects: Project?) in projects?.id }
    guard marks.notes["atlas"]?.what == "оставлен как есть", marks.notes["atlas"]?.freed == nil,
      marks.line("atlas") == "Разобран \(day): оставлен как есть",
      names(marks.next(after: "harbor", in: store.index.projects, forward: true)) == "studio",
      names(marks.next(after: "studio", in: store.index.projects, forward: false))
        == "terminal-kit",
      names(marks.next(after: nil, in: store.index.projects, forward: true)) == "studio"
    else { throw AppError("Следующий проект выбран не так: \(marks.notes.keys.sorted())") }

    // A changed composition unsettles the project.
    engine.changes["l-output"] = ("held", "Файл открыт работающим процессом: render.")
    store.refreshBoard(harbor)
    try await settled(board)
    guard marks.notes["harbor"] == nil,
      !fm.fileExists(atPath: temp.appendingPathComponent("Settled/harbor.json").path)
    else { throw AppError("Изменённый проект остался разобранным") }
    engine.changes = [:]
    store.refreshBoard(harbor)
    try await settled(board)
    store.keepProject(harbor)

    // The window takes the step: the next project that is not settled opens; when none is
    // left, it says so.
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 740),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: Inventory(store: store, destination: .project("harbor")))
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await Task.sleep(for: .milliseconds(200))
    board.edit("studio") { $0.epoch = -2 }
    store.walk()
    try await until { board.desks["studio"]?.epoch == store.epoch && store.settled.step == nil }
    guard board.desks["studio"]?.epoch == store.epoch else {
      throw AppError("«Следующий проект» не открыл studio")
    }
    try await settled(board, "studio")
    for id in ["studio", "notes", "terminal-kit"] { store.keepProject(project(id)) }
    store.message = nil
    store.walk()
    try await until { store.message != nil }
    guard store.message == "Все проекты разобраны" else {
      throw AppError("Не сказано, что все проекты разобраны: \(store.message ?? "")")
    }
    print(
      "A finished run and «Оставить как есть» settled their projects, a changed one was unsettled, and the walk skipped settled projects to the end."
    )
  }

  /// A snapshot of a cut Git history reads as such on the archive page; deleting it asks
  /// apart, in words of what is lost, and only then tells the engine `--history`.
  @MainActor static func testHistorySnapshot(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = Fixture.Engine()
    let vault = engine.vault
    vault.configured = true
    let store = Fixture.store(engine, folder: temp)
    store.report = Fixture.report
    let archive = store.archive
    _ = vault.add(project: "harbor", label: "перед чисткой", age: 2 * 86400, bytes: 4_200_000_000)
    _ = vault.add(project: "harbor", age: 12 * 86400, bytes: 310_000_000)
    vault.snapshots[vault.snapshots.count - 1]["kind"] = "history"
    vault.snapshots[vault.snapshots.count - 1]["tags"] = ["qtclean", "history", "project:harbor"]
    _ = vault.add(project: "atlas", age: 9 * 86400, bytes: 1_800_000_000)
    await archive.load(again: true)
    guard let cut = archive.snapshots.first(where: \.isHistory),
      let plain = archive.snapshots.first(where: { $0.kind == "project" && $0.project == "harbor" })
    else { throw AppError("Снимок истории не прочитан") }
    let asked = ArchivePage.confirmation(cut)
    let ordinary = ArchivePage.confirmation(plain)
    guard ArchivePage.kind(cut) == "История Git проекта harbor",
      asked.title == "Удалить историю Git?", asked.button == "Удалить историю",
      asked.message.contains("история Git проекта harbor"),
      asked.message.hasSuffix("Без этого снимка обрезанную историю проекта не вернуть."),
      ordinary.title == "Удалить снимок?", !ordinary.message.contains("историю")
    else { throw AppError("Удаление снимка истории спрошено не так: \(asked)") }
    for (name, size) in [
      ("archive-history-snapshot", NSSize(width: 1160, height: 740)),
      ("archive-history-snapshot-narrow", NSSize(width: 730, height: 490)),
    ] {
      try await render(
        Inventory(store: store, destination: .archive), to: shot(folder, name),
        appearance: .darkAqua, size: size)
    }
    func forgot(_ snapshot: VaultSnapshot) async throws -> [String] {
      archive.forget(snapshot)
      for _ in 0..<400 where archive.job != nil { try await Task.sleep(for: .milliseconds(10)) }
      for _ in 0..<100 where archive.loading { try await Task.sleep(for: .milliseconds(10)) }
      return vault.calls.last { $0[1] == "forget" } ?? []
    }
    guard try await forgot(cut).suffix(3) == ["--snapshot", cut.id, "--history"],
      try await forgot(plain).suffix(2) == ["--snapshot", plain.id],
      !(vault.calls.last { $0[1] == "forget" } ?? []).contains("--history")
    else { throw AppError("Удаление снимка передано ядру не так: \(vault.calls)") }
    print(
      "A snapshot of a cut history read as such, was asked apart and sent --history; an ordinary one was not."
    )
  }
}

extension NativeContracts {
  /// Settled, truthfully: a stopped run settles nothing; rows ticked by hand are «разобран
  /// вручную»; the walk counts the current project when it is the only one left; a note no
  /// survey confirmed does not outlive a launch; notes and quick looks of projects the
  /// inventory no longer has go when it is read.
  @MainActor static func testSettledTruth(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    engine.follows = true
    let store = engine.store(temp)
    let (board, marks) = (store.board, store.settled)
    func project(_ id: String) -> Project { store.index.projects.first { $0.id == id }! }
    let harbor = project("harbor")
    func run(_ id: String) async throws -> TrimReceipt? {
      board.toggle(id, in: "harbor")
      store.reviewBoard(harbor)
      try await until { board.sheet?.plan != nil && board.sheet?.asking == false }
      store.confirmBoard()
      try await until { board.sheet?.receipt != nil && board.running == nil && store.busy == nil }
      let receipt = board.sheet?.receipt
      board.close()
      try await settled(board)
      return receipt
    }
    store.openBoard(harbor)
    try await settled(board)
    engine.stopped = "Остановлено по вашей команде после шага 1 из 2."
    guard try await run("r-target")?.finished == false, marks.notes["harbor"] == nil else {
      throw AppError("Остановленный запуск отметил проект разобранным")
    }
    engine.stopped = nil
    guard try await run("r-modules")?.finished == true,
      marks.notes["harbor"]?.what == "разобран вручную"
    else { throw AppError("Запуск отмеченных руками строк назван не так: \(marks.notes)") }

    // The walk with one project left counts it.
    for id in ["atlas", "studio", "notes", "terminal-kit"] { store.openBoard(project(id)) }
    for id in ["atlas", "studio", "notes", "terminal-kit"] { try await settled(board, id) }
    for id in ["atlas", "studio", "notes"] { store.keepProject(project(id)) }
    guard marks.next(after: "terminal-kit", in: store.index.projects, forward: true)?.id
      == "terminal-kit"
    else { throw AppError("Последний неразобранный проект не учтён") }
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 740),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = NSHostingView(
      rootView: Inventory(store: store, destination: .project("terminal-kit")))
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await Task.sleep(for: .milliseconds(300))
    store.message = nil
    store.walk()
    try await until { store.message != nil }
    guard store.message == "Неразобранным остался только этот проект" else {
      throw AppError("Прогулка не сказала, что остался этот проект: \(store.message ?? "")")
    }

    // A note no survey confirmed goes at the next launch.
    let blank = Board(folder: temp, run: { _ in Data() }, stream: { _, _, _ in Data() })
    let keyless = temp.appendingPathComponent("Settled/terminal-kit.json")
    try JSONEncoder.wire.encode(
      Settled.Note(project: "terminal-kit", at: 1, what: "убран целиком", key: nil)
    ).write(to: keyless)
    guard Settled(folder: temp, board: blank).notes["terminal-kit"] == nil,
      !fm.fileExists(atPath: keyless.path),
      Settled(folder: temp, board: blank).notes["atlas"] != nil
    else { throw AppError("Отметка без ключа пережила запуск") }

    // An inventory without a project takes its note and its quick look with it.
    GlanceStub.kept(GlanceStub.atlas, "notes", board.desks["notes"]!.survey!).save(
      temp, project: "notes")
    var fewer = Fixture.report
    fewer.projects = fewer.projects?.filter { $0.id != "notes" }
    store.report = fewer
    guard marks.notes["notes"] == nil, marks.notes["atlas"] != nil,
      !fm.fileExists(atPath: temp.appendingPathComponent("Settled/notes.json").path),
      !fm.fileExists(atPath: GlanceMemory.file(temp, project: "notes").path)
    else { throw AppError("Ушедший проект оставил отметку или быстрый разбор") }
    print(
      "A stopped run settled nothing, hand-ticked rows were «разобран вручную», the walk counted the last project, a keyless note did not outlive a launch, and a project that left took its notes."
    )
  }
}
