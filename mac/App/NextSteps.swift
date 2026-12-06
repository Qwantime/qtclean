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

  /// Tool caches the engine calls rebuildable, each a folder of its own.
  var quickCandidates: [Finding] {
    (report?.findings ?? []).filter {
      $0.verdict == .rebuildable && $0.ownerDecides && !hasLeft($0)
    }
    .sorted { ($0.bytes ?? 0, $1.id) > ($1.bytes ?? 0, $0.id) }
  }
  /// The same selection a list row makes: the engine's token for the folder as it stands now.
  /// Locked data never enters a quick cleanup.
  func quickPick(_ item: Finding) -> Pick? {
    guard let path = item.path, let option = ownerOptions[path], !option.locked,
      let pick = Pick(
        parent: item, path: path, name: item.title, bytes: item.bytes, option: option),
      canSelect(pick)
    else { return nil }
    return pick
  }
  var quickPicks: [Pick] { quickCandidates.compactMap(quickPick) }
  var readyBytes: Int64? {
    let candidates = quickCandidates
    if !candidates.isEmpty, !candidates.contains(where: { ownerOptions[$0.path ?? ""] != nil }) {
      return nil
    }
    return quickPicks.compactMap(\.bytes).reduce(0, +)
  }
  /// Selects the chosen caches and confirms exactly them. Anything else the owner selected
  /// stays in the selection.
  func freeNow(_ chosen: [Pick]) {
    guard busy == nil else { return }
    addPicks(chosen)
    runBatch(chosen.filter { picks[$0.id]?.token == $0.token }, assisted: false)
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
