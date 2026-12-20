import Foundation

/// The engine's records as the contracts need them: `record --probe` from a made-up setting,
/// `records` from what was written, and `record` that passes on QtArchitect's progress and
/// answers as the engine does, fails with its sentence, or waits until it is stopped. No
/// QtArchitect runs and no model is asked.
@MainActor final class RecordStub {
  enum Mode: Equatable {
    case written, partial, hang
    /// The engine reports a stop the sheet did not ask for.
    case cancelled
    case failed(kind: String, said: String)
    /// A refusal before anything ran: one sentence, nothing on stdout.
    case refused(String)
  }
  var mode = Mode.written
  var found = true
  var program = "/opt/fixture/bin/qt-architect"
  var folder = Fixture.home + "/Documents/QtClean"
  var listed: [[String: Any]] = []
  /// A sentence the engine adds beside an answer, and an error QtArchitect reports on the way.
  var warning: String?
  var trouble: String?
  /// The record came from QtArchitect's cache, or its result names no `partial`.
  var cached = false
  var partialUnsaid = false
  var calls: [[String]] = []
  var pace = 15
  let trim: TrimStub

  init(trim: TrimStub) { self.trim = trim }
  private func json(_ value: Any) throws -> Data {
    try JSONSerialization.data(withJSONObject: value)
  }
  private func value(_ args: [String], _ flag: String) -> String? {
    args.firstIndex(of: flag).map { args[$0 + 1] }
  }

  func run(_ args: [String]) async throws -> Data {
    switch args.first {
    case "record":
      calls.append(args)
      // The engine refuses a program by its name before it runs it, and one that does not
      // answer as QtArchitect after; it saves nothing then.
      if let path = value(args, "--program") {
        guard (path as NSString).lastPathComponent == "qt-architect" else {
          throw AppError("Это не QtArchitect: программа должна называться qt-architect.")
        }
        guard !path.contains("/impostor/") else {
          throw AppError("Это не QtArchitect: программа ответила иначе.")
        }
        program = path
        found = true
      }
      if let path = value(args, "--folder") { folder = path }
      return try json([
        "found": found, "path": found ? program as Any : NSNull(),
        "version": found ? "qt-architect 0.3.0" as Any : NSNull(), "folder": folder,
        "warning": warning as Any? ?? NSNull(),
      ])
    case "records":
      calls.append(args)
      return try json([
        "folder": folder + "/Записки", "records": listed, "warning": warning as Any? ?? NSNull(),
      ])
    default: return try await trim.run(args)
    }
  }

  func stream(_ args: [String], _ input: Data?, _ line: @escaping @Sendable (Data) -> Void)
    async throws -> Data
  {
    guard args.first == "record" else { return try await trim.stream(args, input, line) }
    calls.append(args)
    if case .refused(let sentence) = mode {
      throw EngineRefusal(errorDescription: sentence, output: Data())
    }
    var t = 0.0
    func say(_ event: String, _ text: String = "") async throws {
      t += 0.4
      line(try json(["t": t, "event": event, "text": text]))
      try? await Task.sleep(for: .milliseconds(pace))
    }
    for event in ["start", "scan", "git", "documents", "sessions", "agent", "tool", "tool"] {
      try await say(event)
    }
    if let trouble { try await say("error", trouble) }
    try await say("waiting", "30")
    switch mode {
    case .cancelled:
      let stopped = ["error": ["kind": "cancelled", "message": "Отменено."], "usage": NSNull(),
        "said": "Записка остановлена."] as [String: Any]
      throw EngineRefusal(errorDescription: "", output: try json(stopped))
    case .hang:
      do { try await Task.sleep(for: .seconds(30)) } catch {
        let stopped = ["error": ["kind": "cancelled", "message": "Отменено."], "usage": NSNull(),
          "said": "Записка остановлена."] as [String: Any]
        throw EngineRefusal(errorDescription: "", output: try json(stopped))
      }
      return Data()
    case .failed(let kind, let said):
      let answer: [String: Any] = [
        "error": ["kind": kind, "message": "QtArchitect: \(kind)"], "said": said,
        "usage": ["input": 5, "output": 7, "cache_read": 0, "cache_write": 0, "cost_usd": 0.01],
      ]
      throw EngineRefusal(errorDescription: "", output: try json(answer))
    default:
      try await say("tool")
      try await say("check")
      try await say("written", "ok")
      let partial = mode == .partial
      let file = folder + "/Записки/harbor-2026-12-19.md"
      let title = "Harbor: приём платежей и его наследство"
      listed.insert(
        [
          "name": "harbor", "project": "harbor", "root": TrimStub.root, "file": file,
          "at": Int(Fixture.now), "title": title, "state": "paused", "cards": 4, "kept": 30,
          "dropped": partial ? 3 : 0, "partial": partial, "model": "claude-opus-5-5",
          "cost_usd": 0.2045, "in_inventory": true,
        ], at: 0)
      return try json([
        "out": file, "file": file, "title": title, "cards": 4, "dropped": partial ? 3 : 0,
        "kept": 30, "assumed": 2, "state": "paused", "snapshot": "s1",
        "model": "claude-opus-5-5", "cached": cached, "redacted": 1,
        "partial": partialUnsaid ? NSNull() : partial as Any,
        "warning": warning as Any? ?? NSNull(),
        "usage": [
          "input": 10, "output": 5039, "cache_read": 96984, "cache_write": 36102,
          "cost_usd": 0.2045, "seconds": 35.2,
        ],
      ])
    }
  }

  /// A store whose engine is this stub over the trim stub, with the fixture's inventory.
  func store(_ folder: URL) -> Store {
    let store = Store.contract(
      storage: folder, runner: { try await self.run($0) },
      streamer: { try await self.stream($0, $1, $2) }, disk: { Fixture.disk }, atRest: { false })
    store.report = Fixture.report
    return store
  }
}
