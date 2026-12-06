import Foundation

/// Capacity of the volume that holds the home folder.
struct DiskSpace: Codable, Equatable {
    let free: Int64
    let total: Int64
    var used: Int64 { total - free }

    static func measure() -> Self? {
        let volume = FileManager.default.homeDirectoryForCurrentUser
        guard let values = try? volume.resourceValues(forKeys: [.volumeAvailableCapacityKey, .volumeTotalCapacityKey]),
              let free = values.volumeAvailableCapacity, let total = values.volumeTotalCapacity, total > 0 else { return nil }
        return .init(free: Int64(free), total: Int64(total))
    }
}
