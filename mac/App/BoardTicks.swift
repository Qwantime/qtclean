import Foundation

/// What the owner's presses do on a board. Nothing is ticked while a plan runs.
extension Board {
  /// A chip ticks exactly the rows of its preset. Pressed while lit, it clears the choice.
  func choose(_ preset: Preset, in project: String) {
    guard running == nil else { return }
    let lit = active(project) == preset
    edit(project) { desk in
      for id in desk.cut.union(desk.unlock) { desk.drop(id) }
      if !lit {
        for id in desk.survey?.presets?.ids(preset) ?? [] {
          desk.cut.insert(id)
          desk.remember(id)
        }
      }
      desk.preset = lit ? nil : preset
    }
  }
  /// The chip that is lit: pressed last, and all of its rows still go.
  func active(_ project: String) -> Preset? {
    guard let desk = desks[project], let preset = desk.preset else { return nil }
    let ids = desk.survey?.presets?.ids(preset) ?? []
    return ids.allSatisfy { desk.cut.contains($0) || desk.taken($0) } ? preset : nil
  }
  /// «Принять предложение»: the proposed rows that are free are ticked, besides what is
  /// ticked already. A locked row is never ticked by it: only the owner's press on that row's
  /// lock opens it.
  func accept(_ ids: [String], in project: String) {
    guard running == nil else { return }
    edit(project) { desk in
      let free = ids.filter { desk.row($0)?.state == .free }
      for id in free.sorted(by: { desk.depth($0) < desk.depth($1) })
      where !desk.cut.contains(id) && !desk.taken(id) {
        desk.take(id)
      }
    }
  }
  /// The chip whose set is exactly what is ticked, the one pressed last first: what a run of
  /// that choice is called.
  func exact(_ project: String) -> Preset? {
    guard let desk = desks[project], desk.unlock.isEmpty, let presets = desk.survey?.presets
    else { return nil }
    let order = [desk.preset].compactMap { $0 } + Preset.allCases
    return order.first { !presets.ids($0).isEmpty && Set(presets.ids($0)) == desk.cut }
  }
  /// The checkbox of a row. A locked row opens only by its lock; a held one never goes; a row
  /// a ticked folder takes is not toggled alone.
  func toggle(_ id: String, in project: String) {
    guard running == nil else { return }
    edit(project) { desk in
      guard let row = desk.row(id), row.state != .held, !desk.taken(id) else { return }
      if desk.cut.contains(id) {
        desk.drop(id)
      } else if row.state == .free {
        desk.take(id)
      }
    }
  }
  /// The owner's press on a row's lock: the row goes, and its lock is lifted by this press.
  func unlock(_ id: String, in project: String) {
    guard running == nil else { return }
    edit(project) { desk in
      guard desk.row(id)?.state == .locked else { return }
      desk.unlock.insert(id)
      desk.cut.insert(id)
      desk.remember(id)
    }
  }
  /// The tick of a group takes its free rows, or clears the group when they all go.
  func toggleGroup(_ id: String, in project: String) {
    guard running == nil, groupTick(id, in: project) != nil else { return }
    let all = groupTick(id, in: project) == .all
    edit(project) { desk in
      guard let group = desk.survey?.groups.first(where: { $0.id == id }) else { return }
      if all {
        for gone in desk.cut.union(desk.unlock) where desk.group(of: gone) == id {
          desk.drop(gone)
        }
        return
      }
      let free = group.rows.filter { $0.state == .free }
      for row in free.sorted(by: { desk.depth($0.id) < desk.depth($1.id) })
      where !desk.taken(row.id) {
        desk.take(row.id)
      }
    }
  }
  func tick(_ id: String, in project: String) -> Tick {
    guard let desk = desks[project] else { return .none }
    if desk.taken(id) { return .taken }
    if desk.cut.contains(id) { return .all }
    return desk.cut.contains { desk.ancestors($0).contains(id) } ? .some : .none
  }
  /// `nil`: the group has no tick, its rows are all held.
  func groupTick(_ id: String, in project: String) -> Tick? {
    guard let desk = desks[project],
      let group = desk.survey?.groups.first(where: { $0.id == id }),
      group.rows.contains(where: { $0.state != .held })
    else { return nil }
    let free = group.rows.filter { $0.state == .free }
    if !free.isEmpty, free.allSatisfy({ desk.cut.contains($0.id) || desk.taken($0.id) }) {
      return .all
    }
    return desk.cut.contains { desk.group(of: $0) == id } ? Tick.some : Tick.none
  }
}
