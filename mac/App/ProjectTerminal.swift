import AppKit
import CryptoKit
import MachO
import QtbarTerminalKit
import SwiftUI

struct TerminalResources {
  let engine, host, guide: URL
  static var bundled: Self? {
    guard let engine = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine"),
      let host = Bundle.main.url(forAuxiliaryExecutable: "qtbar-terminal-host"),
      let guide = Bundle.main.url(forResource: "project-agent", withExtension: "md")
    else { return nil }
    // Pick the host from the same installed Qtbar as dyld picked for its pane.
    for index in 0..<_dyld_image_count() {
      guard let raw = _dyld_get_image_name(index) else { continue }
      let url = URL(fileURLWithPath: String(cString: raw)).standardizedFileURL
      let suffix =
        "/Contents/Helpers/Qtbar Terminal.app/Contents/Frameworks/libQtbarTerminalKit.1.dylib"
      if url.path.hasSuffix(suffix) {
        let sibling = URL(fileURLWithPath: String(url.path.dropLast(suffix.count)))
          .appendingPathComponent("Contents/MacOS/qtbar-terminal-host")
        if FileManager.default.isExecutableFile(atPath: sibling.path) {
          return Self(engine: engine, host: sibling, guide: guide)
        }
      }
    }
    return Self(engine: engine, host: host, guide: guide)
  }
}

/// One request from the agent that changes something on this Mac.
struct AgentAsk: Decodable, Equatable {
  let id, kind, tool, detail: String
  var note: String? = nil
  var cautions: [String]? = nil
  var unlock: Bool? = nil
}

@MainActor
final class ProjectTerminals: ObservableObject {
  @Published private(set) var ask: AgentAsk?
  /// Conversations in which the owner allowed every further request.
  private var trusted: Set<String> = []
  private var journalLines: [String: Int] = [:]

  /// Shows a new request, or answers at once under a standing permission.
  func pollAsk(_ workspace: Workspace) {
    let url = workspace.dir.appendingPathComponent("desk.ask")
    guard let data = try? Data(contentsOf: url),
      let request = try? JSONDecoder().decode(AgentAsk.self, from: data)
    else {
      if ask != nil { ask = nil }
      return
    }
    if AgentClient.access == "full" || trusted.contains(workspace.socket) {
      write(workspace, id: request.id, allow: true)
    } else if ask != request {
      ask = request
      NSApp.requestUserAttention(.informationalRequest)
    }
  }
  func answer(_ workspace: Workspace, allow: Bool, forConversation: Bool = false) {
    guard let request = ask else { return }
    if forConversation { trusted.insert(workspace.socket) }
    write(workspace, id: request.id, allow: allow)
    ask = nil
  }
  private func write(_ workspace: Workspace, id: String, allow: Bool) {
    let reply: [String: Any] = ["id": id, "allow": allow]
    try? JSONSerialization.data(withJSONObject: reply).write(
      to: workspace.dir.appendingPathComponent("desk.answer"), options: .atomic)
  }
  /// Moves the agent made through the engine: hide the rows and keep the Finder receipts.
  func collectMoves(_ workspace: Workspace, store: Store) {
    let url = workspace.dir.appendingPathComponent("desk.moved")
    guard let text = try? String(contentsOf: url, encoding: .utf8) else { return }
    let lines = text.split(separator: "\n")
    for line in lines.dropFirst(journalLines[workspace.socket, default: 0]) {
      if let move = try? JSONDecoder().decode(Outcome.Transfer.self, from: Data(line.utf8)) {
        store.recordAgentMove(move)
      }
    }
    journalLines[workspace.socket] = lines.count
  }

  /// A terminal belongs to its project. A new inventory refreshes its desk, not the dialog.
  struct Workspace {
    let project: String
    let dir: URL
    let socket: String
    let pane: QtbarPane
  }
  /// Started dialogs kept while the owner looks at other projects. Each holds an agent process.
  private static let kept = 4
  @Published private(set) var current: Workspace?
  /// What stands in the way: the terminal could not open, its dialog ended, or the pane is
  /// reconnecting. An open pane keeps its screen under the notice.
  @Published private(set) var problem: String?
  private var workspaces: [String: Workspace] = [:]
  private var notices: [String: String] = [:]
  private var recent: [String] = []
  private var opening: Set<String> = []
  private var desired: String?
  private var root: URL?
  private var quit: NSObjectProtocol?
  let resources: TerminalResources?

  init(resources: TerminalResources? = .bundled) {
    self.resources = resources
    quit = NotificationCenter.default.addObserver(
      forName: NSApplication.willTerminateNotification,
      object: nil, queue: .main
    ) { [weak self] _ in MainActor.assumeIsolated { self?.closeAll() } }
  }

