import AppKit
import Combine
import SwiftUI

extension NativeContracts {
  /// 2–4. The run: its arguments name every excluded folder and ticked volume and never the
  /// password, which goes as the first line of input while the fields empty; a refusal returns
  /// to the form as it was but for the password; the stages move the sheet and a stop claims
  /// nothing; the receipt is copied, shown in Finder with its note, journaled and settles the
  /// project, and nothing on disk or in the defaults holds the password. Returns the file.
  @MainActor static func testExportRun(
    _ store: Store, engine: ExportStub, export first: Export, folder: URL
  ) async throws -> String {
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    let typed = "correct horse 12"
    func fill(_ export: Export) { (export.password, export.again) = (typed, typed) }
    func ended(_ export: Export) async throws {
      for _ in 0..<3 where export.phase == .running { try await until { export.phase != .running } }
    }
    func head(_ to: String) -> [String] {
      ["vault", "export", "--config", store.folder.path, "--project", harbor.path, "--to", to]
    }
    // The folders the app makes for a file go again when no file came of the run; a folder
    // that was there stays.
    let fm = FileManager.default
    let parent = store.folder.appendingPathComponent("Облако").path
    let fresh = parent + "/Выгрузки"
    func unmade() -> Bool { !fm.fileExists(atPath: parent) && fm.fileExists(atPath: store.folder.path) }

    // 2. Without builds off and the volume unticked: no --exclude and no --volume. The engine
    // refuses, the form stays as it was but for the password, and the folder made goes.
    first.choose(fresh)
    first.make = Export.makeFolder
    first.lean = false
    first.toggle("harbor_pg")
    fill(first)
    let refusal =
      "В папке \(first.folder) не хватает места для выгрузки: нужно около 1 ГБ, свободно 0 байт. Недостаёт 1 ГБ."
    engine.refusal = refusal
    first.start()
    guard first.password.isEmpty, first.again.isEmpty, first.phase == .running else {
      throw AppError("Поля пароля не опустели при запуске")
    }
    try await ended(first)
    guard engine.last("export").args == head(fresh), engine.last("export").input == typed + "\n",
      first.phase == .form, first.failure == refusal, !first.lean, first.skipped == ["harbor_pg"],
      first.folder == fresh, first.password.isEmpty, first.receipt == nil,
      store.history.isEmpty, unmade()
    else { throw AppError("Отказ выгрузки показан не так: \(engine.last("export"))") }

    // 3. A stop while it saves: the engine ends with nothing left, nothing is claimed, and the
    // folder made goes. One that was there before stays.
    first.lean = true
    first.toggle("harbor_pg")
    fill(first)
    engine.pace = 400
    first.start()
    try await until { first.step?.progress == "backup" }
    guard first.step?.progress == "backup", fm.fileExists(atPath: fresh) else {
      throw AppError("Сохранение не началось или папка не сделана")
    }
    first.stop()
    try await ended(first)
    guard first.phase == .stopped, first.receipt == nil, first.outcome == nil,
      store.history.isEmpty, store.settled.notes["harbor"] == nil, unmade()
    else { throw AppError("Остановленная выгрузка что-то заявила или оставила: \(first.phase)") }
    try fm.createDirectory(atPath: fresh, withIntermediateDirectories: true)
    let kept = try await opened(store)
    kept.choose(fresh)
    kept.make = Export.makeFolder
    fill(kept)
    engine.refusal = refusal
    let runs = engine.calls.count
    kept.start()
    try await ended(kept)
    guard engine.calls.count == runs + 1, kept.failure == refusal, fm.fileExists(atPath: fresh)
    else { throw AppError("Убрана папка, которая уже была") }
    try fm.removeItem(atPath: parent)
    engine.pace = 400
    // The app quits while an export is at work: the engine is stopped first, and the quit
    // waits for its end. Nothing at work lets the app go at once.
    let quitting = try await opened(store)
    fill(quitting)
    quitting.start()
    try await until { quitting.step != nil }
    var gone = false
    guard store.archive.stopRun(then: { gone = true }) else {
      throw AppError("Выход не остановил выгрузку")
    }
    try await until { gone }
    guard gone, quitting.phase == .stopped, !store.archive.stopRun(then: {}) else {
      throw AppError("Выход не дождался остановки выгрузки")
    }

    // Each stage moves the sheet, «tidy» counting as the first.
    let export = try await opened(store)
    fill(export)
    var seen: [String] = []
    let watch = export.$step.compactMap { $0?.progress }.sink { stage in
      if seen.last != stage { seen.append(stage) }
    }
    defer { watch.cancel() }
    // Each line outlasts a render of the sheet, until the one with a percentage is on screen.
    engine.pace = 1200
    export.start()
    try await until { export.step?.progress == "backup" && export.step?.percent == 0.75 }
    guard export.step?.percent == 0.75 else { throw AppError("Ход сохранения не дошёл до листа") }
    try await render(
      ExportSheet(store: store, export: export), to: shot(folder, "export-running"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 520))
    engine.pace = 20
    try await ended(export)
    let tidy = VaultStep(progress: "tidy", item: "/x", bytesDone: 0)
    let pack = VaultStep(progress: "pack", item: "file", bytesDone: 0)
    guard seen == ["tidy", "init", "backup", "prove", "pack", "check"],
      StageProgress.index(tidy, in: StageProgress.export) == 0,
      StageProgress.index(pack, in: StageProgress.export) == 3,
      StageProgress.subject(pack) == "хранилище в один файл"
    else { throw AppError("Этапы выгрузки прошли не так: \(seen)") }
    let excludes = TrimStub.excluded.flatMap { ["--exclude", $0.0] }
    let run = engine.last("export")
    guard run.args == head(export.folder) + excludes + ["--volume", "harbor_pg"],
      run.input == typed + "\n",
      !run.args.contains(where: { $0.contains(typed) })
    else { throw AppError("Выгрузка передана ядру не так: \(run.args)") }

    // 4. The receipt: the figures, the SHA-256 copied, the file and its note in Finder, the
    // journal and the settled project.
    guard let receipt = export.receipt, export.phase == .done, let outcome = export.outcome,
      outcome.title
        == "Готово. Файл " + Wording.size(9_410_000_000) + ", проект занимал "
        + Wording.size(46_200_000_000) + ".",
      outcome.lines
        == [
          "Сохранено " + Wording.size(26_900_000_000)
            + ": папка проекта без сборок и зависимостей и том harbor_pg.",
          "Удалена рабочая папка прерванной выгрузки: \(engine.tidied).",
        ]
    else { throw AppError("Квитанция выгрузки показана не так: \(export.outcome?.title ?? "")") }
    try await render(
      ExportSheet(store: store, export: export), to: shot(folder, "export-done"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 600))
    var copied: [String] = []
    var shown: [[String]] = []
    export.copy = { copied.append($0) }
    export.reveal = { shown.append($0) }
    export.copySHA()
    export.show()
    let note = export.folder + "/harbor-2026-12-19.qtclean.md"
    guard copied == [TrimStub.digest], export.copied, shown == [[receipt.file, note]],
      receipt.note == note
    else { throw AppError("SHA-256 или Finder получили не то: \(copied) \(shown)") }
    let day = Date().formatted(.dateTime.day().month(.abbreviated).locale(Wording.locale))
    guard let record = store.history.last, store.history.count == 1, record.id == receipt.file,
      record.effect == "Выгрузка проекта harbor",
      record.name == "harbor-2026-12-19.qtclean.tar",
      let survey = store.board.desks["harbor"]?.survey,
      store.settled.notes["harbor"]?.what == "выгружен",
      store.settled.notes["harbor"]?.key == GlanceKey.composition("harbor", survey),
      store.settled.line("harbor") == "Разобран \(day): выгружен"
    else { throw AppError("Выгрузка не попала в журнал или не отметила проект") }
    // The password is nowhere: not in the app's folder, not in the defaults.
    let files = FileManager.default.enumerator(atPath: store.folder.path)?.allObjects ?? []
    for case let name as String in files {
      let data = (try? Data(contentsOf: store.folder.appendingPathComponent(name))) ?? Data()
      guard data.range(of: Data(typed.utf8)) == nil else {
        throw AppError("Пароль записан в \(name)")
      }
    }
    guard !"\(UserDefaults.standard.dictionaryRepresentation())".contains(typed),
      export.password.isEmpty, export.again.isEmpty
    else { throw AppError("Пароль остался в настройках или в полях") }

    // A stop that comes too late: the engine finished, the file is claimed as it is, and the
    // folder made for it stays.
    let late = try await opened(store)
    late.choose(fresh)
    late.make = Export.makeFolder
    fill(late)
    engine.heedless = true
    late.start()
    late.stop()
    try await ended(late)
    engine.heedless = false
    guard late.phase == .done, late.receipt?.file == fresh + "/harbor-2026-12-19.qtclean.tar",
      fm.fileExists(atPath: fresh)
    else { throw AppError("Выгрузка, законченная после остановки, не показана: \(late.phase)") }
    try fm.removeItem(atPath: parent)

    // «Убрать проект с этого Mac…»: once the sheet is gone, the whole-project sheet opens with
    // this file standing in for the snapshot.
    store.archive.sheet = .export(export)
    export.leave()
    guard store.archive.sheet == nil, let handoff = store.archive.handoff else {
      throw AppError("Выгрузка не передала проект листу удаления")
    }
    store.archive.handoff = nil
    handoff()
    try await until { store.board.sheet != nil }
    return receipt.file
  }
}
