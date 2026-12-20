import Foundation

/// What one project's board knows of its rows, and how the owner's choice is carried from one
/// survey to the next.
extension Board.Desk {
  /// The survey's rows with their parents, then the children of unfolded folders. A child that
  /// is a row of the survey already stays where the survey put it.
  mutating func reindex() {
    var known: [String: Survey.Row] = [:]
    var parents: [String: String] = [:]
    var groups: [String: String] = [:]
    for group in survey?.groups ?? [] {
      for row in group.rows {
        known[row.id] = row
        groups[row.id] = group.id
        if let parent = row.parent { parents[row.id] = parent }
      }
    }
    for folder in order {
      for row in listings[folder]?.rows ?? [] where known[row.id] == nil {
        known[row.id] = row
        parents[row.id] = folder
      }
    }
    (self.known, self.parents, self.groups) = (known, parents, groups)
  }
  /// A row the board shows, or one the owner ticked that it no longer shows.
  func row(_ id: String) -> Survey.Row? { known[id] ?? kept[id] }
  func listing(holding id: String) -> Board.Listing? {
    parents[id].flatMap { listings[$0] }.flatMap { $0.rows.contains { $0.id == id } ? $0 : nil }
  }
  func ancestors(_ id: String) -> [String] {
    var above: [String] = []
    var next = parents[id]
    while let up = next, !above.contains(up), up != id {
      above.append(up)
      next = parents[up]
    }
    return above
  }
  func depth(_ id: String) -> Int { ancestors(id).count }
  /// Goes with a ticked folder above it.
  func taken(_ id: String) -> Bool { ancestors(id).contains { cut.contains($0) } }
  func group(of id: String) -> String? {
    groups[id] ?? ancestors(id).lazy.compactMap { groups[$0] }.first ?? keptGroups[id]
  }
  /// A row of the Git store: it acts on the whole store and has no size of its own.
  func store(_ id: String) -> Bool { group(of: id) == "history" }
  /// Ticks a row. The rows inside it go with it; those whose lock the owner opened keep their
  /// own tick, since the engine asks for that press as well.
  mutating func take(_ id: String) {
    cut.insert(id)
    remember(id)
    for other in cut where other != id && !unlock.contains(other) && ancestors(other).contains(id) {
      drop(other)
    }
  }
  /// The row as the owner saw it when pressing.
  mutating func remember(_ id: String) {
    kept[id] = known[id] ?? kept[id]
    keptGroups[id] = group(of: id)
  }
  mutating func drop(_ id: String) {
    cut.remove(id)
    unlock.remove(id)
    kept[id] = nil
    keptGroups[id] = nil
  }
  /// The rows that go on their own, without a ticked folder above them.
  var going: [Survey.Row] { cut.filter { !taken($0) }.compactMap(row) }

  /// Takes a new survey in place of the old one and carries the choice over by row: a tick
  /// stays on a row that is still there and still free, an opened lock on a row still locked
  /// for the same reason, an unfolded folder while it is still there. A ticked row the survey
  /// does not show is kept while its group shows only part of its rows; any other is gone.
  mutating func replace(with new: Survey) {
    survey = new
    // A folder that went takes its listing and the listings below it.
    for folder in order where known[folder] == nil {
      listings[folder] = nil
      open.remove(folder)
    }
    order = order.filter { listings[$0] != nil }
    // Groups that show only a part of their rows, by the group a ticked row was in.
    let kept = keptGroups
    let partial = Set(new.groups.filter { $0.more != nil }.map(\.id))
    carry { id in kept[id].map(partial.contains) ?? false }
  }
  /// A folder read again: its children are what the engine holds now, `nil` when it no longer
  /// unfolds the folder. A tick on a child is carried over as for the survey.
  mutating func relist(_ folder: String, _ found: Unfolded?) {
    guard var listing = listings[folder] else { return }
    let before = Set(listing.rows.map(\.id))
    if let found {
      (listing.rows, listing.more) = (found.rows, found.more)
      listings[folder] = listing
    } else {
      listings[folder] = nil
      order.removeAll { $0 == folder }
      open.remove(folder)
    }
    let partly = found?.more != nil
    carry(only: before) { _ in partly }
  }
  /// The carrying over itself, for every ticked or opened row, or for `only` these.
  private mutating func carry(only: Set<String>? = nil, partly: (String) -> Bool) {
    for id in cut.union(unlock) where only?.contains(id) ?? true {
      let before = kept[id]
      guard let now = known[id] else {
        // A tick goes unless its group was cut short; an opened lock goes always, as it cannot
        // be looked at again.
        if unlock.contains(id) || !partly(id) {
          drop(id)
          dropped += 1
        }
        continue
      }
      let holds =
        unlock.contains(id)
        ? now.state == .locked && now.reason == before?.reason : now.state == .free
      if holds {
        kept[id] = now
      } else {
        drop(id)
        dropped += 1
      }
    }
  }
}

extension Board {
  /// The choice as the engine reads it: what is ticked, what the owner opened, and only the
  /// unfolded folders a ticked row lies in, so that a folder unfolded once and gone since
  /// never stands in the way of a plan for another row.
  func choice(_ project: String, snapshot: Bool) -> Choice? {
    guard let desk = desks[project] else { return nil }
    let needed = Set(desk.cut.union(desk.unlock).flatMap { desk.ancestors($0) })
    return Choice(
      cut: desk.cut.sorted(), unlock: desk.unlock.sorted(),
      inside: desk.order.filter { needed.contains($0) && desk.listings[$0] != nil },
      snapshot: snapshot)
  }
}
