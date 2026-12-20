import Foundation

struct AgentBrief: Encodable {
  struct Item: Encodable {
    let id, rule: String
    let group: Category
    let verdict: Verdict
    let assessment: Assessment?
    let bytes: Int64?
    let evidence: [String]
    let related: [String]
  }
  struct Directory: Encodable {
    let id: String
    let path: String?
    let links: [Project.Link]
    struct Thread: Encodable {
      let id: String
      let cwd: String?
      let updatedAt: Double
      let related: [String]
    }
    let sessions: [Thread]
  }
  let schema = 1
  let scanId: String
  let projects: [Directory]
  let findings: [Item]
  init(_ report: Report, includeBranches named: Bool) {
    scanId = report.scanId
    projects = (report.projects ?? []).map { p in
      Directory(
        id: p.id, path: named ? p.path : nil, links: p.links,
        sessions: p.sessions.map {
          .init(id: $0.id, cwd: named ? $0.cwd : nil, updatedAt: $0.updatedAt, related: $0.related)
        })
    }
    findings = report.findings.map { f in
      let git = ["git-worktree", "git-unresolved"].contains(f.rule)
      let facts =
        named
        ? [f.title] + [f.path].compactMap { $0 } + f.evidence
        : (git ? f.evidence.filter { !$0.hasPrefix("Ветка:") } : [])
      return Item(
        id: f.id, rule: f.rule, group: f.group, verdict: f.verdict, assessment: f.assessment,
        bytes: f.bytes, evidence: facts,
        related: f.related ?? [])
    }
  }
}
struct Annotations: Codable {
  struct Note: Codable {
    let id, text: String
    var projectId: String? = nil
    var sessionId: String? = nil
  }
  let schema: Int
  let scanId: String
  let notes: [Note]

  /// `kin` names earlier scans of the same shape: a note made for one of them fits this one.
  static func validate(_ data: Data, for report: Report, kin: Set<String> = []) throws -> Self {
    guard data.count <= 1024 * 1024 else { throw AppError("Файл пометок превышает 1 МБ.") }
    let value = try JSONDecoder.wire.decode(Self.self, from: data)
    let known = Set(report.findings.map(\.id))
    let projects = report.projects ?? []
    var seen = Set<String>()
    guard value.schema == 1, value.scanId == report.scanId || kin.contains(value.scanId),
      value.notes.allSatisfy({ note in
        known.contains(note.id) && seen.insert(note.id).inserted
          && !note.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
          && note.text.count <= 500
          && (note.projectId == nil || projects.contains { $0.id == note.projectId })
          && (note.sessionId == nil
            || projects.contains { p in
              (note.projectId == nil || p.id == note.projectId)
                && p.sessions.contains { $0.id == note.sessionId }
            })
      })
    else {
      throw AppError(
        "Проверьте номер сканирования, идентификаторы связей и длину пометок (до 500 символов).")
    }
    return value
  }
}
