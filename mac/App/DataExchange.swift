import AppKit
import UniformTypeIdentifiers

/// Scope, rule catalog and the files exchanged with an external agent.
extension Store {
  /// Adds project folders to the scope of the next check.
  func addRoots() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.allowsMultipleSelection = true
    panel.prompt = "Добавить"
    if panel.runModal() == .OK {
      roots += panel.urls.map(\.path).filter { !roots.contains($0) }
      preferences.set(roots, forKey: "roots")
    }
  }
  /// Without its last folder the scope is the standard one again.
  func removeRoot(_ path: String) {
    roots.removeAll { $0 == path }
    if roots.isEmpty { defaultScope() } else { preferences.set(roots, forKey: "roots") }
  }
  func defaultScope() {
    roots = []
    preferences.removeObject(forKey: "roots")
  }
  func catalog() {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.json]
    if panel.runModal() == .OK {
      rules = panel.url?.path
      preferences.set(rules, forKey: "rules")
    }
  }
  func defaultCatalog() {
    rules = nil
    preferences.removeObject(forKey: "rules")
  }

  func exportBrief(includeBranches: Bool) {
    guard let report else { return }
    let panel = NSSavePanel()
    panel.allowedContentTypes = [.json]
    panel.nameFieldStringValue = "qtclean-review.json"
    guard panel.runModal() == .OK, let url = panel.url else { return }
    do {
      try JSONEncoder.wire.encode(AgentBrief(report, includeBranches: includeBranches)).write(
        to: url, options: .atomic)
    } catch { issue = error.localizedDescription }
  }
  func importNotes() {
    guard let report else { return }
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.json]
    guard panel.runModal() == .OK, let url = panel.url else { return }
    do {
      let handle = try FileHandle(forReadingFrom: url)
      defer { try? handle.close() }
      let data = try handle.read(upToCount: 1024 * 1024 + 1) ?? Data()
      let parsed = try Annotations.validate(data, for: report)
      proposals = parsed
    } catch { issue = error.localizedDescription }
  }
  func copyMCP(paths: Bool) {
    guard let url = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else { return }
    let config: [String: Any] = [
      "mcpServers": [
        "qtclean": ["command": url.path, "args": paths ? ["mcp", "--local-paths"] : ["mcp"]]
      ]
    ]
    if let data = try? JSONSerialization.data(
      withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    {
      NSPasteboard.general.clearContents()
      NSPasteboard.general.setString(String(decoding: data, as: UTF8.self), forType: .string)
      message = "Настройка MCP скопирована."
    }
  }
}
