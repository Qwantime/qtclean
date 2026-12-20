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
  // A new inventory refreshes the desk. The terminal and its dialog stay.
  store.report = Report(
    schema: 1, revision: "test", scanId: "s2", scannedAt: 1_750_000_100,
    findings: [build, deps, volume], warnings: [], projects: [p])
  await store.terminals.activate(p, store: store)
  precondition(store.terminals.current?.socket == slot.socket)
  var deskScan: String?
  for _ in 0..<30 where deskScan != "s2" {
    try await Task.sleep(for: .milliseconds(50))
    let desk = try JSONSerialization.jsonObject(
      with: Data(contentsOf: slot.dir.appendingPathComponent("desk.json")))
    deskScan = (desk as? [String: Any])?["scan"] as? String
  }
  precondition(deskScan == "s2", "Терминал не получил новую проверку")
  func press(_ typed: String, plain: String, code: UInt16) {
    let key = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [.control], timestamp: 0,
      windowNumber: terminalWindow.windowNumber, context: nil, characters: typed,
      charactersIgnoringModifiers: plain, isARepeat: false, keyCode: code)!
    native.view.keyDown(with: key)
  }
  // Ctrl-C at the idle prompt used to end the console and take the screen with the answer.
  press("\u{03}", plain: "c", code: 8)
  try await Task.sleep(for: .milliseconds(700))
  precondition(
    store.terminals.problem == nil && native.attached, "Ctrl-C на пустой строке завершил терминал")
  // The program ends (Ctrl-D). Its last screen stays under a notice that offers a new dialog.
  press("\u{04}", plain: "d", code: 2)
  for _ in 0..<50 where store.terminals.problem == nil {
    try await Task.sleep(for: .milliseconds(100))
  }
  precondition(store.terminals.problem == "Сессия завершена")
  precondition(
    store.terminals.current?.socket == slot.socket && native.screenText.contains("atlas_pg"),
    "Экран пропал вместе с программой")
  try await NativeContracts.render(
    Inventory(store: store, destination: .project(p.id), tab: .links),
    to: folder.appendingPathComponent("project-terminal.png"), appearance: .darkAqua,
    size: NSSize(width: 1160, height: 740))
  await store.terminals.restart(p, store: store)
  precondition(
    store.terminals.problem == nil && store.terminals.current != nil
      && store.terminals.current?.socket != slot.socket, "Новый диалог не открылся")
  try await testCommandDraft(store: store, project: p)
  store.terminals.closeAll()
  for _ in 0..<20 where fm.fileExists(atPath: slot.socket) {
    try await Task.sleep(for: .milliseconds(100))
  }
  precondition(!fm.fileExists(atPath: slot.socket) && fm.fileExists(atPath: file.path))
  print("Project PTY, lazy provider launch, exact leaf toggle and owned-host shutdown passed.")
}

/// A command of «Команды» reaches the new dialog's line through the panel's draft, as
/// «Разобрать выбор» does, in place of what was typed there. Sent, it would start the agent:
/// here it stays a draft.
@MainActor
func testCommandDraft(store: Store, project: Project) async throws {
  guard let slot = store.terminals.current else { throw AppError("Нет нового диалога") }
  let pane = slot.pane
  for _ in 0..<100 where !pane.screenText.contains("Введите вопрос") {
    try await Task.sleep(for: .milliseconds(100))
  }
  final class Holder { var draft: TerminalDraft? }
  let holder = Holder()
  let typed = "мусор-в-строке"
  holder.draft = TerminalDraft(text: typed)
  let panel = TerminalPanel(
    store: store, project: project, compact: false, terminals: store.terminals,
    asks: store.terminals.asks,
    draft: Binding(get: { holder.draft }, set: { holder.draft = $0 }))
  let window = NSWindow(
    contentRect: NSRect(x: -20000, y: -20000, width: 920, height: 420), styleMask: [.borderless],
    backing: .buffered, defer: false)
  window.isReleasedWhenClosed = false
  window.contentView = NSHostingView(rootView: panel)
  window.orderBack(nil)
  defer {
    window.orderOut(nil)
    window.contentView = nil
  }
  for _ in 0..<100 where !pane.screenText.contains(typed) {
    try await Task.sleep(for: .milliseconds(100))
  }
  guard pane.screenText.contains(typed), holder.draft == nil else {
    throw AppError("Черновик не дошёл до терминала: " + String(pane.screenText.suffix(600)))
  }
  var order = TerminalCommand.squeeze.order
  order.send = false
  order.deliver(to: pane)
  for _ in 0..<100
  where !pane.screenText.contains(TerminalCommand.squeeze.draft) || pane.screenText.contains(typed)
  {
    try await Task.sleep(for: .milliseconds(100))
  }
  guard pane.screenText.contains(TerminalCommand.squeeze.draft), !pane.screenText.contains(typed),
    !FileManager.default.fileExists(atPath: slot.dir.appendingPathComponent("desk.started").path)
  else {
    throw AppError("Команда не заменила набранное: " + String(pane.screenText.suffix(600)))
  }
  print("A draft reached the terminal's line through the panel, and a command replaced it, unsent.")
}
