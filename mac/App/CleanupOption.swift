import SwiftUI

/// Each row owns one exact preview token. The parent folder is only provenance.
struct CleanupOption: Identifiable {
  let pick: Pick?
  let entry: CacheChoice?
  let parent: Finding
  let name: String
  let location: String
  var id: String { entry?.path ?? parent.id }
  var bytes: Int64? {
    if let entry { return entry.sizeKnown == false ? nil : entry.bytes }
    return parent.bytes
  }
  @MainActor func assessment(in store: Store) -> Assessment? {
    entry?.assessment ?? store.assessment(parent)
  }
  init?(object: Finding, project: String? = nil) {
    guard Pick(object) != nil || (object.group == .build && object.cleanup == nil) else {
      return nil
    }
    self.pick = Pick(object)
    entry = nil
    parent = object
    name = object.title
    location =
      object.shortPath
      ?? (object.rule == "docker-cache" ? "BuildKit · отдельный слой" : "Docker · образ без тега")
  }
  init(folder: Finding) {
    parent = folder
    pick = nil
    entry = nil
    name = folder.title
    location = folder.shortPath ?? folder.title
  }
  init?(entry: CacheChoice, list: CacheListing, project: String?) {
    let pick = Pick(list.item, entry: entry, days: list.days)
    guard pick != nil || (list.item.group == .build && entry.assessment != nil) else { return nil }
    self.pick = pick
    self.entry = entry
    parent = list.item
    let path = URL(fileURLWithPath: entry.path)
    switch list.item.cleanup {
    case "cargo":
      let unit = path.deletingLastPathComponent().lastPathComponent
      name =
        "Сборка " + (unit.split(separator: "-").dropLast().joined(separator: "-").nonEmpty ?? unit)
    case "webpack":
      let profile = path.deletingLastPathComponent().lastPathComponent
      let role =
        profile.hasPrefix("edge-server")
        ? "Edge-сборка" : profile.hasPrefix("server") ? "Серверная сборка" : "Клиентская сборка"
      name = role + " · " + path.lastPathComponent
    case "npm": name = "Объект npm · " + String(path.lastPathComponent.prefix(12))
    default: name = entry.title ?? path.lastPathComponent
    }
    if let project, entry.path.hasPrefix(project + "/") {
      location = String(entry.path.dropFirst(project.count + 1))
    } else {
      location = (entry.path as NSString).abbreviatingWithTildeInPath
    }
  }
  func matches(_ query: String) -> Bool {
    query.isEmpty || name.localizedCaseInsensitiveContains(query)
      || location.localizedCaseInsensitiveContains(query)
      || parent.title.localizedCaseInsensitiveContains(query)
  }
}
