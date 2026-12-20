import AppKit
import SwiftUI

extension NativeContracts {
  /// 6. The way back: the manifest is read without a password and shown as untrusted text; no
  /// destination is ever chosen for the owner, and the old place is offered only inside the
  /// inventory's roots; a target that is not empty or lies in a missing folder is refused in
  /// words; a wrong password is the engine's one sentence with the field emptied; the run names
  /// the ticked volume and ends in Finder; a stop says what the engine said, or what the disk
  /// shows when it said nothing; a file that is no export says so.
  @MainActor static func testUnpack(
    _ store: Store, engine: ExportStub, file: String, temp: URL, folder: URL
  ) async throws {
    let (fm, archive) = (FileManager.default, store.archive)
    func opened(_ file: String) async throws -> Unpack {
      archive.sheet = nil
      archive.unpack(file)
      guard case .unpack(let unpack) = archive.sheet else {
        throw AppError("Лист разворота не открылся")
      }
      try await until { !unpack.reading }
      return unpack
    }
    let size = NSSize(width: 600, height: 680)

    // The manifest without a password, and no destination chosen for the owner: the place the
    // file names is only offered, and only inside the inventory's roots.
    let shown = try await opened(file)
    let roots = [Fixture.home + "/Work"]
    guard engine.last("import").args == ["vault", "import", "--file", file, "--list"],
      engine.last("import").input == nil, let manifest = shown.manifest,
      manifest.project == "harbor", manifest.volumes == ["harbor_pg"],
      manifest.excluded.count == 3, manifest.bytes == 26_900_000_000, !shown.ready,
      shown.target == nil, Unpack.returnable(manifest.root, roots: roots) == TrimStub.root
    else { throw AppError("Описание выгрузки прочитано не так: \(engine.last("import"))") }
    try await render(
      UnpackSheet(unpack: shown, roots: roots), to: shot(folder, "import-manifest"),
      appearance: .darkAqua, size: size)
    // The old place is offered back only as the disk resolves it.
    try testReturnable(temp: temp)
    let home = Fixture.home

    // Untrusted words: one line each, cut, with control and direction marks as spaces.
    let hostile = "harbor\u{202E}gpj.exe\nrm -rf ~" + String(repeating: "x", count: 300)
    engine.told = [
      "project": hostile, "root": home + "/Work/harbor\u{2028}\u{2066}tail",
      "excluded": (1...25).map { home + "/Work/harbor/build\u{0007}-\($0)" },
    ]
    let loud = try await opened(file)
    engine.told = [:]
    guard let said = loud.manifest, loud.target == nil else {
      throw AppError("Описание с чужими словами не прочитано")
    }
    let marks = CharacterSet.controlCharacters.union(
      CharacterSet(charactersIn: "\u{2028}\u{2029}\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}"))
    let lines = [said.name, said.place] + said.left
    guard lines.allSatisfy({ $0.count <= 200 && $0.rangeOfCharacter(from: marks) == nil }),
      said.name.hasPrefix("harbor gpj.exe rm -rf ~"), said.left.count == 21,
      said.left.last == "и ещё 5", said.left.first == "~/Work/harbor/build -1",
      Unpack.returnable(said.root, roots: [home + "/Work"]) == nil
    else { throw AppError("Чужие слова описания показаны как есть: \(lines.prefix(3))") }
    try await render(
      UnpackSheet(unpack: loud, roots: [home + "/Work"]), to: shot(folder, "import-manifest-long"),
      appearance: .darkAqua, size: NSSize(width: 560, height: 680))

    // The target: a folder with something in it and one in a missing folder are refused.
    engine.root = temp.appendingPathComponent("Work/harbor").path
    try fm.createDirectory(at: temp.appendingPathComponent("Work"), withIntermediateDirectories: true)
    let unpack = try await opened(file)
    guard unpack.target == nil, unpack.place == "Выберите папку, куда развернуть проект." else {
      throw AppError("Место разворота выбрано за владельца: \(unpack.target ?? "")")
    }
    unpack.password = "wrong password 1"
    let full = temp.appendingPathComponent("full")
    try fm.createDirectory(at: full, withIntermediateDirectories: true)
    try Data("x".utf8).write(to: full.appendingPathComponent(".DS_Store"))
    unpack.choose(full.path)
    guard !unpack.ready,
      unpack.place
        == "Папка " + (full.path as NSString).abbreviatingWithTildeInPath
        + " не пуста. Выгрузка разворачивается только в новую или пустую папку."
    else { throw AppError("Непустая папка принята: \(unpack.place ?? "нет")") }
    unpack.choose(temp.appendingPathComponent("absent/harbor").path)
    guard !unpack.ready,
      unpack.place?.hasSuffix("не найдена: проект разворачивается в папку внутри существующей.")
        == true
    else { throw AppError("Папка в несуществующей принята: \(unpack.place ?? "нет")") }
    unpack.choose(engine.root)
    guard unpack.ready else { throw AppError("Свободная папка не принята") }

    // A wrong password: the engine's one sentence, the field emptied, the form as it was.
    unpack.start()
    guard unpack.password.isEmpty else { throw AppError("Поле пароля не опустело при запуске") }
    try await until { unpack.phase != .running }
    guard unpack.phase == .form, unpack.failure == "Пароль не подходит к этому файлу выгрузки.",
      engine.last("import").input == "wrong password 1\n", unpack.target == engine.root
    else { throw AppError("Неверный пароль показан не так: \(unpack.failure ?? "нет")") }

    // The volume ticked by a press, the right password, and the folder in Finder at the end.
    let (window, host) = hosted(
      UnpackSheet(unpack: unpack, roots: []).environment(\.colorScheme, .dark))
    try await press("unpack-volume-harbor_pg", in: host)
    window.orderOut(nil)
    guard unpack.volumes == ["harbor_pg"] else { throw AppError("Том не отмечен нажатием") }
    unpack.password = engine.password
    var revealed: [[String]] = []
    unpack.reveal = { revealed.append($0) }
    unpack.start()
    try await until { unpack.phase != .running }
    unpack.show()
    guard
      engine.last("import").args
        == ["vault", "import", "--file", file, "--to", engine.root, "--volume", "harbor_pg=harbor_pg"],
      engine.last("import").input == engine.password + "\n", unpack.phase == .done,
      unpack.outcome?.title
        == "Проект развёрнут: " + 1204.formatted(.number.locale(Wording.locale)) + " файла · "
        + Wording.size(8_300_000_000) + ".",
      unpack.outcome?.lines.last == "Тома Docker заполнены: harbor_pg.",
      revealed == [[engine.root]]
    else { throw AppError("Разворот передан ядру не так: \(engine.last("import"))") }
    try await testUnpackStops(store, engine: engine, file: file, temp: temp)
    try await testUnseen(store, engine: engine, file: file, temp: temp, folder: folder)

    // A file that is no export says so, and nothing can be started.
    let stray = try await opened(temp.appendingPathComponent("notes.tar").path)
    guard stray.manifest == nil, stray.said?.contains("не файл выгрузки QtClean") == true,
      !stray.ready
    else { throw AppError("Чужой файл принят за выгрузку") }
    archive.sheet = nil
  }

