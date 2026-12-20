import AppKit
import SwiftUI

extension NativeContracts {
  /// What the review found in the records: a record is current only for a clean repository of
  /// its own read fresh, and never when its disk does not answer; the logs line is the
  /// survey's own count; quitting stops a record; a program that is not QtArchitect is refused
  /// in the engine's words; «Открыть» opens only a record in the records folder; the sheet
  /// hands over to the whole-project sheet through its dismissal; the model and effort sent
  /// are the pickers'; a stop is a stop however it came; the engine's other sentences show.
  @MainActor static func testRecordReview(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: temp, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", Records.modelKey, Records.effortKey]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("opus", forKey: "agentModel")
    defaults.removeObject(forKey: Records.modelKey)
    defaults.removeObject(forKey: Records.effortKey)

    // 1. Current only for a clean repository of its own, read fresh, with a known commit.
    func survey(_ git: [String: Any]?, _ record: [String: Any]?) throws -> Survey {
      var object: [String: Any] = ["groups": [Any](), "record": record ?? NSNull()]
      if let git { object["git"] = git }
      return try JSONDecoder.wire.decode(
        Survey.self, from: try JSONSerialization.data(withJSONObject: object))
    }
    let mark: [String: Any] = [
      "file": "/x/Записки/harbor.md", "at": 2000, "title": "T", "partial": false,
    ]
    let clean: [String: Any] = [
      "repository": true, "enclosing": NSNull(), "changed": 0, "untracked": 0,
      "last_commit_at": 1000,
    ]
    func with(_ change: [String: Any]) -> [String: Any] { clean.merging(change) { $1 } }
    let noGit =
      "Проект не под Git: изменился ли он после записки, узнать нельзя, поэтому записка составляется заново."
    let cases: [(String, Survey, Bool, Bool, String?)] = [
      ("чистый", try survey(clean, mark), true, true, nil),
      ("прочитан до перемены", try survey(clean, mark), false, false, nil),
      ("правки", try survey(with(["changed": 3]), mark), true, false, nil),
      ("новые файлы", try survey(with(["untracked": 2]), mark), true, false, nil),
      ("без коммитов", try survey(with(["last_commit_at": NSNull()]), mark), true, false, nil),
      ("коммит позже", try survey(with(["last_commit_at": 3000]), mark), true, false, nil),
      ("внутри чужого", try survey(with(["enclosing": "/x"]), mark), true, false, noGit),
      ("без Git", try survey(["repository": false], mark), true, false, noGit),
      (
        "диск молчит", try survey(clean, ["unknown": true, "file": "/x/Записки/harbor.md"]), true,
        false, "Записка есть, но её диск не отвечает."
      ),
    ]
    for (name, given, fresh, current, note) in cases {
      let judged = Records.judge(given, fresh: fresh)
      guard (judged.current != nil) == current, judged.note == note else {
        throw AppError("Свежесть записки решена не так: \(name)")
      }
    }

    let engine = TrimStub()
    let stub = RecordStub(trim: engine)
    let store = stub.store(temp)
    let records = store.records
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func ended() async throws {
      try await until { records.sheet?.phase != .running }
      try await Task.sleep(for: .milliseconds(40))
    }
    func lastRun() -> [String]? {
      stub.calls.last { $0.first == "record" && !$0.contains("--probe") }
    }
    store.openBoard(harbor)
    try await settled(store.board)

    // 2. The logs line is the survey's count of what a record would get, with the engine's
    // real kinds in the rows; none: no tick, one quiet line, no `--sessions`.
    let rows = store.board.desks["harbor"]?.survey?.groups.flatMap(\.rows) ?? []
    let kinds = Set(rows.compactMap(\.kind))
    guard kinds.isSuperset(of: ["claude-sessions", "codex-session"]), !kinds.contains("session-log")
    else { throw AppError("Фикстура не знает настоящих видов журналов: \(kinds)") }
    engine.logs = ["count": 0, "bytes": 0]
    store.refreshBoard(harbor)
    try await settled(store.board)
    store.openRecord(harbor)
    try await until { records.probe != nil }
    guard records.sheet?.sessions == false,
      RecordForm.sessions(store.board.desks["harbor"]?.survey?.logs) == nil
    else { throw AppError("Журналы предложены, хотя их нет") }
    stub.mode = .written
    records.start()
    try await ended()
    guard lastRun()?.contains("--sessions") == false,
      lastRun()?.suffix(4) == ["--model", "sonnet", "--effort", "medium"]
    else { throw AppError("Запуск без журналов или с чужой моделью: \(lastRun() ?? [])") }
    records.close()
    engine.logs = ["count": 3, "bytes": 372]

    // 4. The pickers' model and effort are kept apart from the agent's, and sent exactly.
    store.refreshBoard(harbor)
    try await settled(store.board)
    store.openRecord(harbor)
    records.pick(model: "haiku", effort: "low")
    guard defaults.string(forKey: Records.modelKey) == "haiku",
      defaults.string(forKey: Records.effortKey) == "low", AgentClient.model == "opus"
    else { throw AppError("Выбор модели записки не сохранён отдельно") }
    records.start()
    try await ended()
    guard lastRun()?.suffix(6) == ["--provider", "claude", "--model", "haiku", "--effort", "low"]
    else { throw AppError("Запуск ушёл не с той моделью: \(lastRun() ?? [])") }
    records.close()
    let again = RecordStub(trim: engine).store(temp).records
    guard again.model == "haiku", again.effort == "low" else {
      throw AppError("Выбор модели записки не пережил запуск")
    }
    records.model = "sonnet"
    records.effort = "medium"
    defaults.removeObject(forKey: Records.modelKey)
    defaults.removeObject(forKey: Records.effortKey)

    // 3. Quitting during a record stops it as «Остановить» does, and waits for the engine.
    stub.mode = .hang
    store.openRecord(harbor)
    guard !store.boardIdle else { throw AppError("Под открытым листом записки разбор свободен") }
    records.start()
    try await until { records.sheet?.waited == "30" }
    let (note, written) = (store.settled.notes["harbor"], stub.listed.count)
    var quit = false
    guard Ending.wait(store, then: { quit = true }) else {
      throw AppError("Выход не подождал записку")
    }
    try await until { quit }
    guard quit, records.sheet?.phase == .stopped, store.settled.notes["harbor"] == note,
      stub.listed.count == written
    else { throw AppError("Выход оставил записку идти") }
    records.close()
    guard !Ending.wait(store, then: {}), store.boardIdle else {
      throw AppError("Выход ждёт, хотя ничего не идёт")
    }

    // A stop comes back as `cancelled` also when the sheet did not ask for it; QtArchitect's
    // error is among the steps; another kind of failure shows the engine's sentence.
    stub.mode = .cancelled
    stub.trouble = "Не прочитан журнал сессии:\nдоступ закрыт."
    store.openRecord(harbor)
    records.start()
    try await until { records.sheet?.steps.contains { $0.hasPrefix("Ошибка") } == true }
    guard records.sheet?.steps.contains("Ошибка: Не прочитан журнал сессии: доступ закрыт.") == true
    else { throw AppError("Ошибка QtArchitect не показана: \(records.sheet?.steps ?? [])") }
    try await ended()
    guard records.sheet?.phase == .stopped else {
      throw AppError("Остановка не названа остановкой")
    }
    records.close()
    stub.trouble = nil
    stub.mode = .failed(kind: "unwritten", said: "QtArchitect не записал файл. Повторите.")
    store.openRecord(harbor)
    records.start()
    try await ended()
    guard records.sheet?.phase == .failed("QtArchitect не записал файл. Повторите.") else {
      throw AppError("Отказ нового вида показан не так")
    }
    records.close()

    try await testRecordProgramAndOpen(store, stub, temp: temp)
    try await testRecordHandoffs(store, stub, engine)
    print(
      "A record was current only when clean, fresh and of its own repository; the logs line was the survey's; quitting stopped a record; a wrong program was refused in the engine's words; «Открыть» opened only a record; both handoffs went through the dismissal."
    )
  }
}
