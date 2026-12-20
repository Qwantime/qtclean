import AppKit
import SwiftUI

extension NativeContracts {
  /// 1. The place an export file names is offered back only as the disk resolves it, whatever
  /// the file's spelling: strictly inside a scanned root that is not the home folder nor above
  /// it, never directly in the home, never under ~/Library in any case of its letters, under a
  /// folder whose name begins with a dot, inside an application, through «..», or through a link
  /// that leads elsewhere, also when the last folder on the way is missing.
  @MainActor static func testReturnable(temp: URL) throws {
    let fm = FileManager.default
    let home = Fixture.home
    // The disk's own resolution, as the app makes it: /private/var for a temporary folder.
    let base = Unpack.onDisk(temp.path) ?? temp.path
    let work = base + "/Work"
    try fm.createDirectory(atPath: work + "/Tool.app/Contents", withIntermediateDirectories: true)
    try fm.createDirectory(atPath: base + "/Elsewhere", withIntermediateDirectories: true)
    try fm.createSymbolicLink(atPath: work + "/out", withDestinationPath: base + "/Elsewhere")
    try fm.createSymbolicLink(atPath: work + "/agents", withDestinationPath: home + "/Library")
    try fm.createSymbolicLink(atPath: work + "/gone", withDestinationPath: base + "/Nowhere/x")
    let values = try? URL(fileURLWithPath: base).resourceValues(forKeys: [
      .volumeSupportsCaseSensitiveNamesKey
    ])
    let caseless = values?.volumeSupportsCaseSensitiveNames != true
    let library = home + "/Library/Developer"
    let cases: [(String, [String], String?)] = [
      (work + "/harbor", [work], work + "/harbor"),
      // The disk's spelling wins over the file's: a case variant of the root is the root.
      (base + "/work/harbor", [work], caseless ? work + "/harbor" : nil),
      (work, [work], nil),
      (work + "/Tool.app/Contents/harbor", [work], nil),
      (work + "/out/harbor", [work], nil),
      (work + "/agents/LaunchAgents/new", [work], nil),
      (work + "/gone/harbor", [work], nil),
      (work + "/.cache/harbor", [work], nil),
      (work + "/../Elsewhere/harbor", [work], nil),
      ("Work/harbor", [work], nil),
      (home + "/library/LaunchAgents", [home], nil),
      (home + "/library/LaunchAgents/new", [home], nil),
      (home + "/harbor", [home], nil),
      (home + "/Work/harbor", ["/", (home as NSString).deletingLastPathComponent], nil),
      // ~/Library stays out in any spelling, also under a root inside it.
      (home + "/library/developer/harbor", [library], nil),
      (home + "/LIBRARY/Developer/harbor", [library], nil),
      (work + "/harbor", [], nil),
    ]
    for (place, roots, offered) in cases {
      guard Unpack.returnable(place, roots: roots) == offered else {
        throw AppError(
          "Прежнее место \(place) при корнях \(roots) предложено не так: "
            + (Unpack.returnable(place, roots: roots) ?? "не предложено"))
      }
    }
  }

  /// 3. A run whose end QtClean does not see enters the journal of the last cleanup on the disk
  /// as it starts, and leaves it once its end is seen. A quit that waits for it in vain keeps
  /// the line, and the next launch shows it there, saying what ran, where to and that its end
  /// was not seen.
  @MainActor static func testUnseen(
    _ store: Store, engine: ExportStub, file: String, temp: URL, folder: URL
  ) async throws {
    let archive = store.archive
    func unseen() -> [CleanupRecord] {
      Store(load: true, storage: store.folder).history.filter { $0.id.hasPrefix("unseen/") }
    }
    guard unseen().isEmpty else { throw AppError("В журнале уже есть незавершённые запуски") }
    // An import that outlives the quit's patience.
    archive.sheet = nil
    archive.unpack(file)
    guard case .unpack(let unpack) = archive.sheet else { throw AppError("Лист не открылся") }
    try await until { !unpack.reading }
    let target = temp.appendingPathComponent("Work/harbor-unseen").path
    unpack.choose(target)
    unpack.password = engine.password
    (engine.heedless, engine.pace) = (true, 400)
    defer { (engine.heedless, engine.pace) = (false, 20) }
    unpack.start()
    guard let line = unseen().first, unseen().count == 1,
      line.name == "Разворот файла harbor-2026-12-19.qtclean.tar",
      line.detail == (target as NSString).abbreviatingWithTildeInPath,
      line.effect.hasPrefix("начат "), line.effect.hasSuffix(" · конец не виден")
    else { throw AppError("Начатый разворот не попал в журнал: \(unseen())") }
    var quit = false
    guard archive.stopRun(within: .milliseconds(200), then: { quit = true }) else {
      throw AppError("Выход не увидел разворота")
    }
    try await until { quit }
    guard quit, unpack.phase == .running, unseen().map(\.id) == [line.id] else {
      throw AppError("Выход, не дождавшийся разворота, не оставил строки")
    }
    // As the next launch shows it, in the journal of the last cleanup.
    let next = Store(load: true, storage: store.folder)
    try await render(
      SettingGroup(title: "Журнал последней очистки") {
        ForEach(Array(next.history.enumerated()), id: \.offset) { index, record in
          if index > 0 { Seam() }
          HistoryRow(store: next, record: record)
        }
      }
      .padding(Theme.Fathom.six).frame(maxHeight: .infinity, alignment: .top).nightWater(),
      to: shot(folder, "journal-unseen"), appearance: .darkAqua,
      size: NSSize(width: 640, height: 260))
    // The end comes after all: the line goes.
    for _ in 0..<3 where unpack.phase == .running { try await until { unpack.phase != .running } }
    guard unpack.phase == .done, unseen().isEmpty else {
      throw AppError("Увиденный конец разворота оставил строку: \(unseen())")
    }
    // An export: its line stands while it runs and goes with its file.
    store.archive.sheet = nil
    store.exportProject(store.index.projects.first { $0.id == "harbor" }!)
    guard case .export(let export) = store.archive.sheet else { throw AppError("Нет выгрузки") }
    try await until { !export.reading }
    export.room = { _ in Fixture.disk.free }
    export.make = { _ in }
    (export.password, export.again) = (engine.password, engine.password)
    engine.pace = 100
    export.start()
    guard unseen().first?.name == "Выгрузка проекта harbor",
      unseen().first?.effect.hasPrefix("начата ") == true,
      unseen().first?.effect.hasSuffix(" · конец не виден") == true
    else { throw AppError("Начатая выгрузка не попала в журнал: \(unseen())") }
    for _ in 0..<3 where export.phase == .running { try await until { export.phase != .running } }
    guard export.phase == .done, unseen().isEmpty,
      Store(load: true, storage: store.folder).history.last?.effect == "Выгрузка проекта harbor"
    else { throw AppError("Увиденный конец выгрузки оставил строку: \(unseen())") }
    store.archive.sheet = nil
  }
}
