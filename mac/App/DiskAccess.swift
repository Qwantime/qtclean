import AppKit

/// Full Disk Access. macOS never offers it in a dialog: the owner switches it on once in
/// System Settings. With it the engine and the agent's commands read Downloads, other apps'
/// data and the Trash without a question for every folder.
enum DiskAccess {
  /// Reading the privacy database succeeds only with the grant, and asks nothing. The attempt
  /// also puts QtClean into the list in System Settings.
  static var granted: Bool {
    let database = FileManager.default.homeDirectoryForCurrentUser
      .appendingPathComponent("Library/Application Support/com.apple.TCC/TCC.db")
    guard let handle = try? FileHandle(forReadingFrom: database) else { return false }
    try? handle.close()
    return true
  }

  static func openSettings() {
    let pane = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension"
    if let url = URL(string: pane + "?Privacy_AllFiles") { NSWorkspace.shared.open(url) }
  }
}
