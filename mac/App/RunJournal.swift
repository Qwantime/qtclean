import Foundation

/// An export or an import whose end QtClean may not see. Its line enters the journal of the
/// last cleanup on the disk as it starts and leaves it once its end is seen, so that when the
/// app ends first, by a quit that waited in vain or in any other way, the next launch shows
/// what ran, where to, and that its end was not seen. The journal on screen is not touched
/// while the run goes: the line is written to its file alone.
extension Archive {
  static let journal = "last-cleanup.json"

  /// The line of a run that begins now: what runs, where to, when it began and that its end
  /// was not seen. The journal shows the last in one short line. `began` agrees with the name.
  static func unseen(_ name: String, to place: String, began: String) -> CleanupRecord {
    let day = Date().formatted(.dateTime.day().month(.abbreviated).locale(Wording.locale))
    let time = Date().formatted(.dateTime.hour().minute().locale(Wording.locale))
    return CleanupRecord(
      id: "unseen/" + UUID().uuidString, name: name,
      detail: (place as NSString).abbreviatingWithTildeInPath,
      effect: "\(began) \(day) в \(time) · конец не виден")
  }
  /// Puts the line into the journal's file, once.
  func remember(_ line: CleanupRecord) {
    guard var lines = journaled(), !lines.contains(where: { $0.id == line.id }) else { return }
    lines.append(line)
    write(lines)
  }
  /// Takes the line out of the journal's file: its run's end was seen.
  func forget(_ line: CleanupRecord) {
    guard var lines = journaled(), lines.contains(where: { $0.id == line.id }) else { return }
    lines.removeAll { $0.id == line.id }
    write(lines)
  }
  /// The journal's lines as its file holds them; none when there is no file yet, and `nil`
  /// when a file is there that cannot be read, which is then left alone.
  private func journaled() -> [CleanupRecord]? {
    let file = folder.appendingPathComponent(Self.journal)
    guard let data = try? Data(contentsOf: file) else {
      return FileManager.default.fileExists(atPath: file.path) ? nil : []
    }
    return try? JSONDecoder.wire.decode([CleanupRecord].self, from: data)
  }
  /// Writes the journal's file as the store does: only the owner reads it.
  private func write(_ lines: [CleanupRecord]) {
    let fm = FileManager.default
    let file = folder.appendingPathComponent(Self.journal)
    try? fm.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    guard let data = try? JSONEncoder.wire.encode(lines),
      (try? data.write(to: file, options: .atomic)) != nil
    else { return }
    try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
  }
}
