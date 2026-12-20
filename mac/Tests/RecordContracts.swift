import AppKit
import SwiftUI

extension NativeContracts {
  /// «Записка» through a stubbed engine: the sheet's four lines and the tick that gives the
  /// session logs; the run carries the settings' model and effort; progress moves the sheet; a
  /// stop claims no record; the result's figures, the partial mark, the ledger line and the
  /// settled mark; the missing program and choosing one; «Только запись» offers removal only
  /// after a whole record; the page lists, searches and stands empty; and the screens.
  @MainActor static func testRecords(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = [
      "agentProvider", "agentModel", "agentEffort", Records.modelKey, Records.effortKey,
    ]
    /// The last run of `record`, without the probes and the listings.
    func lastRun() -> [String]? {
      stub.calls.last { $0.first == "record" && !$0.contains("--probe") }
    }
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("opus", forKey: "agentModel")
    defaults.set("xhigh", forKey: "agentEffort")
    // The record's own choice, the first time: sonnet at medium, whatever the agent's is.
    defaults.removeObject(forKey: Records.modelKey)
    defaults.removeObject(forKey: Records.effortKey)
    let engine = TrimStub()
    let stub = RecordStub(trim: engine)
    let store = stub.store(temp)
    let records = store.records
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let sheetSize = NSSize(width: 620, height: 560)
    func render(_ name: String) async throws {
      try await NativeContracts.render(
        RecordSheetView(store: store, records: records), to: shot(name), appearance: .darkAqua,
        size: sheetSize)
    }
    func ended() async throws {
      try await until { records.sheet?.phase != .running }
      try await Task.sleep(for: .milliseconds(40))
    }
    store.openBoard(harbor)
    try await settled(store.board)
    let survey = store.board.desks["harbor"]?.survey

    // The sheet: four lines of what is read, the logs ticked, the model and the file.
    store.openRecord(harbor)
    try await until { records.probe != nil }
    let lines = RecordForm.lines(survey)
    guard records.sheet?.phase == .form, records.sheet?.sessions == true,
      lines.map(\.title) == [
        "Код под Git", "Документы и заметки, также игнорируемые и скрытые", "История Git",
      ],
      lines.map(\.detail) == [
        Wording.size(310_000_000), "новых файлов: 5", Wording.size(1_900_000_000),
      ],
      RecordForm.sessions(survey?.logs)
        == "Журналы сессий агентов: 3 журнала, " + Wording.size(372),
      records.model == "sonnet", records.effort == "medium"
    else { throw AppError("Форма записки прочитала проект не так: \(lines)") }
    // The form at the sheet's smallest size, and whole.
    for (name, size) in [
      ("record-form", NSSize(width: 560, height: 520)),
      ("record-form-whole", NSSize(width: 620, height: 760)),
    ] {
      try await NativeContracts.render(
        RecordSheetView(store: store, records: records), to: shot(name), appearance: .darkAqua,
        size: size)
    }

    // The tick decides `--sessions`; the run carries the settings' provider, model, effort.
    records.setSessions(false)
    stub.mode = .refused("Папка записок лежит внутри проекта. Выберите другую в настройках.")
    records.start()
    try await ended()
    let scope = try store.scopeArgs(harbor) + ["--config", temp.path]
    guard lastRun() == ["record"] + scope + [
      "--provider", "claude", "--model", "sonnet", "--effort", "medium",
    ],
      records.sheet?.phase
        == .failed("Папка записок лежит внутри проекта. Выберите другую в настройках.")
    else { throw AppError("Запуск записки ушёл не так: \(lastRun() ?? [])") }
    records.setSessions(true)
    guard records.sheet?.sessions == false else {
      throw AppError("Галочка сменилась после запуска")
    }
    records.close()

    // Progress moves the sheet, and a stop claims no record.
    stub.mode = .hang
    store.openRecord(harbor)
    records.start()
    try await until { records.sheet?.waited == "30" }
    guard lastRun()?.contains("--sessions") == true else {
      throw AppError("Журналы не отданы, хотя галочка стоит")
    }
    guard
      records.sheet?.steps == [
        "Снимок проекта", "История Git", "Документы и заметки", "Журналы сессий", "Модель читает",
      ], records.sheet?.tools == 2,
      RecordProgress.word("Модель читает", records.sheet!)
        == "Модель читает: 2 обращения, ждёт ответа 30 с"
    else { throw AppError("Ход записки не дошёл до листа: \(records.sheet?.steps ?? [])") }
    try await render("record-running")
    records.stop()
    try await ended()
    let ledger = UsageLedger(temp.appendingPathComponent("usage.jsonl"))
    guard records.sheet?.phase == .stopped, store.settled.notes["harbor"] == nil,
      ledger.entries.isEmpty, stub.listed.isEmpty
    else { throw AppError("Остановленная записка что-то объявила") }
    records.close()

    // A whole record: its figures, the ledger line, the settled mark.
    stub.mode = .written
    store.openRecord(harbor)
    records.start()
    try await ended()
    guard case .done(let result, false)? = records.sheet?.phase,
      RecordDone.figures(result, records.sheet!) == [
        "Проект: на паузе", "30 утверждений со ссылками, отброшено 0, предположений: 2",
        "4 карточки · 35 с · " + UsageLedger.money(0.2045),
      ], result.partial == false, records.sheet?.offersRemoval == false
    else {
      throw AppError("Итог записки прочитан не так: \(String(describing: records.sheet?.phase))")
    }
    try await until { store.settled.notes["harbor"] != nil && records.listing?.records.count == 1 }
    let spent = UsageLedger(temp.appendingPathComponent("usage.jsonl")).entries
    guard store.settled.notes["harbor"]?.what == "записан", spent.count == 1,
      spent[0].source == "record", spent[0].model == "claude-opus-5-5", spent[0].costUsd == 0.2045,
      spent[0].effort == "medium", spent[0].millis == 35_200
    else { throw AppError("Записка не отмечена или расход не записан: \(spent)") }
    try await render("record-done")
    records.close()

    // «Только запись»: after a partial record removal is not offered; after a whole one it is.
    stub.mode = .partial
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    guard records.sheet?.phase == .form else {
      throw AppError("«Только запись» без записки не открыла форму")
    }
    records.start()
    try await ended()
    guard case .done(let partial, _)? = records.sheet?.phase, partial.partial == true,
      records.sheet?.offersRemoval == false,
      RecordDone.partial(partial).hasPrefix("Записка неполная: отброшено 3 утверждения")
    else { throw AppError("После неполной записки удаление предложено само") }
    try await render("record-partial")
    records.close()
    stub.mode = .written
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    records.start()
    try await ended()
    guard records.sheet?.offersRemoval == true else {
      throw AppError("После полной записки удаление не предложено")
    }
    records.close()
    // A current record is shown, not made again; an older one is made anew.
    engine.gitFacts = ["untracked": 0]
    engine.record = [
      "file": stub.folder + "/Записки/harbor-2026-12-19.md", "at": Fixture.now,
      "title": "Harbor: приём платежей и его наследство", "partial": false,
    ]
    store.refreshBoard(harbor)
    try await settled(store.board)
    let calls = stub.calls.count
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    try await Task.sleep(for: .milliseconds(100))
    guard case .done(_, true)? = records.sheet?.phase, records.sheet?.offersRemoval == true,
      !stub.calls.dropFirst(calls).contains(where: { !$0.contains("--probe") })
    else { throw AppError("Свежая записка не показана сразу") }
    records.close()
    engine.record?["at"] = Fixture.now - 30 * 86400
    store.refreshBoard(harbor)
    try await settled(store.board)
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    guard records.sheet?.phase == .form else {
      throw AppError("Записка старше последнего коммита принята за свежую")
    }
    records.close()
    engine.gitFacts = [:]
    engine.record = nil

    // A failure: the engine's sentence, and what it cost still goes to the ledger.
    stub.mode = .failed(kind: "limit", said: "Достигнут лимит подписки. Повторите позже.")
    store.openRecord(harbor)
    records.start()
    try await ended()
    guard records.sheet?.phase == .failed("Достигнут лимит подписки. Повторите позже."),
      UsageLedger(temp.appendingPathComponent("usage.jsonl")).entries.count == 4
    else { throw AppError("Отказ записки показан не так") }
    records.close()

    try await testRecordProgram(store, stub, folder: folder)
    try await testRecordsPage(store, stub, folder: folder)
    try await testRecordReview(folder: folder)
    try await testRecordRecheck(folder: folder)
    print(
      "The record's sheet read four lines and its tick, ran with the pickers' model and effort, moved with progress, claimed nothing on a stop, showed its figures, partial mark, ledger line and settled mark, and «Только запись» offered removal only after a whole record."
    )
  }

