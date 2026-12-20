import Foundation

/// What the owner ticks. A look starts from the default, the engine's smart rows less what
/// runs, and puts back on top of it what the owner ticked and unticked by hand. A group's tick
/// never takes more than the owner sees: on the card only the safe set, or the Trash, which is
/// one object its sheet names; on the page only the rows the search shows, and never the cache
/// of an application that runs.
extension Sweep {
  /// The key a row keeps across looks: its way and its path, so that a folder that passes
  /// from the tools to the applications is still the same; for the Trash its group, since the
  /// Trash's id names what lay in it.
  static func key(_ row: SweepRow, in group: SweepGroup) -> String {
    if group.way == .empty { return "group:" + group.id }
    guard !row.path.isEmpty else { return row.id }
    return (group.way?.rawValue ?? "unknown") + ":" + row.path
  }
  /// A row the owner may tick: free, in a group whose way this version knows.
  func can(_ row: SweepRow, in group: SweepGroup) -> Bool { row.free && group.way != nil }
  /// What a group gives without being asked: what the engine marks smart, less what runs.
  func safe(_ group: SweepGroup) -> [SweepRow] {
    group.rows.filter { can($0, in: group) && $0.smart && !running($0) }
  }
  /// The default with the owner's own ticks and unticks on top, where the row is still
  /// there and free.
  func choice(_ groups: [SweepGroup]) -> Set<String> {
    var on = Set<String>()
    for group in groups {
      for row in group.rows where can(row, in: group) {
        let plain = row.smart && !running(row)
        if byHand[Self.key(row, in: group)] ?? plain { on.insert(row.id) }
      }
    }
    return on
  }
  /// Ticks or unticks a row as the owner's own choice. A row ticked while its application
  /// runs is taken even if the application still runs at the press.
  func set(_ row: SweepRow, in group: SweepGroup, _ on: Bool) {
    guard can(row, in: group) else { return }
    let key = Self.key(row, in: group)
    if on {
      ticked.insert(row.id)
      if running(row) { consented.insert(key) }
      unticked[key] = nil
    } else {
      ticked.remove(row.id)
      unticked[key] = Date().timeIntervalSince1970
    }
    byHand[key] = on
    world.memory?.set(unticked, forKey: Self.unticks)
  }
  /// A look notes when the rows of the owner's unticks were seen, and forgets the unticks of
  /// rows not seen for thirty days, so the set cannot grow for ever.
  func remember(_ groups: [SweepGroup]) {
    let now = Date().timeIntervalSince1970
    let keys = Set(groups.flatMap { group in group.rows.map { Self.key($0, in: group) } })
    for key in unticked.keys where keys.contains(key) { unticked[key] = now }
    for (key, at) in unticked where now - at > 30 * 86400 {
      unticked[key] = nil
      byHand[key] = nil
    }
    world.memory?.set(unticked, forKey: Self.unticks)
  }
  func toggle(_ row: SweepRow) {
    guard let group = groups?.first(where: { $0.rows.contains { $0.id == row.id } }) else {
      return
    }
    set(row, in: group, !ticked.contains(row.id))
  }