  private func runtime() throws -> URL {
    if let root { return root }
    let folder = URL(fileURLWithPath: "/tmp", isDirectory: true)
      .appendingPathComponent("qtclean-" + UUID().uuidString.prefix(12), isDirectory: true)
    try FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: false,
      attributes: [.posixPermissions: 0o700])
    root = folder
    return folder
  }

  func activate(_ project: Project, store: Store) async {
    guard store.report != nil else { return }
    let key = project.id
    desired = key
    problem = notices[key]
    if let existing = workspaces[key] {
      current = existing
      touch(key)
      return
    }
    current = nil
    guard let resources else {
      problem = "Не удалось найти компоненты терминала в приложении."
      return
    }
    guard opening.insert(key).inserted else { return }
    defer { opening.remove(key) }
    var staging: URL?
    var liveSocket: String?
    do {
      let base = try runtime()
      let id = "qc" + UUID().uuidString.prefix(12)
      let dir = base.appendingPathComponent(id, isDirectory: true)
      try FileManager.default.createDirectory(
        at: dir, withIntermediateDirectories: false,
        attributes: [.posixPermissions: 0o700])
      staging = dir
      let desk = dir.appendingPathComponent("desk.json")
      try store.terminalContext(project).write(to: desk, options: .atomic)
      let fm = FileManager.default
      let agent = AgentClient.provider
      let environment = [
        "HOME": fm.homeDirectoryForCurrentUser.path,
        // Claude Code finds its Keychain login by USER.
        "USER": NSUserName(),
        "PATH": "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        "LANG": "en_US.UTF-8", "TERM": "xterm-256color", "COLORTERM": "truecolor",
        "TERM_PROGRAM": "QtbarTerminal", "TMPDIR": base.path,
        // One line per event without session content: why a terminal ended can be read later.
        "QTBAR_TERMINAL_HOST_LOG": Self.hostLog(fm).path,
      ]
      let manifest: [String: Any] = [
        "version": 1, "session_id": id, "title": project.name, "project_root": project.path,
        "runtime": agent.rawValue, "cwd": dir.path, "cols": 85, "rows": 10,
        // The screen outlives its program: the owner reads the last answer after the dialog ended.
        "scrollback_lines": 6000, "linger_seconds": 3600, "theme": Self.theme, "env": environment,
        "argv": [
          resources.engine.path, "project-console", "--desk", desk.path, "--guide",
          resources.guide.path, "--report-dir", store.folder.path, "--parent", String(getpid()),
          "--agent", agent.rawValue, "--model", AgentClient.model, "--effort", AgentClient.effort,
        ],
      ]
      let input = dir.appendingPathComponent("spawn.json")
      try JSONSerialization.data(withJSONObject: manifest).write(to: input, options: .atomic)
      // Collect even a superseded handshake, so a rapid project switch cannot strand a host.
      let response = try await Task.detached {
        try await Engine.run(
          ["spawn"], using: resources.host, input: input, environment: environment)
      }.value
      struct Reply: Decodable { let session_id, socket: String }
      let reply = try JSONDecoder().decode(Reply.self, from: response)
      guard reply.session_id == id else { throw AppError("Ответил другой терминал.") }
      liveSocket = reply.socket
      guard desired == key else { throw CancellationError() }
      guard let pane = QtbarPane(id: id, socket: reply.socket, projectPath: project.path)
      else { throw AppError("Не удалось подключиться к PTY проекта.") }
      let workspace = Workspace(project: project.id, dir: dir, socket: reply.socket, pane: pane)
      pane.stateChanged = { [weak self] issue in
        guard let self, self.workspaces[key]?.socket == reply.socket else { return }
        self.notices[key] = issue
        if self.desired == key, issue != self.problem { self.problem = issue }
      }
      workspaces[key] = workspace
      current = workspace
      staging = nil
      liveSocket = nil
      touch(key)
      sync(project, store: store)
      // An untouched terminal opens again in a moment. A started dialog stays.
      for (other, slot) in workspaces
      where other != key
        && !fm.fileExists(atPath: slot.dir.appendingPathComponent("desk.started").path)
      {
        discard(other)
      }
      for old in recent.dropLast(Self.kept) { discard(old) }
    } catch {
      if let liveSocket { QtbarPane.close(socket: liveSocket) }
      if let staging { try? FileManager.default.removeItem(at: staging) }
      if desired == key { problem = error.localizedDescription }
    }
  }

  private func touch(_ key: String) {
    recent.removeAll { $0 == key }
    recent.append(key)
  }

  private static func hostLog(_ fm: FileManager) -> URL {
    let folder = fm.urls(for: .libraryDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("Logs/QtClean", isDirectory: true)
    try? fm.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder.appendingPathComponent("terminal-host.log")
  }

  func syncOpen(store: Store) {
    guard !workspaces.isEmpty else { return }
    for project in store.index.projects where workspaces[project.id] != nil {
      sync(project, store: store)
    }
  }

  func sync(_ project: Project, store: Store) {
    guard store.report != nil, let slot = workspaces[project.id] else { return }
    do {
      let url = slot.dir.appendingPathComponent("desk.json")
      let data = try store.terminalContext(project)
      if (try? Data(contentsOf: url)) != data { try data.write(to: url, options: .atomic) }
    } catch { problem = "Не удалось обновить выбор для \(AgentClient.name). " + error.localizedDescription }
  }

  func requestedReview(_ workspace: Workspace, project: Project, store: Store) {
    guard workspace.socket == current?.socket, workspace.project == project.id,
      store.busy == nil, store.agentDraft == nil
    else { return }
    let request = workspace.dir.appendingPathComponent("desk.review")
    guard let key = try? String(contentsOf: request, encoding: .utf8) else { return }
    do { try FileManager.default.removeItem(at: request) } catch { return }
    let picks = store.selected.filter { store.projectFor($0)?.id == project.id }
    guard !picks.isEmpty, Store.selectionKey(picks) == key else {
      store.message = "Выбор изменился. Запросите проверку текущего списка."
      return
    }
    store.prepareAgent(project: project)
  }

  private func discard(_ key: String) {
    notices[key] = nil
    recent.removeAll { $0 == key }
    guard let slot = workspaces.removeValue(forKey: key) else { return }
    slot.pane.stateChanged = nil
    slot.pane.detach()
    QtbarPane.close(socket: slot.socket)
    try? FileManager.default.removeItem(at: slot.dir)
  }

  /// Ends the project's dialog and opens a fresh terminal. The dialog stays in the journal.
  func restart(_ project: Project, store: Store) async {
    discard(project.id)
    await activate(project, store: store)
  }

  func closeAll() {
    desired = nil
    current = nil
    for key in Array(workspaces.keys) { discard(key) }
    if let root, opening.isEmpty {
      try? FileManager.default.removeItem(at: root)
      self.root = nil
    }
  }

  private static let theme: [String: Any] = [
    "foreground": "#E5EFF7", "background": "#162537", "cursor": "#88D2E7",
    "cursor_text": "#162537", "selection_background": "#385674", "selection_foreground": "#F0F6FC",
    "palette": [
      "#162537", "#F38D90", "#86CFAC", "#E6C183", "#82B6FA", "#C5A2E3", "#88D2E7", "#DFEAF1",
      "#849BAF", "#FFADAB", "#A3E8C2", "#F6D9A7", "#A4C9FF", "#E0C2F9", "#B0ECF8", "#FFFFFF",
    ],
    "font_family": "Menlo", "font_size": 13, "line_height": 1.12, "cursor_style": "bar",
    "cursor_blink": false, "padding_x": 15, "padding_y": 8, "opacity": 1.0, "blur": 0,
  ]
}

