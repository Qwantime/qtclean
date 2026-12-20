import Foundation

/// The figures behind the waterline: the disk, what was found in it and what can go now.
struct Depths: Equatable {
  let disk: DiskSpace?
  /// Leftovers still on the disk.
  let found: Int64
  /// What the engine lets go right now. Unknown while it is still checking.
  let ready: Int64?

  var level: Level {
    guard let disk, disk.total > 0 else { return .dry }
    let total = Double(disk.total)
    let water = Double(disk.used) / total
    return Level(
      water: water, sediment: min(Double(found) / total, water),
      ready: min(Double(ready ?? 0) / total, water))
  }
  /// From here the surface turns coral.
  var nearlyFull: Bool { level.water >= 0.9 }
}

/// What the overview offers to do next, read from the report.
extension Store {
  var depths: Depths {
    // The live reading of the volume, or what the engine saw when the system gives none.
    Depths(
      disk: soundings.disk ?? report?.volume, found: max(0, index.found - freed),
      ready: readyBytes)
  }

  /// What the quick clean's button frees at once. Unknown until the first sweep.
  var readyBytes: Int64? { sweep.groups == nil ? nil : sweep.now }
  /// The overview's line about what can go now. None when the quick clean's look failed
  /// and nothing earlier is known: the card says why.
  var readyLine: String? {
    if let ready = readyBytes {
      return ready > 0 ? Finding.format(ready) + " можно убрать сейчас" : "Быстрых кэшей сейчас нет"
    }
    return sweep.blind ? nil : "Проверяем, что можно убрать сейчас…"
  }

  /// A project's build or its dependencies that nothing touched for more than thirty days.
  func isStale(_ item: Finding) -> Bool {
    guard item.group == .build || item.group == .packages, index.owners[item.id] != nil,
      !hasLeft(item), let at = assessment(item)?.at, at > 0
    else { return false }
    return at < Date().timeIntervalSince1970 - 30 * 86400
  }
  var staleLeftovers: (projects: Int, bytes: Int64) {
    let rows = (report?.findings ?? []).filter(isStale)
    let owners = Set(rows.flatMap { index.owners[$0.id]?.map(\.id) ?? [] })
    return (owners.count, index.weight(Set(rows.map(\.id))))
  }
  /// Logs and histories the coding agents keep of their sessions.
  var sessionLogs: (count: Int, bytes: Int64) {
    let rows = (report?.findings ?? []).filter {
      $0.group == .agents && ($0.rule.hasSuffix("-session") || $0.rule.hasSuffix("-history"))
        && !hasLeft($0)
    }
    return (rows.count, rows.compactMap(\.bytes).reduce(0, +))
  }
  /// The disk image of the Docker virtual machine and the build cache inside it.
  var dockerDisk: (image: Int64, buildCache: Int64?)? {
    let findings = report?.findings ?? []
    guard let image = findings.first(where: { $0.rule == "docker-vm" })?.bytes else { return nil }
    return (image, findings.first { $0.rule == "docker-build" }?.bytes)
  }
}
