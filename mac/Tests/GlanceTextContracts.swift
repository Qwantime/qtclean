import Foundation

extension NativeContracts {
  /// The model's words are untrusted: one line each, bounded, at most three things to look at,
  /// an answer over 64 KB a failure; a kept file with a wild figure shows a sane one and one
  /// that does not read is removed. The stream is read in pieces that may cut an escape or a
  /// key in two, a summary that never closes shows what came, and a fast stream is given at
  /// most every interval. A request cancelled mid-stream claims nothing and writes nothing;
  /// one whose result came before the cancel has its cost written.
  @MainActor static func testGlanceText() async throws {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }

    // 6. Control characters, a reversed direction, lines and length.
    let long = String(repeating: "Очень длинная сводка. ", count: 100)
    let raw: [String: Any] = [
      "state": "active", "summary": "Первая\nвторая\u{202E}перевёрнутая\u{0007} " + long,
      "outcome": "keep",
      "groups": [
        ["id": "rebuild", "cut": "none", "rows": [String](), "why": String(repeating: "я", count: 500)]
      ],
      "look": ["Смотрите\u{2028}сюда.", "Смотрите\u{2028}сюда.", "Третье.", "Четвёртое.", "Пятое."],
    ]
    let answer = try GlanceAnswer.strict(try JSONSerialization.data(withJSONObject: raw))
    let lines = CharacterSet.newlines.union(.controlCharacters)
    guard answer.summary.count == 600, answer.summary.hasPrefix("Первая вторая перевёрнутая"),
      answer.summary.unicodeScalars.allSatisfy({ !lines.contains($0) && $0.value != 0x202E }),
      answer.groups[0].why.count == 200,
      answer.look == ["Смотрите сюда.", "Смотрите сюда.", "Третье."]
    else { throw AppError("Слова модели не стали одной строкой в границах: \(answer.look)") }
    var huge = raw
    huge["summary"] = String(repeating: "ж", count: 70_000)
    guard (try? GlanceAnswer.strict(try JSONSerialization.data(withJSONObject: huge))) == nil else {
      throw AppError("Ответ больше 64 КБ принят")
    }
    // A kept file with a wild figure, and one that does not read.
    let memory = GlanceMemory(
      key: "k", composition: "c", guide: "g", provider: "claude", model: "opus", effort: "low",
      at: 1, seconds: 1e300, answer: answer, judged: [], dropped: 0)
    memory.save(dir, project: "harbor")
    guard GlanceMemory.load(dir, project: "harbor")?.shownSeconds == 3600 else {
      throw AppError("Время из сохранённого файла показано без границ")
    }
    let broken = GlanceMemory.file(dir, project: "atlas")
    try Data("{\"key\": 1".utf8).write(to: broken)
    guard GlanceMemory.load(dir, project: "atlas") == nil, !fm.fileExists(atPath: broken.path)
    else { throw AppError("Испорченный файл разбора остался") }

    // 12. The stream: a key and an escape cut in two, a summary that never closes.
    var summary = ClaudeStream.Summary()
    for piece in [#"{"state":"active","summ"#, #"ary": "Да\"#, #""ёт\u04"#, "3a ко", "нец"] {
      _ = summary.add(piece)
    }
    guard summary.text == "Да\"ётк конец" else {
      throw AppError("Сводка из рваного потока прочитана не так: \(summary.text ?? "нет")")
    }
    func event(_ piece: String) throws -> Data {
      try JSONSerialization.data(withJSONObject: [
        "type": "stream_event",
        "event": [
          "type": "content_block_delta", "index": 0,
          "delta": ["type": "input_json_delta", "partial_json": piece],
        ],
      ])
    }
    let reading = ClaudeStream.Reading(every: 60)
    let first = reading.take(try event(#"{"summary":"Раз"#))
    let held = reading.take(try event(" два"))
    guard first == "Раз", held == nil, reading.rest() == "Раз два", reading.rest() == nil else {
      throw AppError("Поток отдал сводку чаще, чем можно, или потерял её конец")
    }

    // 2. A request cancelled mid-stream: the program is ended, nothing is claimed or written.
    let cli = dir.appendingPathComponent("claude")
    try Data(fakeClaude.utf8).write(to: cli)
    try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: cli.path)
    AgentClient.executable = cli
    defer { AgentClient.executable = nil }
    let texts = GlanceStub.texts
    func question(_ model: String, _ ledger: URL) -> GlanceQuestion {
      GlanceQuestion(
        brief: TrimStub.brief("harbor"), guide: texts.guide, schema: texts.schema,
        provider: .claude, model: model, effort: "low", ledger: ledger)
    }
    let heard = Heard()
    let quiet = dir.appendingPathComponent("slow.jsonl")
    let slow = Task { try await AgentClient.glance(question("slow", quiet)) { heard.add($0) } }
    try await until { !heard.pieces.isEmpty }
    slow.cancel()
    switch await slow.result {
    case .failure(let error) where error is CancellationError: break
    default: throw AppError("Прерванный запрос не сказал, что прерван")
    }
    guard heard.pieces == ["Медленно"], UsageLedger(quiet).entries.isEmpty else {
      throw AppError("Прерванный запрос что-то записал")
    }
    // The result came, then the program lingered: the cancel ends it, its cost is written.
    let paid = dir.appendingPathComponent("linger.jsonl")
    let linger = Task { try await AgentClient.glance(question("linger", paid)) { _ in } }
    try await until { !UsageLedger(paid).entries.isEmpty }
    linger.cancel()
    _ = await linger.result
    guard UsageLedger(paid).entries.count == 1, UsageLedger(paid).entries[0].source == "triage"
    else { throw AppError("Стоимость ответа не записана до отмены") }
    print(
      "The model's words became bounded single lines, a wild kept file was tamed or removed, the stream survived cut escapes and never-closing text at a bounded pace, and a cancel claimed nothing but kept a paid line."
    )
  }
}
