import AppKit
import QtbarTerminalKit
import SwiftUI

@MainActor
func testProjectTerminalAndChoices(folder: URL, live: Bool) async throws {
  let fm = FileManager.default
  let app = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent(
    "build/QtClean.app/Contents")
  let runtime = TerminalResources(
    engine: app.appendingPathComponent("MacOS/qtclean-engine"),
    host: app.appendingPathComponent("MacOS/qtbar-terminal-host"),
    guide: app.appendingPathComponent("Resources/project-agent.md"))
  let root = URL(fileURLWithPath: "/private/tmp", isDirectory: true)
    .appendingPathComponent("qtclean-desk-test-" + UUID().uuidString)
  try fm.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? fm.removeItem(at: root) }
  let path = root.appendingPathComponent("atlas")
  try fm.createDirectory(at: path, withIntermediateDirectories: false)
  let marker = "receipt-" + String(UUID().uuidString.prefix(8))
  let file = path.appendingPathComponent(marker)
  try Data("fixture".utf8).write(to: file)
  let build = Finding(
    id: "webpack", rule: "next-build", title: "Next.js", group: .build, verdict: .review,
    path: path.appendingPathComponent(".next").path, bytes: 6000, partial: false,
    evidence: ["Подтверждена замена"], cleanup: "webpack")
  let deps = Finding(
    id: "deps", rule: "node-modules", title: "Node.js", group: .packages, verdict: .review,
    path: path.appendingPathComponent("node_modules").path, bytes: 9000, partial: false,
    evidence: [], cleanup: "dependency")
  let volume = Finding(
    id: "vol", rule: "docker-volume", title: "atlas_pg", group: .docker, verdict: .protected,
    path: nil, bytes: 42_000_000_000, partial: false, evidence: ["Один контейнер использует том"],
    cleanup: nil)
  let p = Project(
    id: "atlas", path: path.path,
    links: [build, deps, volume].map { .init(findingId: $0.id, relation: "directory") },
    sessions: [])
  let report = Report(
    schema: 1, revision: "test", scanId: "s", scannedAt: 1_750_000_000,
    findings: [build, deps, volume], warnings: [], projects: [p])
  try JSONEncoder.wire.encode(report).write(to: root.appendingPathComponent("last.json"))
  let leaf = CacheChoice(
    title: "cache.old", reason: nil, path: build.path! + "/cache.old", bytes: 640, token: "test")
  let store = Store(
    load: false, storage: root, terminalResources: runtime,
    runner: { args in
      // Whole-folder decisions are outside this contract: every folder answers "no option".
      if args.first == "owner-preview" { return Data("[]".utf8) }
      guard args.first == "choices" else { throw AppError("Неожиданное действие") }
      return try JSONEncoder.wire.encode(args.contains("webpack") ? [leaf] : [])
    })
  store.report = report
  defer { store.terminals.closeAll() }
  let offer = try await store.loadOffer(p)
  precondition(offer.items.map(\.id) == [leaf.path])
  let actionWindow = NSWindow(
    contentRect: NSRect(x: -20000, y: -20000, width: 900, height: 420), styleMask: [.borderless],
    backing: .buffered, defer: false)
  let list = NSHostingView(
    rootView: AvailableActions(
      store: store, project: p, parents: [volume, deps, build],
      query: "cache.old", order: .largest, inspect: { _ in }, showAll: {}))
  actionWindow.contentView = list
  actionWindow.orderBack(nil)
  defer { actionWindow.orderOut(nil) }
  for _ in 0..<80 {
    if NativeContracts.button("choose-" + leaf.path, in: list) != nil { break }
    try await Task.sleep(for: .milliseconds(25))
  }
  guard let choice = NativeContracts.button("choose-" + leaf.path, in: list), choice.isEnabled
  else {
    throw AppError("Фильтр не предоставил точечный выбор")
  }
  choice.performClick(nil)
  precondition(store.picks.count == 1 && store.history.isEmpty)
  await store.terminals.activate(p, store: store)
  guard let slot = store.terminals.current else {
    throw AppError(store.terminals.problem ?? "Нет PTY")
  }
  let native = slot.pane
  let terminalWindow = NSWindow(
    contentRect: NSRect(x: -20000, y: -20000, width: 920, height: 490),
    styleMask: [.borderless], backing: .buffered, defer: false)
  terminalWindow.contentView = native.view
  terminalWindow.orderBack(nil)
  defer { terminalWindow.orderOut(nil) }
  func waitFor(_ text: String, seconds: Int) async throws {
    for _ in 0..<(seconds * 10) {
      if native.screenText.contains(text) { return }
      try await Task.sleep(for: .milliseconds(100))
    }
    throw AppError(
      "PTY не показал ожидаемый результат. Экран: " + String(native.screenText.suffix(2300)))
  }
  try await waitFor("atlas_pg", seconds: 10)
  precondition(!fm.fileExists(atPath: slot.dir.appendingPathComponent("desk.started").path))
  await store.terminals.activate(p, store: store)
  precondition(store.terminals.current?.socket == slot.socket)
  if live {
    native.draft(
      "Вызови QtClean contents для основной папки и selection. Напиши имя файла receipt-* и выбранный объект. Только чтение."
    )
    let enter = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
      windowNumber: terminalWindow.windowNumber, context: nil, characters: "\r",
      charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!
    native.view.keyDown(with: enter)
    try await waitFor(marker, seconds: 100)
    try await waitFor("cache.old", seconds: 25)
    print(
      "The live embedded agent returned the synthetic filename and selected leaf through project MCP.")
  }
  try await NativeContracts.render(
    Inventory(store: store, destination: .project(p.id)),
    to: folder.appendingPathComponent("project-terminal.png"), appearance: .darkAqua,
    size: NSSize(width: 1160, height: 740))
  store.terminals.closeAll()
  for _ in 0..<20 where fm.fileExists(atPath: slot.socket) {
    try await Task.sleep(for: .milliseconds(100))
  }
  precondition(!fm.fileExists(atPath: slot.socket) && fm.fileExists(atPath: file.path))
  print("Project PTY, lazy provider launch, exact leaf toggle and owned-host shutdown passed.")
}
