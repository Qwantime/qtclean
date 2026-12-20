import AppKit
import Combine
import SwiftUI

extension NativeContracts {
  /// «Выгрузить…», the choice of what stands in for a whole project, and the way back, through
  /// a stubbed engine: the form, the run, its stop and its receipt; then the whole-project
  /// sheet the export hands over to; then the import.
  @MainActor static func testExport(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: temp, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: temp) }
    // The records folder is a made-up one under home: the contracts make no folder there.
    let engine = ExportStub(folder: Fixture.home + "/Documents/QtClean")
    let store = engine.store(temp)
    store.openBoard(store.index.projects.first { $0.id == "harbor" }!)
    try await settled(store.board)
    let export = try await testExportForm(store, engine: engine, folder: folder)
    let file = try await testExportRun(store, engine: engine, export: export, folder: folder)
    try await testKeepChoice(store, engine: engine, file: file, folder: folder)
    try await testKeepUnknown(store, engine: engine, file: file, folder: folder)
    try await testUnpack(store, engine: engine, file: file, temp: temp, folder: folder)
    print(
      "The export form held its button with the reason; the run named its excludes and volumes and fed the password only as input; a stop claimed nothing; the receipt was copied, shown, journaled and settled the project; the whole-project sheet asked and confirmed with the choice it showed; the import read the manifest without a password."
    )
  }

  /// A sheet in an off-screen window, to be pressed the AppKit way.
  @MainActor static func hosted(_ view: some View, size: NSSize = NSSize(width: 620, height: 700))
    -> (window: NSWindow, host: NSView)
  {
    let window = NSWindow(
      contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: view)
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    return (window, host)
  }
  /// A new export sheet for harbor, read and with room enough.
  @MainActor static func opened(_ store: Store) async throws -> Export {
    store.archive.sheet = nil
    store.exportProject(store.index.projects.first { $0.id == "harbor" }!)
    guard case .export(let export) = store.archive.sheet else {
      throw AppError("Лист выгрузки не открылся")
    }
    try await until { !export.reading }
    export.room = { _ in Fixture.disk.free }
    export.make = { _ in }
    export.choose(export.folder)
    return export
  }

  /// 1. The form: the default folder under the records folder, what goes in by the engine's
  /// plan, and the button off with its reason for short or mismatching passwords, too little
  /// room and a folder inside the project. The ticks are pressed as the owner presses them.
  @MainActor static func testExportForm(_ store: Store, engine: ExportStub, folder: URL)
    async throws -> Export
  {
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let config = ["--config", store.folder.path]
    let export = try await opened(store)
    let destination = engine.folder + "/Выгрузки"
    guard engine.last("--probe").args == ["record", "--probe"] + config,
      engine.trim.last("whole-plan").args
        == ["whole-plan"] + (try store.scopeArgs(harbor)) + config + ["--keep", "archive"],
      export.folder == destination, export.bytes == 46_200_000_000,
      export.left.map(\.path) == TrimStub.excluded.map(\.0),
      export.volumes == [.init(name: "harbor_pg", bytes: 18_600_000_000)],
      export.chosen.map(\.name) == ["harbor_pg"], export.lean, export.hot == nil,
      export.said == nil
    else { throw AppError("Состав выгрузки прочитан не так: \(export.left) \(export.volumes)") }
    // About twice what is saved: the folder without what a build brings back, and the volume.
    let saved: Int64 = 46_200_000_000 - 37_900_000_000 + 18_600_000_000
    guard export.saved == saved, export.need == 2 * saved, export.place == nil else {
      throw AppError("Место для выгрузки посчитано не так: \(export.need ?? 0)")
    }
    for (typed, again, said) in [
      ("short", "short", "Пароль: не короче 12 символов. Сейчас 5."),
      ("correct horse 12", "correct horse 13", "Пароли не совпадают."),
      (" correct horse 12", " correct horse 12", "Пароль без пробелов в начале и в конце."),
      ("correct\thorse 12", "correct\thorse 12", "Пароль пишется в одну строку, без управляющих символов."),
    ] {
      (export.password, export.again) = (typed, again)
      guard !export.ready, export.lock == said else {
        throw AppError("Пароль «\(typed)» не остановил выгрузку словами: \(export.lock ?? "нет")")
      }
    }
    (export.password, export.again) = ("correct horse 12", "correct horse 12")
    guard export.ready, export.lock == nil else { throw AppError("Верный пароль не принят") }
    let sheet = NSSize(width: 620, height: 700)
    try await render(
      ExportSheet(store: store, export: export), to: shot(folder, "export-form"),
      appearance: .darkAqua, size: sheet)

    // Too little room: the button is off and the missing amount is said.
    export.room = { _ in 20_000_000_000 }
    export.choose(destination)
    let short =
      "Не хватает места: нужно около " + Wording.size(2 * saved) + ", свободно "
      + Wording.size(20_000_000_000) + ". Недостаёт " + Wording.size(2 * saved - 20_000_000_000)
      + "."
    guard !export.ready, export.place == short else {
      throw AppError("Нехватка места сказана не так: \(export.place ?? "нет")")
    }
    try await render(
      ExportSheet(store: store, export: export), to: shot(folder, "export-form-short-room"),
      appearance: .darkAqua, size: sheet)
    // A folder inside the project, or the project itself, is refused in words.
    export.room = { _ in Fixture.disk.free }
    for inside in [harbor.path + "/exports", harbor.path, harbor.path + "/../harbor/out"] {
      export.choose(inside)
      guard !export.ready, export.inside,
        export.place
          == "Папка внутри проекта: файл ушёл бы вместе с ним. Выберите папку вне проекта."
      else { throw AppError("Папка внутри проекта принята: \(inside)") }
    }
    export.choose(harbor.path + "-exports")
    guard !export.inside, export.ready else { throw AppError("Соседняя папка принята за проект") }
    export.choose(destination)

    // The ticks, pressed: without builds, and the volume.
    let (window, host) = hosted(ExportSheet(store: store, export: export).environment(\.colorScheme, .dark))
    defer { window.orderOut(nil) }
    try await press("export-lean", in: host)
    guard !export.lean, export.saved == 46_200_000_000 + 18_600_000_000 else {
      throw AppError("Галочка «Без сборок и зависимостей» не снялась нажатием")
    }
    try await press("export-lean", in: host)
    try await press("export-volume-harbor_pg", in: host)
    guard export.lean, export.chosen.isEmpty, export.skipped == ["harbor_pg"] else {
      throw AppError("Галочка тома не снялась нажатием")
    }
    try await press("export-volume-harbor_pg", in: host)
    guard export.chosen.map(\.name) == ["harbor_pg"] else { throw AppError("Том не вернулся") }

    // A container at work: the volume would be read on the go, and the form says so.
    engine.trim.running = true
    let hot = try await opened(store)
    let said =
      "Контейнер проекта работает: том будет прочитан на ходу, и такая выгрузка не заменит снимок при удалении проекта. Остановите контейнеры, если потом хотите убрать проект."
    guard hot.running == ["harbor-db-1"], hot.hot == said else {
      throw AppError("Работающий контейнер не назван: \(hot.hot ?? "нет")")
    }
    try await render(
      ExportSheet(store: store, export: hot), to: shot(folder, "export-form-container"),
      appearance: .darkAqua, size: sheet)
    hot.toggle("harbor_pg")
    guard hot.hot == nil else { throw AppError("Без тома предупреждение осталось") }
    engine.trim.running = false

    // 3. The plan failed: what a build brings back is unknown, so nothing is left out and the
    // form says why; the report's volumes are listed but not ticked.
    let refused = "Отчёт сменился. Повторите действие."
    engine.planRefusal = refused
    let blind = try await opened(store)
    guard !blind.lean, blind.left.isEmpty, blind.said == refused, blind.chosen.isEmpty,
      blind.volumes.map(\.name) == ["harbor_pg"], blind.volumes.allSatisfy({ $0.reason != nil }),
      blind.saved == 46_200_000_000, ExportForm.leaving(blind) == Export.blind
    else { throw AppError("Без плана выгрузка что-то исключила: \(blind.left)") }
    try await render(
      ExportSheet(store: store, export: blind), to: shot(folder, "export-form-blind"),
      appearance: .darkAqua, size: sheet)
    (blind.password, blind.again) = ("correct horse 12", "correct horse 12")
    engine.refusal = "Остановлено проверкой."
    blind.start()
    try await until { blind.phase != .running }
    let sent = engine.last("export").args
    guard !sent.contains("--exclude"), !sent.contains("--volume"), blind.phase == .form else {
      throw AppError("Без плана выгрузка передала исключения: \(sent)")
    }
    store.archive.sheet = .export(export)
    return export
  }
}