  /// A stop or a failure of an import says the engine's own sentence when it gave one. When it
  /// said nothing, the app says only what the disk shows: whether the destination is still
  /// free, also when the project was put in place before the volumes were reached.
  @MainActor static func testUnpackStops(
    _ store: Store, engine: ExportStub, file: String, temp: URL
  ) async throws {
    let archive = store.archive
    // The real runner's word for an engine that ended without one is the app's sign of it.
    do {
      _ = try await Engine.stream(
        ["-c", "exit 3"], using: URL(fileURLWithPath: "/bin/sh"), input: nil
      ) { _ in }
      throw AppError("Молчаливый отказ сошёл за ответ")
    } catch let refusal as EngineRefusal {
      guard refusal.errorDescription == Unpack.silent else {
        throw AppError("Молчание движка звучит иначе: \(refusal.errorDescription ?? "")")
      }
    }
    engine.pace = 400
    defer {
      (engine.pace, engine.silent, engine.places, engine.noise) = (20, false, false, nil)
      engine.volumeFails = nil
    }
    let crash = "thread 'main' panicked at src/projects/vault/restore.rs:88:5: index out of bounds"
    let placed = { (shown: String) in "В папке \(shown) уже лежит проект: он успел встать на место." }
    // Who said what on the stop, whether the project is in place by then, and what the sheet
    // must say: the engine's words when it gave them, and what the disk shows whenever the
    // project is in place, whatever was said.
    let stops: [(String, String, Bool, Error?, Bool, (String) -> [String])] = [
      ("harbor-two", "unpack", true, nil, false, { ["Папка \($0) не тронута."] }),
      ("harbor-three", "restore", true, nil, true, { [placed($0)] }),
      ("harbor-four", "restore", false, nil, true, { ["Остановлено по вашей команде.", placed($0)] }),
      ("harbor-five", "volume", false, nil, true, { _ in [] }),
      ("harbor-seven", "restore", false, CancellationError(), true, { [placed($0)] }),
      ("harbor-eight", "restore", false, AppError(crash), true, { [crash, placed($0)] }),
      ("harbor-nine", "unpack", false, CancellationError(), false, { ["Папка \($0) не тронута."] }),
    ]
    for (name, stage, silent, noise, places, expected) in stops {
      (engine.silent, engine.places, engine.noise) = (silent, places, noise)
      archive.sheet = nil
      archive.unpack(file)
      guard case .unpack(let again) = archive.sheet else { throw AppError("Лист не открылся") }
      try await until { !again.reading }
      let target = temp.appendingPathComponent("Work/" + name).path
      let shown = (target as NSString).abbreviatingWithTildeInPath
      again.choose(target)
      again.toggle("harbor_pg")
      again.password = engine.password
      again.start()
      try await until { again.step?.progress == stage }
      guard again.step?.progress == stage else { throw AppError("Разворот не дошёл до \(stage)") }
      again.stop()
      try await until { again.phase != .running }
      let words = again.words
      let wanted =
        stage == "volume"
        ? words.count == 2 && words[0].contains("но том harbor_pg не заполнен")
          && words[1] == placed(shown)
        : words == expected(shown)
      guard again.phase == .stopped, again.receipt == nil, wanted,
        again.outcome?.title == "Разворот остановлен.", again.outcome?.lines == words
      else { throw AppError("Остановка разворота в \(name) показана не так: \(words)") }
    }
    // A failure on a volume, once the project is in place: the engine's words and the disk's.
    (engine.silent, engine.places, engine.noise) = (false, true, nil)
    let fails = "Том Docker harbor_pg уже есть и не пуст. Выберите для тома из выгрузки другое имя."
    engine.volumeFails = fails
    archive.sheet = nil
    archive.unpack(file)
    guard case .unpack(let volume) = archive.sheet else { throw AppError("Лист не открылся") }
    try await until { !volume.reading }
    let into = temp.appendingPathComponent("Work/harbor-ten").path
    volume.choose(into)
    volume.toggle("harbor_pg")
    volume.password = engine.password
    volume.start()
    for _ in 0..<3 where volume.phase == .running { try await until { volume.phase != .running } }
    engine.volumeFails = nil
    guard volume.phase == .form,
      volume.failure == fails + " " + placed((into as NSString).abbreviatingWithTildeInPath)
    else { throw AppError("Отказ на томе показан не так: \(volume.failure ?? "")") }
    engine.places = false
    // A failure the engine gave no words for says what the disk shows, too.
    engine.refusal = Unpack.silent
    archive.sheet = nil
    archive.unpack(file)
    guard case .unpack(let failed) = archive.sheet else { throw AppError("Лист не открылся") }
    try await until { !failed.reading }
    let target = temp.appendingPathComponent("Work/harbor-six").path
    failed.choose(target)
    failed.password = engine.password
    failed.start()
    try await until { failed.phase != .running }
    let shown = (target as NSString).abbreviatingWithTildeInPath
    guard failed.phase == .form,
      failed.failure == "Движок закончил, ничего не сказав. Папка \(shown) не тронута."
    else { throw AppError("Молчаливый отказ показан не так: \(failed.failure ?? "")") }
  }
}
