import AppKit
import SwiftUI

extension NativeContracts {
  /// A program that is not QtArchitect is refused in the engine's words and nothing changes;
  /// the settings read «найден» only on the probe's word; «Открыть» opens only a regular `.md`
  /// file inside the records folder; text from outside is one bounded line.
  @MainActor static func testRecordProgramAndOpen(_ store: Store, _ stub: RecordStub, temp: URL)
    async throws
  {
    let records = store.records
    let fm = FileManager.default
    await records.look()
    let found = RecordSettings.found(records)
    await records.choose(program: "/opt/fixture/bin/qtarch")
    guard records.probeFailure == "Это не QtArchitect: программа должна называться qt-architect.",
      records.probe?.path == "/opt/fixture/bin/qt-architect",
      RecordSettings.found(records) == found + ". " + records.probeFailure!
    else { throw AppError("Программа с другим именем принята: \(records.probeFailure ?? "")") }
    await records.choose(program: "/tmp/impostor/qt-architect")
    guard records.probeFailure == "Это не QtArchitect: программа ответила иначе.",
      records.probe?.path == "/opt/fixture/bin/qt-architect"
    else { throw AppError("Самозванец принят за QtArchitect") }
    guard RecordSettings.accepts(URL(fileURLWithPath: "/opt/bin/qt-architect")),
      !RecordSettings.accepts(URL(fileURLWithPath: "/opt/bin/qtarch")),
      RecordSettings.accepts(URL(fileURLWithPath: "/opt/bin", isDirectory: true))
    else { throw AppError("Окно выбора пропускает не только qt-architect") }
    stub.found = false
    stub.warning = "Путь к QtArchitect в настройках не прочитан."
    await records.look()
    guard RecordSettings.found(records).hasPrefix("не найден"),
      RecordSettings.found(records).hasSuffix("Путь к QtArchitect в настройках не прочитан.")
    else { throw AppError("«найден» без слова пробы: \(RecordSettings.found(records))") }
    stub.found = true
    stub.warning = nil
    await records.look()

    // 7. «Открыть»: only a regular .md file inside the records folder by its real path.
    let shelf = temp.appendingPathComponent("Записки")
    let away = temp.appendingPathComponent("elsewhere")
    for dir in [shelf, away, shelf.appendingPathComponent("folder.md")] {
      try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    }
    let record = shelf.appendingPathComponent("harbor-2026-12-19.md")
    let text = shelf.appendingPathComponent("harbor.txt")
    let outside = away.appendingPathComponent("atlas.md")
    for file in [record, text, outside] { try Data("# x\n".utf8).write(to: file) }
    let link = shelf.appendingPathComponent("link.md")
    try fm.createSymbolicLink(at: link, withDestinationURL: outside)
    let shelfPath = shelf.path
    guard Records.openable(record.path, in: shelfPath), !Records.openable(text.path, in: shelfPath),
      !Records.openable(outside.path, in: shelfPath), !Records.openable(link.path, in: shelfPath),
      !Records.openable(shelf.appendingPathComponent("folder.md").path, in: shelfPath),
      !Records.openable(record.path, in: nil)
    else { throw AppError("«Открыть» открыл не записку из папки записок") }

    // 8. Text from outside: one bounded line; a state not known is not shown as it came.
    let title = "Заголовок\nс переводом\u{202E} строки " + String(repeating: "ж", count: 300)
    guard let line = RecordWords.line(title), line.count == 200,
      !line.contains("\n"), !line.unicodeScalars.contains(where: { $0.value == 0x202E }),
      RecordWords.state("dormant") == "состояние не названо", RecordWords.line("  \n ") == nil
    else { throw AppError("Текст QtArchitect не стал одной строкой") }
    let listed = try JSONDecoder.wire.decode(
      RecordListing.self,
      from: Data(
        #"{"folder":"/x","warning":"Указатель повреждён.","records":[{"name":"harbor","project":"harbor","root":"/r","file":"/x/a.md","at":1,"title":"T","partial":false,"unknown":true}]}"#
          .utf8))
    guard listed.records.first?.unknown == true, listed.warning == "Указатель повреждён." else {
      throw AppError("Записка с молчащим диском прочитана не так")
    }
  }

  /// «Убрать проект с этого Mac…» hands over to the whole-project sheet only once the record's
  /// sheet is gone: after a record made now and after a current one shown; never after a
  /// partial one or one whose disk does not answer.
  @MainActor static func testRecordHandoffs(_ store: Store, _ stub: RecordStub, _ engine: TrimStub)
    async throws
  {
    let (records, board) = (store.records, store.board)
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func ended() async throws {
      try await until { records.sheet?.phase != .running }
      try await Task.sleep(for: .milliseconds(40))
    }
    func handOver() async throws {
      records.leave(store)
      guard records.sheet == nil, board.sheet == nil else {
        throw AppError("Лист проекта открылся раньше, чем ушёл лист записки")
      }
      records.dismissed()
      try await until { board.sheet?.kind == .whole }
      guard board.sheet?.kind == .whole, board.sheet?.project.id == "harbor" else {
        throw AppError("Лист удаления проекта не открылся после записки")
      }
      board.close()
    }
    stub.mode = .written
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    records.start()
    try await ended()
    try await handOver()

    engine.gitFacts = ["untracked": 0]
    engine.record = [
      "file": stub.folder + "/Записки/harbor-2026-12-19.md", "at": Fixture.now,
      "title": "Harbor: приём платежей", "partial": false,
    ]
    store.refreshBoard(harbor)
    try await settled(board)
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    guard case .done(_, true)? = records.sheet?.phase else {
      throw AppError("Текущая записка не показана")
    }
    try await handOver()

    // No handoff after a partial record, nor on a record whose disk does not answer.
    engine.record = nil
    store.refreshBoard(harbor)
    try await settled(board)
    stub.mode = .partial
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    records.start()
    try await ended()
    records.leave(store)
    guard records.sheet != nil, records.handoff == nil else {
      throw AppError("Удаление предложено без полной записки")
    }
    records.close()
    engine.record = ["unknown": true, "file": stub.folder + "/Записки/harbor-2026-12-19.md"]
    store.refreshBoard(harbor)
    try await settled(board)
    store.openRecord(harbor, outcome: true)
    try await until { records.sheet?.phase != .checking }
    guard records.sheet?.phase == .form,
      records.sheet?.note == "Записка есть, но её диск не отвечает.",
      records.sheet?.offersRemoval == false
    else { throw AppError("Записка с молчащим диском сочтена текущей") }
    records.close()
    (engine.gitFacts, engine.record) = ([:], nil)
  }
}
