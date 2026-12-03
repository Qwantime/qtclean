import Foundation

struct AgentBrief: Encodable {
    struct Item: Encodable {
        let id, rule: String
        let group: Category
        let verdict: Verdict
        let bytes: Int64?
        let evidence: [String]
    }
    let schema = 1
    let scanId: String
    let findings: [Item]
    init(_ report: Report, includeBranches: Bool) {
        scanId = report.scanId
        findings = report.findings.map { f in
            // Only built-in Git evidence can leave the machine in an exported brief.
            let git = ["git-worktree", "git-unresolved"].contains(f.rule)
            let facts = git ? f.evidence.filter { includeBranches || !$0.hasPrefix("Ветка:") } : []
            return Item(id: f.id, rule: f.rule, group: f.group, verdict: f.verdict, bytes: f.bytes, evidence: facts)
        }
    }
}
struct Annotations: Codable {
    struct Note: Codable { let id, text: String }
    let schema: Int
    let scanId: String
    let notes: [Note]

    static func validate(_ data: Data, for report: Report) throws -> Self {
        guard data.count <= 1024 * 1024 else { throw AppError("Файл пометок превышает 1 МБ.") }
        let value = try JSONDecoder.wire.decode(Self.self, from: data)
        let known = Set(report.findings.map(\.id))
        var seen = Set<String>()
        guard value.schema == 1, value.scanId == report.scanId,
              value.notes.allSatisfy({ note in
                  known.contains(note.id) && seen.insert(note.id).inserted && !note.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && note.text.count <= 500
              }) else { throw AppError("Пометки должны относиться к этому сканированию и содержать до 500 символов на запись.") }
        return value
    }
}
