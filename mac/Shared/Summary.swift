import Foundation

struct ScanSummary: Codable, Equatable {
    let scannedAt: Date
    let findings: Int
    let worktrees: Int?

    static var location: URL? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "QtCleanGroup") as? String else { return nil }
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
            .appendingPathComponent("scan-summary-v1.json")
    }

    static func read() -> Self? {
        guard let url = location, let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }

    func save() throws {
        guard let url = Self.location else { throw CocoaError(.fileWriteNoPermission) }
        try JSONEncoder().encode(self).write(to: url, options: .atomic)
    }
}
