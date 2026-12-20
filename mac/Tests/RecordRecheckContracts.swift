import AppKit
import SwiftUI

extension NativeContracts {
  /// «Только запись» judges a record only on a survey read after the press, and edits made
  /// since the board's last survey of the same inventory make a new record; a record made now
  /// offers removal only when it says it is whole, was not cached, and is of this project;
  /// what the sheet shows is what it sends; the handoff unlocks the board when the
  /// whole-project sheet is not shown; a program's name is checked before the engine is asked;
  /// «Открыть» takes a record the engine lists from a folder used earlier.
  @MainActor static func testRecordRecheck(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: temp, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", Records.modelKey, Records.effortKey]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.removeObject(forKey: Records.modelKey)
    defaults.removeObject(forKey: Records.effortKey)
    let engine = TrimStub()
    let stub = RecordStub(trim: engine)
    let store = stub.store(temp)
    let (records, board) = (store.records, store.board)
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func ended() async throws {
      try await until { records.sheet?.phase != .running }
      try await Task.sleep(for: .milliseconds(40))
    }
    func runs() -> [[String]] {
      stub.calls.filter { $0.first == "record" && !$0.contains("--probe") }
    }
    func lastRun() -> [String]? { runs().last }
    func outcome() async throws {
      store.openRecord(harbor, outcome: true)
      guard records.sheet?.phase == .checking else {
        throw AppError("«Только запись» судила без нового чтения разбора")
      }
      try await until { records.sheet?.phase != .checking }
    }
    engine.gitFacts = ["untracked": 0]
    engine.record = [
      "file": stub.folder + "/Записки/harbor-2026-12-19.md", "at": Fixture.now,
      "title": "Harbor: приём платежей", "partial": false,
    ]
    store.openBoard(harbor)
    try await settled(board)

    // 1. Edits after the board's survey, in the same inventory: the press reads anew and the
    // old record is not current. A clean project's record still is.
    let surveys = engine.surveys()
    engine.gitFacts = ["untracked": 0, "changed": 4]
    try await outcome()
    guard engine.surveys() > surveys, records.sheet?.phase == .form,
      records.sheet?.offersRemoval == false
    else { throw AppError("Правки после разбора не заметила «Только запись»") }
    records.close()
    engine.gitFacts = ["untracked": 0]
    engine.tailsPace = 1500
    store.openRecord(harbor, outcome: true)
    try await NativeContracts.render(
      RecordSheetView(store: store, records: records),
      to: folder.appendingPathComponent("record-checking.png"), appearance: .darkAqua,
      size: NSSize(width: 560, height: 520))
    try await until { records.sheet?.phase != .checking }
    records.close()
    engine.tailsPace = 0
    try await outcome()
    guard case .done(_, true)? = records.sheet?.phase else {
      throw AppError("Чистый проект с текущей запиской не узнан")
    }
    records.close()
    // A read that fails makes a new record.
    engine.surveyFails = true
    try await outcome()
    guard records.sheet?.phase == .form,
      records.sheet?.note
        == "Проект не удалось прочитать заново, поэтому записка составляется заново."
    else { throw AppError("Сбой чтения разбора принят за свежий разбор") }
    records.close()
    engine.surveyFails = false
    engine.record = nil
    store.refreshBoard(harbor)
    try await settled(board)

    // 2. Removal only after a record that says it is whole, is not cached, is of this project.
    for (cached, unsaid, name) in [(true, false, "из кэша"), (false, true, "без partial")] {
      (stub.mode, stub.cached, stub.partialUnsaid) = (.written, cached, unsaid)
      try await outcome()
      records.start()
      try await ended()
      guard case .done? = records.sheet?.phase, records.sheet?.offersRemoval == false,
        lastRun()?.contains("--fresh") == true
      else { throw AppError("Удаление предложено после записки \(name)") }
      records.close()
    }
    (stub.cached, stub.partialUnsaid) = (false, false)
    store.openRecord(harbor)
    records.start()
    try await ended()
    guard lastRun()?.contains("--fresh") == false else {
      throw AppError("«Записка…» отказалась от кэша без нужды")
    }
    records.close()
    var foreign = Records.Sheet(
      project: harbor, outcome: true, sessions: false, provider: .claude, model: "sonnet",
      effort: "medium")
    foreign.phase = .done(
      RecordResult(file: "/x/Записки/atlas-2026-12-19.md", partial: false, cached: false),
      kept: false)
    guard !foreign.offersRemoval else { throw AppError("Записка другого проекта открыла удаление") }

    // 3. The logs line hidden while the survey is read anew: no run waits with the tick on.
    store.openRecord(harbor)
    guard records.sheet?.sessions == true else { throw AppError("Журналы не отмечены") }
    engine.tailsPace = 2000
    store.refreshBoard(harbor)
    try await until { board.desks["harbor"]?.reading == true }
    let count = runs().count
    records.start()
    guard !records.logsShown(harbor), runs().count == count, records.sheet?.phase == .form
    else { throw AppError("Запись ушла, пока разбор читался заново") }
    try await NativeContracts.render(
      RecordSheetView(store: store, records: records),
      to: folder.appendingPathComponent("record-form-reading.png"), appearance: .darkAqua,
      size: NSSize(width: 560, height: 520))
    try await settled(board)
    engine.tailsPace = 0
    // The provider was captured when the sheet opened; a change of the settings meanwhile
    // does not reach the run.
    defaults.set("codex", forKey: "agentProvider")
    records.start()
    try await ended()
    defaults.set("claude", forKey: "agentProvider")
    guard lastRun()?.contains("--sessions") == true,
      lastRun()?.suffix(6) == ["--provider", "claude", "--model", "sonnet", "--effort", "medium"]
    else { throw AppError("Запуск ушёл не с тем, что показывал лист: \(lastRun() ?? [])") }
    records.close()

    // 4. The handoff: the whole-project sheet that is never shown gives the board back.
    let said =
      "Лист удаления проекта не открылся. Откройте его кнопкой «Убрать целиком…» на разборе."
    stub.mode = .written
    try await outcome()
    records.start()
    try await ended()
    records.leave(store)
    records.dismissed()
    try await until { board.sheet?.kind == .whole }
    store.message = nil
    try await until { board.sheet == nil }
    try await until { store.message != nil }
    guard board.sheet == nil, store.message == said, store.boardIdle else {
      throw AppError("Непоказанный лист удаления оставил разбор запертым")
    }
    // Shown on the board, it stays; one that cannot open at all says so at once.
    try await outcome()
    records.start()
    try await ended()
    records.leave(store)
    records.dismissed()
    try await until { board.sheet?.kind == .whole }
    board.shown = board.sheet?.id
    try await Task.sleep(for: .milliseconds(3500))
    guard board.sheet?.kind == .whole else { throw AppError("Показанный лист удаления закрыт") }
    board.close()
    store.message = nil
    store.busy = "Идёт проверка"
    store.handOver(harbor)
    store.busy = nil
    guard board.sheet == nil, store.message == said else {
      throw AppError("Лист, который не открылся, не назван")
    }

    // 5. A program's name is checked before the engine is asked anything.
    await records.look()
    let asked = stub.calls.count
    await records.choose(program: "/opt/fixture/bin/qtarch")
    guard stub.calls.count == asked,
      records.probeFailure == "Это не QtArchitect: программа должна называться qt-architect."
    else { throw AppError("Программа с другим именем дошла до движка") }

    // 6. A record the engine lists from a folder used earlier opens; one not listed does not.
    let earlier = temp.appendingPathComponent("Старое/Записки")
    try fm.createDirectory(at: earlier, withIntermediateDirectories: true)
    let old = earlier.appendingPathComponent("atlas-2026-11-02.md")
    let stray = earlier.appendingPathComponent("lantern-2026-11-03.md")
    for file in [old, stray] { try Data("# x\n".utf8).write(to: file) }
    stub.listed = [
      [
        "name": "atlas\u{202E}", "project": "atlas", "root": Fixture.home + "/Work/atlas",
        "file": old.path, "at": Int(Fixture.now), "title": "Atlas", "partial": false,
        "in_inventory": true,
      ]
    ]
    await records.list()
    guard records.opens(old.path), !records.opens(stray.path),
      let row = records.listing?.records.first,
      RecordRow.line(row).hasPrefix("atlas · "),
      !RecordRow.line(row).unicodeScalars.contains(where: { $0.value == 0x202E })
    else { throw AppError("Записка из прежней папки не открывается или строка не очищена") }
    print(
      "«Только запись» judged only a survey read after the press; removal followed only a whole, uncached record of the project; the sheet sent what it showed; an unshown handoff gave the board back; a program's name was checked first; a record from an earlier folder opened."
    )
  }
}
