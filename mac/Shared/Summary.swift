import Foundation

struct ScanSummary: Codable, Equatable {
    let scannedAt: Date
    let findings: Int
    let worktrees: Int?

    private static let key = "scan.summary.v1"
    static var isConfigured: Bool { Bundle.main.object(forInfoDictionaryKey: "QtCleanGroup") is String }
    private static var shared: UserDefaults? {
        guard let name = Bundle.main.object(forInfoDictionaryKey: "QtCleanGroup") as? String else { return nil }
        return UserDefaults(suiteName: name)
    }

    static func read(from suite: UserDefaults? = nil) -> Self? {
        guard let data = (suite ?? shared)?.data(forKey: key) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }
    func save(to suite: UserDefaults? = nil) throws {
        guard let defaults = suite ?? Self.shared else { throw CocoaError(.fileWriteNoPermission) }
        defaults.set(try JSONEncoder().encode(self), forKey: Self.key)
    }
}