  /// No QtArchitect: the sheet says what is missing; choosing a program saves it through the
  /// engine.
  @MainActor static func testRecordProgram(_ store: Store, _ stub: RecordStub, folder: URL)
    async throws
  {
    let records = store.records
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    stub.found = false
    store.openRecord(harbor)
    try await until { records.probe?.found == false }
    try await NativeContracts.render(
      RecordSheetView(store: store, records: records),
      to: folder.appendingPathComponent("record-missing.png"), appearance: .darkAqua,
      size: NSSize(width: 620, height: 460))
    await records.choose(program: "/opt/fixture/bin/qt-architect")
    guard records.probe?.found == true,
      stub.calls.last?.suffix(2) == ["--program", "/opt/fixture/bin/qt-architect"],
      RecordSettings.found(records) == "найден: 0.3.0, /opt/fixture/bin/qt-architect"
    else { throw AppError("Выбранная программа не сохранена: \(stub.calls.last ?? [])") }
    records.close()
  }

  /// «Записки»: the records newest first, a search by title and project, the empty page.
  @MainActor static func testRecordsPage(_ store: Store, _ stub: RecordStub, folder: URL)
    async throws
  {
    let records = store.records
    stub.listed = [
      [
        "name": "harbor", "project": "harbor", "root": TrimStub.root,
        "file": stub.folder + "/Записки/harbor-2026-12-19.md", "at": Int(Fixture.now),
        "title": "Harbor: приём платежей и его наследство", "state": "paused", "cards": 4,
        "kept": 30, "dropped": 0, "partial": false, "model": "claude-opus-5-5",
        "cost_usd": 0.2045, "in_inventory": true,
      ],
      [
        "name": "atlas", "project": "atlas", "root": Fixture.home + "/Work/atlas",
        "file": stub.folder + "/Записки/atlas-2026-12-02.md", "at": Int(Fixture.now - 17 * 86400),
        "title": "Atlas: поиск по каталогу", "state": "finished", "cards": 6, "kept": 41,
        "dropped": 5, "partial": true, "model": "claude-opus-5-5", "cost_usd": 0.31,
        "in_inventory": true,
      ],
      [
        "name": "lantern", "project": "lantern", "root": Fixture.home + "/Work/lantern",
        "file": stub.folder + "/Записки/lantern-2026-11-20.md",
        "at": Int(Fixture.now - 29 * 86400), "title": "Lantern: прототип редактора карт",
        "state": "abandoned", "cards": 3, "kept": 18, "dropped": 0, "partial": false,
        "model": "claude-sonnet-5", "cost_usd": 0.12, "in_inventory": false,
      ],
    ]
    await records.list()
    let listed = records.listing?.records ?? []
    guard listed.count == 3, RecordsPage.found(listed, "atlas").map(\.name) == ["atlas"],
      RecordsPage.found(listed, "РЕДАКТОР").map(\.name) == ["lantern"],
      RecordRow.line(listed[2]).hasPrefix("lantern · проекта нет на этом Mac · "),
      store.records.listing?.folder == stub.folder + "/Записки",
      stub.calls.last == ["records", "--config", store.folder.path] + (try store.savedScope())
    else { throw AppError("Страница записок прочитана не так: \(listed.map(\.name))") }
    for (name, size) in [
      ("records", NSSize(width: 1160, height: 740)),
      ("records-narrow", NSSize(width: 730, height: 490)),
    ] {
      try await render(
        Inventory(store: store, destination: .records),
        to: folder.appendingPathComponent(name + ".png"), appearance: .darkAqua, size: size)
    }
    stub.listed = []
    await records.list()
    try await render(
      Inventory(store: store, destination: .records),
      to: folder.appendingPathComponent("records-empty.png"), appearance: .darkAqua,
      size: NSSize(width: 1160, height: 740))
    try await render(
      SettingsView(store: store, tab: .data),
      to: folder.appendingPathComponent("settings-data.png"), appearance: .darkAqua,
      size: NSSize(width: 640, height: 520))
  }
}
