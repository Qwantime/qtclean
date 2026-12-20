import AppKit
import SwiftUI

extension NativeContracts {
  /// The removal of a whole project is asked every time: neither «Без подтверждений» nor a
  /// permission given for the dialog answers it, and its card cannot give such a permission.
  @MainActor static func testRetireRequests(folder: URL) async throws {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: dir) }
    let plan = [
      "Проект atlas: 3 шага до снимка, 6 после. В Корзину уйдёт 21,6 ГБ.",
      "В рабочей копии есть незакоммиченные изменения: снимок их сохранит.",
      "Вне снимка: node_modules, .build.",
      "1. Снимок папки и томов в архив ~/Backups/QtClean, с проверкой чтением.",
      "2. Остановить контейнеры atlas-web, atlas-search.",
      "3. Удалить том Docker atlas_search (9,4 ГБ).",
      "4. Удалить образ atlas-web:latest.",
      "5. Удалить сеть atlas_default.",
      "6. Убрать рабочую копию ~/.claude/worktrees/atlas-fix.",
      "7. Убрать хвосты с именем проекта: ~/Library/Caches/atlas.",
      "8. Убрать журналы сессий агентов: 4.",
      "9. Папку ~/Work/atlas в Корзину.",
      "Останется: образ postgres:16 — им пользуется проект harbor.",
    ].joined(separator: "\\n")
    // The steps of the plan are not paths with locks: the same card must still read them.
    let steps = [
      #"{"kind":"snapshot","name":null,"path":"/Users/dev/Backups/QtClean","bytes":null,"effect":"Снимок в архив"}"#,
      #"{"kind":"volume","name":"atlas_search","path":null,"bytes":9400000000,"effect":"Удалить том"}"#,
      #"{"kind":"folder","name":"atlas","path":"/Users/dev/Work/atlas","bytes":12200000000,"effect":"В Корзину"}"#,
    ].joined(separator: ",")
    func write(_ id: String, kind: String) throws {
      let body =
        kind == "retire"
        ? #"{"id":"\#(id)","kind":"retire","tool":"retire","detail":"\#(plan)","items":[\#(steps)],"stays":[],"note":"Проект закрыт.","cautions":["Есть несохранённые изменения в Git."]}"#
        : #"{"id":"\#(id)","kind":"trash","tool":"trash","detail":"/fixture/old"}"#
      try Data(body.utf8).write(to: dir.appendingPathComponent("desk.ask"))
    }
    func answer() -> [String: Any]? {
      (try? Data(contentsOf: dir.appendingPathComponent("desk.answer"))).flatMap {
        try? JSONSerialization.jsonObject(with: $0) as? [String: Any]
      }
    }
    let defaults = UserDefaults.standard
    let access = defaults.string(forKey: "agentAccess")
    defer { defaults.set(access, forKey: "agentAccess") }
    try Data().write(to: dir.appendingPathComponent("desk.started"))
    let asks = AgentAsks()
    asks.follow(.init(project: "atlas", socket: "s", dir: dir))
    defer { asks.forget("atlas") }

    // «Без подтверждений» answers a move by itself and leaves the removal to the owner.
    defaults.set("full", forKey: "agentAccess")
    try write("r1", kind: "retire")
    asks.poll()
    guard let waiting = asks.waiting["atlas"]?.request, waiting.retires, answer() == nil,
      waiting.items?.count == 3, waiting.items?[1].name == "atlas_search",
      ApprovalCard.plan(waiting.items ?? []) == "Шагов в плане: 3 · " + Finding.format(21_600_000_000)
    else { throw AppError("Удаление проекта подтверждено без владельца или не прочитано") }
    // Its answer cannot stand for the dialog, even if something asked for that.
    asks.answer("atlas", id: "r1", allow: true, forConversation: true)
    // The engine lets a whole project go only on an answer that names what the owner saw.
    precondition(
      answer()?["id"] as? String == "r1" && answer()?["allow"] as? Bool == true
        && answer()?["kind"] as? String == "retire",
      "Ответ на удаление проекта не назвал вид запроса")
    defaults.set("ask", forKey: "agentAccess")
    try fm.removeItem(at: dir.appendingPathComponent("desk.answer"))
    try write("t1", kind: "trash")
    asks.poll()
    precondition(
      asks.waiting["atlas"]?.request.id == "t1" && answer() == nil,
      "Ответ на удаление проекта дал разрешение на весь диалог")
    // A permission for the dialog covers the next move and not the next removal.
    asks.answer("atlas", id: "t1", allow: true, forConversation: true)
    try fm.removeItem(at: dir.appendingPathComponent("desk.answer"))
    try write("t2", kind: "trash")
    asks.poll()
    // A standing permission answers without a look, so its answer names no kind.
    precondition(
      answer()?["id"] as? String == "t2" && asks.waiting["atlas"] == nil
        && answer()?["kind"] == nil)
    try fm.removeItem(at: dir.appendingPathComponent("desk.answer"))
    try write("r2", kind: "retire")
    asks.poll()
    guard let again = asks.waiting["atlas"]?.request, again.id == "r2", answer() == nil else {
      throw AppError("Разрешение на диалог подтвердило удаление проекта")
    }
    for (name, width) in [("approval-retire", 720.0), ("approval-retire-narrow", 494.0)] {
      try await render(
        ApprovalCard(ask: again) { _, _ in }.frame(maxHeight: .infinity, alignment: .top)
          .nightWater(Theme.trench),
        to: folder.appendingPathComponent(name + ".png"), appearance: .darkAqua,
        size: NSSize(width: width, height: 380))
    }
    print(
      "A request to remove a whole project waited for the owner under full access and under a dialog permission."
    )
  }

  /// A one-shot request writes one ledger line the usage page can read, and the page shows
  /// the subscription's windows the engine saved.
  @MainActor static func testUsageRecords(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    try Fixture.writeLedger(to: temp)
    let ledger = temp.appendingPathComponent("usage.jsonl")
    let before = UsageLedger(ledger)
    // The result of `claude -p … --output-format json`, as the CLI prints it.
    let result = try JSONSerialization.jsonObject(
      with: Data(
        #"""
        {"type":"result","is_error":false,"duration_ms":1239,"num_turns":2,"total_cost_usd":0.0125,
         "usage":{"input_tokens":2,"cache_creation_input_tokens":1134,"cache_read_input_tokens":0,"output_tokens":53},
         "modelUsage":{"claude-haiku-5-5":{"inputTokens":2,"outputTokens":53,"cacheReadInputTokens":40,"cacheCreationInputTokens":1134,"costUSD":0.0125}},
         "structured_output":{"answer":"ok"}}
        """#.utf8)) as! [String: Any]
    UsageLedger.append(
      UsageLedger.line(claude: result, source: "review", model: "haiku", effort: "medium"),
      to: ledger)
    UsageLedger.append(
      UsageLedger.line(
        codex: ["type": "turn.completed", "usage": ["input_tokens": 900, "cached_input_tokens": 400, "output_tokens": 60]],
        source: "operator", model: "gpt-6.2-sol", effort: "low"), to: ledger)
    // A result without tokens leaves no line.
    UsageLedger.append(
      UsageLedger.line(claude: ["is_error": true], source: "review", model: "haiku", effort: "low"),
      to: ledger)
    let after = UsageLedger(ledger)
    let added = Array(after.entries.suffix(2))
    guard after.entries.count == before.entries.count + 2, added[0].source == "review",
      added[0].agent == "claude", added[0].model == "haiku", added[0].tokens == 2 + 53 + 40 + 1134,
      added[0].costUsd == 0.0125, added[0].millis == 1239, added[0].steps == 2,
      added[1].source == "operator", added[1].tokens == 960, added[1].cacheRead == 400,
      added[1].costUsd == nil, abs(after.today.cost - before.today.cost - 0.0125) < 0.000001
    else { throw AppError("Строка расхода не прочитана журналом: \(added)") }

    let now = Date()
    let five = now.addingTimeInterval(2 * 3600)
    try Data(
      #"{"at":\#(Int(now.timeIntervalSince1970)),"status":"allowed","five_hour":{"used":0.23,"resets_at":\#(Int(five.timeIntervalSince1970))},"seven_day":{"used":0.34,"resets_at":\#(Int(now.timeIntervalSince1970) + 4 * 86400)}}"#
        .utf8
    ).write(to: temp.appendingPathComponent("limits.json"))
    let time = five.formatted(Date.FormatStyle.dateTime.hour().minute().locale(Wording.locale))
    guard let limits = UsageLimits(temp.appendingPathComponent("limits.json")),
      limits.line(now: now) == "лимит подписки: 23 % за 5 часов, сброс в \(time) · 34 % за 7 дней",
      limits.line(now: now.addingTimeInterval(3 * 3600)) == "лимит подписки: 34 % за 7 дней",
      limits.line(now: now.addingTimeInterval(9 * 86400)) == nil,
      UsageLimits(temp.appendingPathComponent("missing.json")) == nil
    else { throw AppError("Окна подписки прочитаны не так") }
    let store = Fixture.store(Fixture.Engine(), folder: temp)
    try await render(
      SettingsView(store: store, tab: .usage), to: folder.appendingPathComponent(
        "settings-usage-limits.png"), appearance: .darkAqua, size: NSSize(width: 640, height: 520))
    print("A one-shot request left one ledger line with its source, and the limits read as a line.")
  }
}
