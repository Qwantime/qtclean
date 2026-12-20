import AppKit

/// What the quick clean asks of this Mac beyond the engine: which applications run, where an
/// application is installed, how much space macOS purges by itself, and where the owner's
/// leave to look into folders macOS asks about is kept. The store gives it to the sweep; the
/// live answers are the default.
struct SweepWorld {
  /// Bundle identifiers of the applications that run now, in one snapshot.
  var running: @MainActor () -> Set<String>
  /// The installed application with this bundle identifier.
  var app: @MainActor (String) -> SweepApp?
  var purgeable: () -> Int64?
  /// Where the owner's «Проверить» is remembered; nothing is kept without it.
  var memory: UserDefaults?

  static let live = SweepWorld(
    running: { Set(NSWorkspace.shared.runningApplications.compactMap(\.bundleIdentifier)) },
    app: SweepApp.installed, purgeable: purgeableSpace, memory: .standard)

  /// What macOS counts as available for important use beyond the plain free space: files it
  /// purges by itself when space runs short.
  static func purgeableSpace() -> Int64? {
    let home = FileManager.default.homeDirectoryForCurrentUser
    let keys: Set<URLResourceKey> = [
      .volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey,
    ]
    guard let values = try? home.resourceValues(forKeys: keys),
      let important = values.volumeAvailableCapacityForImportantUsage,
      let free = values.volumeAvailableCapacity
    else { return nil }
    return max(0, important - Int64(free))
  }
}

/// An application on this Mac, as the system names and draws it.
struct SweepApp {
  let name: String
  let icon: NSImage?
  @MainActor static func installed(_ id: String) -> SweepApp? {
    guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) else {
      return nil
    }
    let shown = FileManager.default.displayName(atPath: url.path)
    return SweepApp(
      name: shown.hasSuffix(".app") ? String(shown.dropLast(4)) : shown,
      icon: NSWorkspace.shared.icon(forFile: url.path))
  }
}
