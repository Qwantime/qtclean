import AppKit
import SwiftUI

/// The summary's pieces as a client reports them, from its reading thread.
final class Heard: @unchecked Sendable {
  private let lock = NSLock()
  private var all: [String] = []
  func add(_ piece: String) {
    lock.lock()
    all.append(piece)
    lock.unlock()
  }
  var pieces: [String] {
    lock.lock()
    defer { lock.unlock() }
    return all
  }
}

extension NativeContracts {
  /// The client with a stand-in for Claude Code: the quick look's request carries the brief on
  /// stdin, the guide as the system prompt, the schema, the model and effort `low`, reads the
  /// summary as it grows and leaves one ledger line under `triage`; the other one-shot
  /// requests run at the settings' effort.
  @MainActor static func testGlanceClient() async throws {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }
    let cli = dir.appendingPathComponent("claude")
    try Data(fakeClaude.utf8).write(to: cli)
    try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: cli.path)
    AgentClient.executable = cli
    defer { AgentClient.executable = nil }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", "agentEffort"]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("sonnet", forKey: "agentModel")
    defaults.set("xhigh", forKey: "agentEffort")
    func argv() throws -> [String] {
      let data = try Data(contentsOf: dir.appendingPathComponent("argv"))
      return String(decoding: data, as: UTF8.self)
        .split(separator: "\0", omittingEmptySubsequences: false).dropLast().map(String.init)
    }
    func value(_ flag: String) throws -> String? {
      let args = try argv()
      return args.firstIndex(of: flag).map { args[$0 + 1] }
    }
    let heard = Heard()
    let texts = GlanceStub.texts
    let ledger = dir.appendingPathComponent("usage.jsonl")
    let question = GlanceQuestion(
      brief: TrimStub.brief("harbor"), guide: texts.guide, schema: texts.schema,
      provider: .claude, model: "sonnet", effort: "low", ledger: ledger)
    let reply = try await AgentClient.glance(question) { heard.add($0) }
    let full = "В работе: последний коммит позавчера. Советую сжать проект."
    let stdin = try String(contentsOf: dir.appendingPathComponent("stdin"), encoding: .utf8)
    guard try value("--system-prompt") == texts.guide, try value("--effort") == "low",
      try value("--model") == "sonnet", try value("--json-schema") == texts.schema,
      try value("--output-format") == "stream-json",
      try argv().contains("--include-partial-messages"), try argv().contains("--verbose"),
      stdin == question.brief
    else { throw AppError("Запрос быстрого разбора ушёл не так: \(try argv().prefix(14))") }
    let pieces = heard.pieces
    guard pieces.count >= 2, pieces.last == full,
      zip(pieces, pieces.dropFirst()).allSatisfy({ $1.hasPrefix($0) && $1.count > $0.count }),
      try GlanceAnswer.strict(reply.answer).summary == full
    else { throw AppError("Сводка из потока не росла: \(pieces)") }
    let lines = UsageLedger(ledger).entries
    guard lines.count == 1, lines[0].source == "triage", lines[0].model == "sonnet",
      lines[0].effort == "low", lines[0].costUsd == 0.031
    else { throw AppError("Расход быстрого разбора записан не так: \(lines)") }
    // An answer outside the schema is a failure, not a guess.
    let odd = Data(#"{"state":"active","summary":"Да.","outcome":"wipe","groups":[],"look":[]}"#.utf8)
    guard (try? GlanceAnswer.strict(odd)) == nil else {
      throw AppError("Ответ вне схемы принят")
    }

    // The other one-shot requests run at the settings' effort, with QtClean's short prompt.
    let advice = try await FindingAdvisor.ask("Для чего это нужно проекту?")
    guard advice.assessment == "Кэш сборки.", try value("--effort") == "xhigh",
      try value("--output-format") == "json",
      try value("--system-prompt")?.hasPrefix("Ты работаешь внутри приложения QtClean") == true
    else { throw AppError("Вопрос к находке ушёл не с усилием настроек: \(try argv())") }
    let decided = try await AgentOperator.reply("Проверь выбор.")
    guard decided.summary == "Проверено.", try value("--effort") == "xhigh" else {
      throw AppError("Проверка операций ушла не с усилием настроек")
    }
    print(
      "The client sent the brief with the guide, the schema, the model and effort low, read the summary as it grew, left one triage line; the other requests ran at the settings' effort."
    )
  }

  /// A summary that arrives in pieces shows growing; a failure shows the client's words and is
  /// asked again; the screens of the quick look.
  @MainActor static func testGlanceStream(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let defaults = UserDefaults.standard
    let keys = ["agentProvider", "agentModel", Glance.setting]
    let before = keys.map { defaults.object(forKey: $0) }
    defer { for (key, value) in zip(keys, before) { defaults.set(value, forKey: key) } }
    defaults.set("claude", forKey: "agentProvider")
    defaults.set("opus", forKey: "agentModel")
    defaults.removeObject(forKey: Glance.setting)
    let engine = TrimStub()
    let store = engine.store(temp)
    let model = GlanceStub()
    model.attach(store)
    let (glance, board) = (store.glance, store.board)
    let atlas = store.index.projects.first { $0.id == "atlas" }!
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }

    // The summary grows as it arrives, and the card shows it while the model writes.
    model.pieces = [
      "На паузе:", "На паузе: две недели без коммитов,",
      "На паузе: две недели без коммитов, всё отправлено.",
    ]
    model.pace = 250
    model.holding = true
    store.openBoard(atlas)
    try await settled(board, "atlas")
    glance.open(atlas)
    var seen: [String] = []
    for _ in 0..<400 where seen.count < model.pieces.count {
      if let piece = glance.cards["atlas"]?.partial, piece != seen.last { seen.append(piece) }
      try await Task.sleep(for: .milliseconds(10))
    }
    guard seen == model.pieces, glance.cards["atlas"]?.asking == true else {
      throw AppError("Сводка не росла по мере ответа: \(seen)")
    }
    try await render(
      Inventory(store: store, destination: .project("atlas")), to: shot("project-board-thinking"),
      appearance: .darkAqua, size: NSSize(width: 1160, height: 740))
    model.release()
    try await until { glance.cards["atlas"]?.memory != nil }

    // A failure: the client's words, the answer kept, and «Повторить» asks again.
    let words = "Достигнут лимит подписки Claude. Повторите вопрос позже."
    model.pieces = []
    model.failure = words
    glance.refresh(atlas)
    try await until { glance.cards["atlas"]?.failure != nil }
    guard glance.cards["atlas"]?.failure == words, glance.cards["atlas"]?.asking == false,
      glance.cards["atlas"]?.memory?.answer == GlanceStub.atlas
    else { throw AppError("Отказ модели показан не так") }
    try await render(
      Inventory(store: store, destination: .project("atlas")),
      to: shot("project-board-glance-failed"), appearance: .darkAqua,
      size: NSSize(width: 1160, height: 740))
    let count = model.questions.count
    glance.refresh(atlas)
    try await until {
      glance.cards["atlas"]?.asking == false && glance.cards["atlas"]?.failure == nil
    }
    guard model.questions.count == count + 1 else { throw AppError("«Повторить» не спросил модель") }

    // The proposal on the board: an answer kept on disk shows at once, with the model's words
    // under the groups and the rows it proposes marked.
    store.openBoard(harbor)
    try await settled(board)
    guard let survey = board.desks["harbor"]?.survey else { throw AppError("Нет разбора harbor") }
    GlanceStub.kept(GlanceStub.harbor, "harbor", survey, model: "opus", seconds: 9.2)
      .save(temp, project: "harbor")
    let asking = model.questions.count
    glance.open(harbor)
    guard glance.cards["harbor"]?.memory?.seconds == 9.2, glance.cards["harbor"]?.stale == nil
    else { throw AppError("Сохранённый разбор не показан сразу") }
    for group in ["backups", "local"] { board.fold(group, in: "harbor") }
    try await render(
      Inventory(store: store, destination: .project("harbor")), to: shot("project-board-proposal"),
      appearance: .darkAqua, size: NSSize(width: 1160, height: 1640))
    try await render(
      Inventory(store: store, destination: .project("harbor")),
      to: shot("project-board-proposal-narrow"), appearance: .darkAqua,
      size: NSSize(width: 730, height: 640))
    guard model.questions.count == asking else { throw AppError("Сохранённый разбор спросил модель") }

    // The project changed: the kept answer stays, marked, while the new one is asked.
    for group in ["backups", "local"] { board.fold(group, in: "harbor") }
    engine.changes["l-output"] = ("held", "Файл открыт работающим процессом: render.")
    model.holding = true
    store.refreshBoard(harbor)
    try await settled(board)
    glance.open(harbor)
    try await until { glance.cards["harbor"]?.asking == true }
    try await render(
      Inventory(store: store, destination: .project("harbor")),
      to: shot("project-board-proposal-stale"), appearance: .darkAqua,
      size: NSSize(width: 1160, height: 740))
    model.release()
    try await until { glance.cards["harbor"]?.asking == false }
    print(
      "The summary grew as it arrived; a failure kept the answer and «Повторить» asked again; the quick look's screens rendered."
    )
  }

  /// Claude Code as the contracts see it: it records its arguments and stdin, streams a
  /// structured answer in three pieces, or answers a one-shot request whole.
  static let fakeClaude = #"""
    #!/bin/bash
    here="$(cd "$(dirname "$0")" && pwd)"
    printf '%s\0' "$@" > "$here/argv"
    cat > "$here/stdin"
    case "$*" in
    *"--model slow"*)
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"state\":\"active\",\"summary\":\"Медленно"}}}'
      exec sleep 4
      ;;
    *"--model linger"*)
      echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":900,"num_turns":1,"result":"","total_cost_usd":0.02,"modelUsage":{"claude-sonnet-5":{"inputTokens":10,"outputTokens":20,"cacheReadInputTokens":30,"cacheCreationInputTokens":0,"costUSD":0.02}},"structured_output":{"state":"active","summary":"Задержался.","outcome":"keep","groups":[],"look":[]}}'
      exec sleep 4
      ;;
    *stream-json*)
      echo '{"type":"system","subtype":"init","model":"claude-sonnet"}'
      echo '{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"StructuredOutput","input":{}}}}'
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"state\":\"active\",\"summary\":\"В работе: "}}}'
      sleep 0.3
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"последний коммит позавчера."}}}'
      sleep 0.3
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":" Советую сжать проект.\",\"outcome\":\"squeeze\",\"groups\":[],\"look\":[]}"}}}'
      echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":15200,"num_turns":1,"result":"","total_cost_usd":0.031,"modelUsage":{"claude-sonnet-5":{"inputTokens":12,"outputTokens":240,"cacheReadInputTokens":5100,"cacheCreationInputTokens":0,"costUSD":0.031}},"structured_output":{"state":"active","summary":"В работе: последний коммит позавчера. Советую сжать проект.","outcome":"squeeze","groups":[],"look":[]}}'
      ;;
    *assessment*)
      echo '{"type":"result","is_error":false,"result":"","structured_output":{"assessment":"Кэш сборки.","reasons":["Вернёт сборка."],"nextStep":"Убрать его."}}'
      ;;
    *)
      echo '{"type":"result","is_error":false,"result":"","structured_output":{"summary":"Проверено.","decisions":[]}}'
      ;;
    esac
    """#
}

extension NativeContracts {
  /// The real Claude Code on a made-up survey, only when asked for with
  /// QTCLEAN_TEST_LIVE_GLANCE=1: the summary arrives in pieces and the answer keeps the schema.
  @MainActor static func testLiveGlance() async throws {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }
    let texts = GlanceStub.texts
    let heard = Heard()
    let model = AgentClient.provider == .claude ? AgentClient.model : AgentProvider.claude.defaultModel
    let reply = try await AgentClient.glance(
      GlanceQuestion(
        brief: liveBrief, guide: texts.guide, schema: texts.schema, provider: .claude,
        model: model, effort: "low", ledger: dir.appendingPathComponent("usage.jsonl"))
    ) { heard.add($0) }
    let answer = try GlanceAnswer.strict(reply.answer)
    guard let first = heard.pieces.first, answer.summary.hasPrefix(first.prefix(4)) else {
      throw AppError("Живой поток не дал сводку по частям: \(heard.pieces)")
    }
    print(
      "The live quick look streamed \(heard.pieces.count) pieces of the summary and advised \(answer.outcome)."
    )
  }
  /// A survey as the engine prints it for a model, of a made-up project.
  static let liveBrief = """
    Project harbor
    Folder: ~/Work/harbor · 56.0 GB
    Git: branch main, last commit 19 days ago, 0 changed, 3 untracked, everything pushed to origin, 0 stashes. Store: 1 204 commits.
    Record of the project: none.
    Columns: id, size on disk, state, kind, place from the project folder or a name, last change, notes.

    rebuild — builds and dependencies, 47.6 GB
      3f9a2c01  41.2 GB  free  cargo-target  target · changed 19 days ago · restorable
      8b1e77d2  6.4 GB  free  node-modules  web/node_modules · changed 45 days ago · restorable
    backups — backups and recovery data, 5.4 GB
      c42d9e10  5.4 GB  locked  entry  migration/dumps · changed 40 days ago · Only copy of the data: no other copy in the project.
    local — outside Git, not recognized, 3.0 GB
      d7a01b55  3.0 GB  free  entry  output · changed 3 days ago
        inside: runs (2.6 GB), cache (400 MB)
    Stays whatever is chosen: 310 MB of tracked code and documents, the Git store included; new files: notes.md; settings outside Git: .env.
    Presets: squeeze 47.6 GB (2 rows: 3f9a2c01, 8b1e77d2); code 50.6 GB (3 rows: 3f9a2c01, 8b1e77d2, d7a01b55).
    """
}