extension Store {
  static func selectionKey(_ picks: [Pick]) -> String {
    let keys = picks.map(SolOperator.key).sorted().joined()
    return SHA256.hash(data: Data(keys.utf8)).map { String(format: "%02x", $0) }.joined()
  }

  func terminalContext(_ project: Project) throws -> Data {
    guard let report else { throw AppError("Сначала откройте отчёт.") }
    let ids = index.ids(in: project)
    let rows = ids.compactMap { index.items[$0] }.sorted {
      ($0.bytes ?? -1, $0.id) > ($1.bytes ?? -1, $1.id)
    }
    let top: [[String: Any]] = rows.prefix(6).map {
      [
        "id": $0.id, "title": String($0.title.prefix(160)), "size": $0.size, "rule": $0.rule,
        "verdict": $0.verdict.rawValue, "ownerCount": index.owners[$0.id]?.count ?? 0,
      ]
    }
    let own = selected.filter { projectFor($0)?.id == project.id }
    let offer = offers[project.id].flatMap {
      $0.days == days && $0.scan == report.scanId ? $0 : nil
    }
    let ready = (offer?.items ?? []).filter { canSelect($0.pick) }
    func row(_ pick: Pick) -> [String: Any] {
      [
        "name": String(pick.name.prefix(200)), "path": String(pick.detail.prefix(400)),
        "finding": pick.parentID, "effect": pick.effect, "bytes": pick.bytes as Any? ?? NSNull(),
      ]
    }
    let brief: [String: Any] = [
      "name": project.name, "root": project.path, "links": ids.count,
      "sessions": project.sessions.count, "scannedAt": report.scannedAt, "largest": top,
    ]
    let held = notebook.entries.values.filter {
      ids.contains($0.target.finding) && $0.mark?.holds == true
    }
    let payload: [String: Any] = [
      "access": AgentClient.access,
      "brief": brief, "project": project.id, "scan": report.scanId,
      "days": days, "selectedCount": own.count, "selected": own.prefix(80).map(row),
      "selectionKey": Self.selectionKey(own),
      "choicesChecked": offer != nil, "eligibleCount": ready.count,
      "eligible": ready.prefix(80).map { row($0.pick) },
      "issues": Array((offer?.issues ?? []).prefix(12)), "holdCount": held.count,
      "holds": held.prefix(80).map {
        ["finding": $0.target.finding, "relative": $0.target.relative ?? ""]
      },
    ]
    return try JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys])
  }
}
