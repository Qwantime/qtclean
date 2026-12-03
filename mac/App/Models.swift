import Foundation

enum Category: String, CaseIterable, Codable, Identifiable {
    case build, packages, docker, worktrees, workspace, agents
    var id: Self { self }
    var label: String {
        switch self {
        case .build: "Сборки"
        case .packages: "Пакеты"
        case .docker: "Docker"
        case .worktrees: "Worktree"
        case .workspace: "Проекты"
        case .agents: "Агенты"
        }
    }
    var icon: String {
        switch self {
        case .build: "hammer"
        case .packages: "shippingbox"
        case .docker: "square.3.layers.3d"
        case .worktrees: "arrow.triangle.branch"
        case .workspace: "folder"
        case .agents: "terminal"
        }
    }
}
enum Verdict: String, Codable {
    case rebuildable, review, protected
    var label: String {
        switch self {
        case .rebuildable: "Восстанавливаемый кэш"
        case .review: "Требует разбора"
        case .protected: "Сохранять"
        }
    }
    var icon: String {
        switch self {
        case .rebuildable: "arrow.clockwise.circle"
        case .review: "magnifyingglass.circle"
        case .protected: "lock.shield"
        }
    }
}
struct Finding: Codable, Identifiable {
    let id, rule, title: String
    let group: Category
    let verdict: Verdict
    let path: String?
    let bytes: Int64?
    let partial: Bool
    let evidence: [String]
    let cleanup: String?
    var size: String {
        guard let bytes else { return "—" }
        return (partial ? "≥ " : "") + Self.format(bytes)
    }
    static func format(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }
    var shortPath: String? { path.map { ($0 as NSString).abbreviatingWithTildeInPath } }
}
struct Report: Codable {
    let schema: Int
    let revision, scanId: String
    var quick: Bool? = nil
    var roots: [String]? = nil
    let scannedAt: Double
    let findings: [Finding]
    let warnings: [String]
    var date: Date { Date(timeIntervalSince1970: scannedAt) }
    var summary: ScanSummary {
        .init(scannedAt: date, findings: findings.count, worktrees: quick == true ? nil : findings.filter { $0.group == .worktrees }.count)
    }
    static func parse(_ data: Data) throws -> Self {
        let report = try JSONDecoder.wire.decode(Self.self, from: data)
        guard report.schema == 1, Set(report.findings.map(\.id)).count == report.findings.count else { throw AppError("Неподдерживаемая версия или повтор записей в отчёте.") }
        return report
    }
}
struct Plan: Decodable, Identifiable {
    struct Entry: Decodable { let path: String; let bytes: Int64 }
    let token, root, kind: String
    let days: Int
    let entries: [Entry]
    var id: String { token }
    var size: String { Finding.format(entries.reduce(0) { $0 + $1.bytes }) }
}
struct Outcome: Codable {
    struct Transfer: Codable { let source: String; let trash: String? }
    let moved: [Transfer]
    let stopped: String?
}
struct AppError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}
extension JSONDecoder {
    static var wire: JSONDecoder {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return d
    }
}
extension JSONEncoder {
    static var wire: JSONEncoder {
        let e = JSONEncoder()
        e.keyEncodingStrategy = .convertToSnakeCase
        e.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        return e
    }
}
