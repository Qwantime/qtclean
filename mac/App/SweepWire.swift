import SwiftUI

/// Everything the engine's sweep and its run say, decoded leniently: an unknown field is
/// ignored, a missing optional one is nil, and a group, a way or a state the app does not know
/// still decodes. A row that cannot be read is left out rather than losing the whole answer.
struct SweepBoard: Decodable {
  var groups: [SweepGroup]
  private enum Keys: String, CodingKey { case groups }
  init(from decoder: Decoder) throws {
    let c = try decoder.container(keyedBy: Keys.self)
    groups = try c.lossy([SweepGroup].self, .groups)
  }
}

/// One group of the sweep: a kind of junk and what is done with it.
struct SweepGroup: Decodable, Identifiable, Equatable {
  /// What happens to a taken row: gone at once, to the Finder Trash, or the Trash emptied.
  enum Way: String { case delete, trash, empty }
  struct More: Decodable, Equatable {
    var count: Int?
    var bytes: Int64?
  }
  let id: String
  /// Nil for a way this version of the app does not know: such rows are never taken.
  var way: Way?
  var bytes: Int64?
  /// Why one of the group's places could not be read. The group may still have rows.
  var denied: String?
  /// What closed that place: `privacy`, which Full Disk Access opens, or `link`, `file`,
  /// `volume`, `other`.
  var cause: String?
  var privacy: Bool { cause == "privacy" }
  /// A group that is one object: the Trash, Docker's build cache. Its tick on the card takes it.
  var single: Bool { way == .empty || id == "docker" }
  /// The two or three words a closed group shows in place of its size.
  var closed: String? {
    guard denied != nil else { return nil }
    if id == "docker" { return "не измерен" }
    switch cause {
    case "privacy": return "нет доступа"
    case "link": return "это ссылка"
    case "file": return "на месте файл"
    case "volume": return "другой том"
    default: return "не читается"
    }
  }
  /// A quiet look did not read the group: macOS would have asked the owner first.
  var unasked: Bool
  /// The rows left out of the list, all smaller than the ones shown.
  var more: More?
  var rows: [SweepRow]

  private enum Keys: String, CodingKey { case id, way, state, bytes, denied, cause, more, rows }
  init(from decoder: Decoder) throws {
    let c = try decoder.container(keyedBy: Keys.self)
    id = try c.decode(String.self, forKey: .id)
    way = (try? c.decodeIfPresent(String.self, forKey: .way)).flatMap { Way(rawValue: $0) }
    unasked = (try? c.decodeIfPresent(String.self, forKey: .state)) == "unasked"
    bytes = try? c.decodeIfPresent(Int64.self, forKey: .bytes)
    denied = try? c.decodeIfPresent(String.self, forKey: .denied)
    cause = try? c.decodeIfPresent(String.self, forKey: .cause)
    more = try? c.decodeIfPresent(More.self, forKey: .more)
    rows = try c.lossy([SweepRow].self, .rows)
  }

  /// The groups in the engine's order, with their titles and marks.
  static let known: [(id: String, title: String, icon: String)] = [
    ("tools", "Кэши инструментов", "wrench.and.screwdriver"),
    ("apps", "Кэши приложений", "square.stack.3d.up"),
    ("browsers", "Кэши браузеров", "globe"),
    ("logs", "Журналы", "doc.text"),
    ("xcode", "Xcode", "hammer"),
    ("docker", "Кэш сборки Docker", Category.docker.icon),
    ("installers", "Установщики и образы", "shippingbox"),
    ("downloads", "Загрузки", "arrow.down.circle"),
    ("mail", "Вложения Почты", "paperclip"),
    ("screenshots", "Снимки экрана", "camera.viewfinder"),
    ("trash", "Корзина", "trash"),
  ]
  static func title(_ id: String) -> String { known.first { $0.id == id }?.title ?? id }
  var title: String { Self.title(id) }
  var icon: String { Self.known.first { $0.id == id }?.icon ?? "questionmark.folder" }
  var tint: Color {
    if id == "docker" { return Category.docker.tone }
    return switch way {
    case .delete: Theme.algae
    case .trash: Theme.slate
    case .empty: Theme.coral
    case nil: Theme.murk
    }
  }
  /// Caches and logs that may belong to an application, named by its bundle identifier.
  var ofApps: Bool { ["apps", "browsers", "logs"].contains(id) }
  /// Rows that are findings of the inventory, named only by their folder.
  var ofFindings: Bool { id == "tools" || id == "xcode" }
}

