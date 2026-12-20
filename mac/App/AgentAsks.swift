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
    /// A step whose size was measured only in part: it is at least that large.
    var partial: Bool? = nil
    /// A step of a plan: it goes to the Finder Trash, and the owner's confirmation lifts a lock.
    var trash: Bool? = nil
    var lifts: Bool? = nil
  }
  /// What stays of a plan, and why.
  struct Stay: Decodable, Equatable {
    var kind, name, reason: String?
  }
  /// Removing a whole project is confirmed every time, by the owner and by nobody else.
  var retires: Bool { kind == "retire" }
  /// Only the owner in person answers it: no standing permission does, in any access mode,
  /// and the answer names the request's kind.
  var personal: Bool { retires || inPerson == true }
  let id, kind, tool, detail: String
  var note: String? = nil
  var cautions: [String]? = nil
  var unlock: Bool? = nil
  /// The objects of a move, one by one, or the steps of a plan. A command carries only
  /// `detail`.
  var items: [Item]? = nil
  var stays: [Stay]? = nil
  /// How far a whole-project plan searched other projects' manifests, as the plan says it.
  var checked: TrimPlan.Checked? = nil
  /// The engine asks for the owner in person: the plan lifts a lock, takes a snapshot, cuts
  /// the Git history or is long.
  var inPerson: Bool? = nil
  enum CodingKeys: String, CodingKey {
    case id, kind, tool, detail, note, cautions, unlock, items, stays, checked
    case inPerson = "in_person"
  }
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
  /// The agent's proposal for the board, `desk.proposal`, by project; and the one the owner
  /// hid, which stays hidden until the agent proposes anew.
  @Published private(set) var proposals: [String: AgentProposal] = [:]
  @Published var hidden: [String: AgentProposal] = [:]
  private var stamps: [String: Date] = [:]
  private var reading: Set<String> = []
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
    proposals[project] = nil
    stamps[project] = nil
    if desks.isEmpty {
      watch?.cancel()
      watch = nil
    }
  }
  /// Shows new requests, or answers at once under a standing permission. A terminal can
  /// ask only after its dialog started.
  func poll() {
    for desk in desks.values {
      let started = FileManager.default.fileExists(
        atPath: desk.dir.appendingPathComponent("desk.started").path)
      if started { look(desk) }
      guard started,
        let data = try? Data(contentsOf: desk.dir.appendingPathComponent("desk.ask")),
        let request = try? JSONDecoder().decode(AgentAsk.self, from: data)
      else {
        if waiting[desk.project] != nil { waiting[desk.project] = nil }
        continue
      }
      // No standing permission covers the removal of a whole project or a plan the engine
      // gives to the owner in person.
      if !request.personal, AgentClient.access == "full" || trusted.contains(desk.socket) {
        write(desk, id: request.id, allow: true, kind: nil)
        if waiting[desk.project] != nil { waiting[desk.project] = nil }
      } else if waiting[desk.project]?.request != request {
        waiting[desk.project] = Waiting(request: request, desk: desk)
        NSApp.requestUserAttention(.informationalRequest)
      }
    }
  }
  /// The owner's answer goes to the request he saw, in the terminal that asked, and to no
  /// other: a press on a card whose request is no longer the one waiting only refreshes it.
  func answer(_ project: String, id: String, allow: Bool, forConversation: Bool = false) {
    guard let asked = waiting[project], asked.request.id == id else {
      poll()
      objectWillChange.send()
      return
    }
    waiting[project] = nil
    guard desks[project] == asked.desk else { return }
    if forConversation, !asked.request.personal { trusted.insert(asked.desk.socket) }
    write(asked.desk, id: asked.request.id, allow: allow, kind: asked.request.kind)
  }
  /// The agent's proposal, read again only when its file changed, off the main thread and
  /// only up to 256 KB.
  private func look(_ desk: Desk) {
    let file = desk.dir.appendingPathComponent("desk.proposal")
    let values = try? file.resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey])
    let stamp = values?.contentModificationDate
    guard stamp != stamps[desk.project], !reading.contains(desk.project) else { return }
    reading.insert(desk.project)
    let small = (values?.fileSize ?? 0) <= 262_144
    Task { [weak self] in
      let found = await Task.detached(priority: .utility) { () -> AgentProposal? in
        guard small, let data = try? Data(contentsOf: file), data.count <= 262_144 else {
          return nil
        }
        return try? JSONDecoder.wire.decode(AgentProposal.self, from: data).bounded
      }.value
      guard let self else { return }
      self.reading.remove(desk.project)
      guard self.desks[desk.project] == desk else { return }
      self.stamps[desk.project] = stamp
      let mine = found.flatMap { $0.project == desk.project ? $0 : nil }
      if self.proposals[desk.project] != mine { self.proposals[desk.project] = mine }
    }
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
