import AppKit
import Foundation

/// One request from the agent that changes something on this Mac.
struct AgentAsk: Decodable, Equatable {
  /// One object of a request to move things to the Trash, or one step of the plan to
  /// remove a whole project: what the step does, in the owner's words.
  struct Item: Decodable, Equatable {
    var path: String? = nil
    var locked: Bool? = nil
    var cautions: [String]? = nil
    var kind, name, effect: String?
    var bytes: Int64? = nil
  }
  /// Removing a whole project is confirmed every time, by the owner and by nobody else.
  var retires: Bool { kind == "retire" }
  let id, kind, tool, detail: String
  var note: String? = nil
  var cautions: [String]? = nil
  var unlock: Bool? = nil
  /// The objects of a move, one by one. A command carries only `detail`.
  var items: [Item]? = nil
}

/// The requests that wait for the owner. Each one stays with the terminal that asked: it is
/// shown only there, and the answer is written only into that terminal's folder.
@MainActor
final class AgentAsks: ObservableObject {
  /// Where a project's terminal exchanges requests and answers with its agent.
  struct Desk: Equatable {
    let project: String
    let socket: String
    let dir: URL
  }
  struct Waiting: Equatable {
    let request: AgentAsk
    let desk: Desk
  }
  /// By project. A project has one terminal.
  @Published private(set) var waiting: [String: Waiting] = [:]
  private var desks: [String: Desk] = [:]
  /// Conversations in which the owner allowed every further request.
  private var trusted: Set<String> = []
  private var watch: Task<Void, Never>?

  /// Every terminal is watched from here, also when another project is on screen, so a
  /// request from the background is not lost.
  func follow(_ desk: Desk) {
    desks[desk.project] = desk
    if waiting[desk.project]?.desk != desk { waiting[desk.project] = nil }
    guard watch == nil else { return }
    watch = Task { [weak self] in
      while !Task.isCancelled {
        self?.poll()
        do { try await Task.sleep(for: .milliseconds(350)) } catch { return }
      }
    }
  }
  func forget(_ project: String) {
    desks[project] = nil
    waiting[project] = nil
    if desks.isEmpty {
      watch?.cancel()
      watch = nil
    }
  }
  /// Shows new requests, or answers at once under a standing permission. A terminal can
  /// ask only after its dialog started.
  func poll() {
    for desk in desks.values {
      guard
        FileManager.default.fileExists(
          atPath: desk.dir.appendingPathComponent("desk.started").path),
        let data = try? Data(contentsOf: desk.dir.appendingPathComponent("desk.ask")),
        let request = try? JSONDecoder().decode(AgentAsk.self, from: data)
      else {
        if waiting[desk.project] != nil { waiting[desk.project] = nil }
        continue
      }
      // No standing permission covers the removal of a whole project.
      if !request.retires, AgentClient.access == "full" || trusted.contains(desk.socket) {
        write(desk, id: request.id, allow: true, kind: nil)
        if waiting[desk.project] != nil { waiting[desk.project] = nil }
      } else if waiting[desk.project]?.request != request {
        waiting[desk.project] = Waiting(request: request, desk: desk)
        NSApp.requestUserAttention(.informationalRequest)
      }
    }
  }
  /// The owner's answer goes to the terminal that asked and to no other.
  func answer(_ project: String, allow: Bool, forConversation: Bool = false) {
    guard let asked = waiting[project] else { return }
    waiting[project] = nil
    guard desks[project] == asked.desk else { return }
    if forConversation, !asked.request.retires { trusted.insert(asked.desk.socket) }
    write(asked.desk, id: asked.request.id, allow: allow, kind: asked.request.kind)
  }
  /// An answer the owner gave in person names the kind of request they saw. The engine lets a
  /// whole project go only on such an answer; one given on a standing permission names none.
  private func write(_ desk: Desk, id: String, allow: Bool, kind: String?) {
    var reply: [String: Any] = ["id": id, "allow": allow]
    if let kind { reply["kind"] = kind }
    try? JSONSerialization.data(withJSONObject: reply).write(
      to: desk.dir.appendingPathComponent("desk.answer"), options: .atomic)
  }
}
