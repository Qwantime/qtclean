import Foundation

/// What an export asks of the disk itself: how much room a folder has, where a path really
/// leads, and which folders on the way to its destination are not there yet, so that the
/// folders it made can go again when no file came of the run.
extension Export {
  /// The free bytes of the volume that holds `path`, or of its nearest folder that exists.
  nonisolated static func room(_ path: String) -> Int64? {
    var url = URL(fileURLWithPath: path)
    while !FileManager.default.fileExists(atPath: url.path), url.pathComponents.count > 1 {
      url.deleteLastPathComponent()
    }
    let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityKey])
    return values?.volumeAvailableCapacity.map(Int64.init)
  }
  /// A path as the disk resolves it, so that a link does not hide the project around it.
  nonisolated static func real(_ path: String) -> String {
    URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().path
  }
  /// The folders that are not there yet on the way to `path`, the deepest first.
  nonisolated static func missing(_ path: String) -> [String] {
    var missing: [String] = []
    var at = URL(fileURLWithPath: path).standardizedFileURL.path
    while !FileManager.default.fileExists(atPath: at), at != "/" {
      missing.append(at)
      at = (at as NSString).deletingLastPathComponent
    }
    return missing
  }
  /// Makes a folder and the folders above it that are missing.
  nonisolated static func makeFolder(_ path: String) throws {
    try FileManager.default.createDirectory(atPath: path, withIntermediateDirectories: true)
  }
}
