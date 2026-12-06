import Foundation

/// Agent notes accepted for a scan and the proposals waiting in the inbox.
extension Store {
  private var notesURL: URL { folder.appendingPathComponent("notes.json") }
  func loadNotes(for report: Report) {
    notes = [:]
    historical = []
    suggestions = [:]
    guard let data = try? Data(contentsOf: notesURL),
      let saved = try? JSONDecoder.wire.decode(Annotations.self, from: data)
    else { return }
    if saved.scanId == report.scanId, let current = try? Annotations.validate(data, for: report) {
      setNotes(current)
      return
    }
    for n in saved.notes where index.items[n.id] != nil {
      notes[n.id] = n.text
      historical.insert(n.id)
    }
  }
  private func incoming() -> [Annotations.Note] {
    guard let report else { return [] }
    let url = folder.appendingPathComponent("Proposals")
    let files =
      (try? FileManager.default.contentsOfDirectory(
        at: url, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
    let sorted = files.sorted { a, b in
      let key = Set([URLResourceKey.contentModificationDateKey])
      return ((try? a.resourceValues(forKeys: key).contentModificationDate) ?? .distantPast)
        < ((try? b.resourceValues(forKeys: key).contentModificationDate) ?? .distantPast)
    }
    var merged: [String: Annotations.Note] = [:]
    for file in sorted where file.pathExtension == "json" {
      if let data = try? Data(contentsOf: file),
        let result = try? Annotations.validate(data, for: report, kin: freshness.kin)
      {
        for n in result.notes { merged[n.id] = n }
      }
    }
    return merged.values.filter { n in
      guard let saved = suggestions[n.id] else { return true }
      return saved.text != n.text || n.projectId != saved.projectId
        || n.sessionId != saved.sessionId
    }.sorted { $0.id < $1.id }
  }
  func checkInbox() { pendingCount = incoming().count }
  func staged() {
    guard let report else { return }
    let list = incoming()
    pendingCount = list.count
    if list.isEmpty {
      message = "Для этой проверки пока нет новых предложений MCP."
    } else {
      proposals = Annotations(schema: 1, scanId: report.scanId, notes: list)
    }
  }
  func accept(_ value: Annotations) {
    guard value.scanId == report?.scanId else { return }
    do {
      if let before = try? Data(contentsOf: notesURL),
        let old = try? JSONDecoder.wire.decode(Annotations.self, from: before),
        old.scanId != value.scanId,
        old.scanId.count == 64 && old.scanId.allSatisfy({ $0.isHexDigit })
      {
        try persist(before, name: "notes-" + old.scanId + ".json")
      }
      var merged = suggestions
      for n in value.notes { merged[n.id] = n }
      let result = Annotations(schema: 1, scanId: value.scanId, notes: Array(merged.values))
      try persist(try JSONEncoder.wire.encode(result), name: "notes.json")
      setNotes(result)
      checkInbox()
      proposals = nil
      message = "Принято пометок · \(value.notes.count)"
    } catch { issue = error.localizedDescription }
  }
  /// A quiet refresh of the same shape gave the report a new scan id. The accepted notes
  /// describe the same findings, so they follow it.
  func rebindNotes() {
    guard let report, !suggestions.isEmpty else { return }
    let current = Annotations(schema: 1, scanId: report.scanId, notes: Array(suggestions.values))
    try? persist(try JSONEncoder.wire.encode(current), name: "notes.json")
  }
  private func setNotes(_ value: Annotations) {
    historical = []
    suggestions = Dictionary(uniqueKeysWithValues: value.notes.map { ($0.id, $0) })
    notes = suggestions.mapValues(\.text)
  }
}
