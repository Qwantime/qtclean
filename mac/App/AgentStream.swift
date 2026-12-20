import Foundation

/// Claude Code's answer read as a stream: the structured answer arrives as partial JSON, so
/// its `summary` can be shown while it grows; the last line is the result, the same object
/// `--output-format json` prints.
enum ClaudeStream {
  static let arguments = [
    "--output-format", "stream-json", "--include-partial-messages", "--verbose",
  ]

  /// The lines read so far. The process's reader calls it from its own thread. The summary
  /// is given at most every `interval` seconds, so a fast stream does not redraw the window
  /// for every piece; `rest` gives what was held back.
  final class Reading: @unchecked Sendable {
    private let lock = NSLock()
    private var blocks: [Int: Summary] = [:]
    private var latest: String?
    private var shown: String?
    private var last = Date.distantPast
    private var found: [String: Any]?
    private let interval: TimeInterval
    /// Told the result as soon as it is read: what it cost is written before anything else.
    private let resulted: ([String: Any]) -> Void

    init(every interval: TimeInterval = 0.1, result: @escaping ([String: Any]) -> Void = { _ in }) {
      self.interval = interval
      resulted = result
    }
    /// Takes one line; the summary when it grew and the interval has passed.
    func take(_ line: Data) -> String? {
      guard let event = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else {
        return nil
      }
      if event["type"] as? String == "result" {
        lock.lock()
        found = event
        lock.unlock()
        resulted(event)
        return nil
      }
      guard event["type"] as? String == "stream_event",
        let inner = event["event"] as? [String: Any],
        inner["type"] as? String == "content_block_delta",
        let delta = inner["delta"] as? [String: Any]
      else { return nil }
      // A tool's input or plain text: the structured answer comes as one or the other.
      let piece = delta["partial_json"] as? String ?? delta["text"] as? String ?? ""
      let index = inner["index"] as? Int ?? 0
      lock.lock()
      defer { lock.unlock() }
      var block = blocks[index] ?? Summary()
      let grew = block.add(piece)
      blocks[index] = block
      guard grew, let now = block.text, now.count > (latest?.count ?? 0) else { return nil }
      latest = now
      guard Date().timeIntervalSince(last) >= interval else { return nil }
      last = Date()
      shown = now
      return now
    }
    /// The summary that grew since it was last given.
    func rest() -> String? {
      lock.lock()
      defer { lock.unlock() }
      guard let latest, latest != shown else { return nil }
      shown = latest
      return latest
    }
    var result: [String: Any]? {
      lock.lock()
      defer { lock.unlock() }
      return found
    }
  }

  /// The `summary` string of a JSON object that is still being written. Each piece is read
  /// once: the scan goes on where the last piece ended, and an escape cut in two waits for
  /// its other half.
  struct Summary {
    private enum Phase { case key, colon, quote, inside, closed }
    private static let key = Array("\"summary\"".unicodeScalars)
    private var scalars: [Unicode.Scalar] = []
    private var at = 0
    private var phase = Phase.key
    private var found = String.UnicodeScalarView()
    /// What of the summary has arrived; `nil` until a character of it has.
    var text: String? {
      let text = String(found)
      return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }
    /// Takes the next piece; whether the summary grew.
    mutating func add(_ piece: String) -> Bool {
      scalars += piece.unicodeScalars
      let before = found.count
      scan()
      return found.count > before
    }
    private mutating func scan() {
      while at < scalars.count {
        switch phase {
        case .key:
          let width = Self.key.count
          guard at + width <= scalars.count else { return }
          if Array(scalars[at..<(at + width)]) == Self.key {
            at += width
            phase = .colon
          } else {
            at += 1
          }
        case .colon, .quote:
          let one = scalars[at]
          if one.properties.isWhitespace {
            at += 1
          } else if phase == .colon, one == ":" {
            at += 1
            phase = .quote
          } else if phase == .quote, one == "\"" {
            at += 1
            phase = .inside
          } else {
            phase = .key
          }
        case .inside:
          guard step() else { return }
        case .closed:
          return
        }
      }
    }
    /// One character of the string, or `false` when the rest has not arrived.
    private mutating func step() -> Bool {
      let one = scalars[at]
      if one == "\"" {
        phase = .closed
        return true
      }
      guard one == "\\" else {
        found.append(one)
        at += 1
        return true
      }
      guard at + 1 < scalars.count else { return false }
      switch scalars[at + 1] {
      case "n": found.append("\n")
      case "t": found.append("\t")
      case "r", "b", "f": break
      case "u":
        guard at + 5 < scalars.count else { return false }
        let hex = String(String.UnicodeScalarView(scalars[(at + 2)...(at + 5)]))
        if let code = UInt32(hex, radix: 16), let scalar = Unicode.Scalar(code) {
          found.append(scalar)
        }
        at += 4
      default: found.append(scalars[at + 1])
      }
      at += 2
      return true
    }
  }

  /// What of the `summary` string has arrived in a JSON object that is still being written.
  static func summary(in json: String) -> String? {
    var summary = Summary()
    _ = summary.add(json)
    return summary.text
  }
}

/// The quick look's question: the engine's text of the survey, the guide and the schema, and
/// who answers at what effort.
struct GlanceQuestion: Equatable, Sendable {
  let brief, guide, schema: String
  let provider: AgentProvider
  let model, effort: String
  /// The ledger the cost goes to.
  let ledger: URL
}
/// The answer as the schema has it, and the ledger line of its cost.
struct GlanceReply: Sendable {
  var answer: Data
  var usage: Data?
}

extension AgentClient {
  /// The quick look's one request: the guide as the system prompt, the given effort, and from
  /// Claude Code the summary while it is written. Codex has no stream: it answers whole.
  @Sendable static func glance(
    _ question: GlanceQuestion, partial: @escaping @Sendable (String) -> Void
  ) async throws -> GlanceReply {
    let done = try await perform(
      question.brief, provider: question.provider, model: question.model,
      schema: question.schema, effort: question.effort, system: question.guide, source: "triage",
      ledger: question.ledger, partial: question.provider == .claude ? partial : nil)
    return GlanceReply(answer: done.answer, usage: done.usage)
  }
}