  /// What a group's tick on the card stands for: its safe set, or the one object of a group
  /// that is one, the Trash or Docker's build cache. Neither is ever part of the default.
  func cardRows(_ group: SweepGroup) -> [SweepRow] {
    group.single ? group.rows.filter { can($0, in: group) } : safe(group)
  }
  /// The card's tick: nil when there is neither a row it stands for nor a ticked one.
  func cardTick(_ group: SweepGroup) -> Tick? {
    let on = Set(group.rows.filter { ticked.contains($0.id) }.map(\.id))
    let rows = Set(cardRows(group).map(\.id))
    if on.isEmpty { return rows.isEmpty ? nil : .empty }
    return on == rows ? .full : .part
  }
  /// Switches a group between nothing and what its card tick stands for.
  func cardToggle(_ group: SweepGroup) {
    if group.rows.contains(where: { ticked.contains($0.id) }) {
      for row in group.rows { set(row, in: group, false) }
    } else {
      for row in cardRows(group) { set(row, in: group, true) }
    }
  }
  /// The rows a group's tick on the page stands for: those the search shows, less what runs.
  func pageRows(_ group: SweepGroup, rows: [SweepRow]) -> [SweepRow] {
    rows.filter { can($0, in: group) && !running($0) }
  }
  func pageTick(_ group: SweepGroup, rows: [SweepRow]) -> Tick? {
    let rows = pageRows(group, rows: rows)
    guard !rows.isEmpty else { return nil }
    let on = rows.filter { ticked.contains($0.id) }.count
    return on == 0 ? .empty : on == rows.count ? .full : .part
  }
  func pageToggle(_ group: SweepGroup, rows: [SweepRow]) {
    let rows = pageRows(group, rows: rows)
    let all = rows.allSatisfy { ticked.contains($0.id) }
    for row in rows { set(row, in: group, !all) }
  }
  /// Why the Trash's row cannot be ticked now.
  var trashTrouble: String {
    guard let trash = groups?.first(where: { $0.way == .empty }) else {
      return "её больше нет в списке."
    }
    if let denied = trash.denied { return denied }
    guard let row = trash.rows.first else { return "она пуста." }
    return row.reason ?? "её сейчас нельзя отметить."
  }
  /// What is ticked beyond what the card's ticks stand for: by hand, row by row on the page.
  var beyond: Int64 {
    chosen.filter { pick in
      !(pick.group.single || (pick.row.smart && !running(pick.row)))
    }
    .compactMap(\.row.bytes).reduce(0, +)
  }

  /// Decides at the press, from one look at what runs now: the cache of an application that
  /// started since the look stays, unless the owner ticked that very row while it showed
  /// «приложение запущено».
  func screen(_ picks: [Pick]) -> (send: [Pick], skipped: [String]) {
    live = Self.lowered(world.running())
    var send: [Pick] = []
    var skipped: [String] = []
    for pick in picks {
      if running(pick.row) && !consented.contains(Self.key(pick.row, in: pick.group)) {
        skipped.append(named(pick.row) ?? pick.row.name)
      } else {
        send.append(pick)
      }
    }
    return (send, skipped)
  }
  /// Opens the Trash's sheet for exactly these rows of the last look.
  func freeze(_ screened: (send: [Pick], skipped: [String])) {
    frozen = Frozen(rows: screened.send, skipped: screened.skipped, look: looks)
    confirming = true
  }
}

/// What a run did, worded for the card and the page. It names no cause for a difference
/// between what was deleted and what the disk gained.
struct SweepDone: Equatable {
  struct Kept: Equatable {
    let what, reason: String
  }
  let freed: Int64
  let gained: Int64?
  let trashed: Int64
  let kept: [Kept]
  /// Caches of applications that started since the look, left where they are.
  var skipped: [String] = []
  /// What Docker gave back of its build cache.
  var docker: Int64? = nil
  /// Nothing was deleted, moved or emptied.
  var nothing = false
  var headline: String {
    if nothing { return "Ничего не удалено." }
    let size = Finding.format
    guard let gained else { return "Удалено " + size(freed) + "." }
    if gained == 0, freed > 0 {
      return "Удалено " + size(freed) + ". Свободное место пока не изменилось."
    }
    if freed - gained > max(freed / 10, 100_000_000) {
      return "Удалено " + size(freed) + ", на диске прибавилось " + size(gained) + "."
    }
    return "Освобождено " + size(freed) + "."
  }
  var lines: [String] {
    let quiet = !nothing && freed == 0 && (trashed > 0 || !kept.isEmpty)
    var lines: [String] = quiet ? [] : [headline]
    if let docker { lines.append("Кэш сборки Docker: удалено " + Finding.format(docker) + ".") }
    if trashed > 0 { lines.append("В Корзину ушло " + Finding.format(trashed) + ".") }
    if !skipped.isEmpty {
      lines.append(
        "Не тронуто, потому что приложение запущено: " + skipped.joined(separator: ", ") + ".")
    }
    return lines
  }
}