/// One object of a group.
struct SweepRow: Decodable, Identifiable, Equatable {
  let id: String
  var name: String
  /// Empty for an object without a place on disk, such as Docker's build cache.
  var path: String
  var bytes: Int64?
  var changedAt: Double?
  /// The engine takes only a free row. A held one, or one in a state this version does not
  /// know, stays.
  var free: Bool
  /// A place a quiet look did not read.
  var unasked: Bool
  var reason: String?
  /// Part of the engine's default selection.
  var smart: Bool
  /// The application the row belongs to, when the engine knows it.
  var bundle: String?

  private enum Keys: String, CodingKey {
    case id, name, path, bytes, changedAt, state, reason, smart, bundle
  }
  init(from decoder: Decoder) throws {
    let c = try decoder.container(keyedBy: Keys.self)
    id = try c.decode(String.self, forKey: .id)
    path = (try? c.decodeIfPresent(String.self, forKey: .path)) ?? ""
    name =
      (try? c.decodeIfPresent(String.self, forKey: .name)) ?? (path as NSString).lastPathComponent
    bytes = try? c.decodeIfPresent(Int64.self, forKey: .bytes)
    changedAt = try? c.decodeIfPresent(Double.self, forKey: .changedAt)
    let state = try? c.decodeIfPresent(String.self, forKey: .state)
    free = state == "free"
    unasked = state == "unasked"
    reason = try? c.decodeIfPresent(String.self, forKey: .reason)
    smart = (try? c.decodeIfPresent(Bool.self, forKey: .smart)) ?? false
    bundle = try? c.decodeIfPresent(String.self, forKey: .bundle)
  }
}

/// A group the sweep finished, written to stderr while the rest are still counted.
struct SweepTally: Decodable {
  let group: String
  var bytes: Int64?
}

/// The rows the owner took, by id, as `sweep-apply` reads them on stdin.
struct SweepTake: Encodable {
  let take: [String]
}

/// What a run did. Caches and logs went at once, the owner's files went to the Trash with
/// Finder's receipt, and what stayed is listed with the engine's reason.
struct SweepReceipt: Decodable {
  struct Deleted: Decodable {
    var id: String?
    /// Nil for an object without a place on disk.
    var path: String?
    var bytes: Int64?
  }
  struct Emptied: Decodable {
    var count: Int?
    var bytes: Int64?
  }
  struct Kept: Decodable {
    var id: String?
    /// Nil for an id the new sweep no longer has.
    var path: String?
    var reason: String
  }
  var deleted: [Deleted]
  var moved: [Outcome.Transfer]
  var emptied: Emptied?
  var kept: [Kept]
  /// What was deleted and emptied. What went to the Trash is not free yet.
  var freed: Int64?
  /// How much the free space of the volume grew over the run.
  var gained: Int64?

  private enum Keys: String, CodingKey { case deleted, moved, emptied, kept, freed, gained }
  init(from decoder: Decoder) throws {
    let c = try decoder.container(keyedBy: Keys.self)
    deleted = try c.lossy([Deleted].self, .deleted)
    moved = try c.lossy([Outcome.Transfer].self, .moved)
    emptied = try? c.decodeIfPresent(Emptied.self, forKey: .emptied)
    kept = try c.lossy([Kept].self, .kept)
    freed = try? c.decodeIfPresent(Int64.self, forKey: .freed)
    gained = try? c.decodeIfPresent(Int64.self, forKey: .gained)
  }
}

/// An element that cannot be decoded is left out of its array.
private struct Lossy<T: Decodable>: Decodable {
  let value: T?
  init(from decoder: Decoder) throws { value = try? T(from: decoder) }
}
extension KeyedDecodingContainer {
  fileprivate func lossy<T: Decodable>(_: [T].Type, _ key: Key) throws -> [T] {
    (try? decodeIfPresent([Lossy<T>].self, forKey: key))?.compactMap(\.value) ?? []
  }
}
