import Foundation

/// What `vault import --list` reads from an export file without its password. The file may
/// come from anyone, so what it says is shown as one plain line per fact and never acted on.
struct ExportManifest: Decodable {
  struct Part: Decodable {
    var id, kind, name: String?
  }
  var project, root: String?
  /// Unix time the export began.
  var takenAt: Double?
  /// The project folder first, then one per Docker volume.
  @Lenient var snapshots: [Part]
  /// Paths left out, in full.
  @Lenient var excluded: [String]
  /// What was saved, before deduplication and compression.
  var bytes: Int64?
  var volumes: [String] { snapshots.filter { $0.kind == "volume" }.compactMap(\.name) }

  /// The longest a fact of the file is shown, and how many of the paths it left out.
  static let longest = 200
  static let listed = 20
  /// The project's name as the file states it.
  var name: String { (project ?? "—").plain(Self.longest) }
  /// The folder the file states it was taken of, from home.
  var place: String { ((root ?? "—") as NSString).abbreviatingWithTildeInPath.plain(Self.longest) }
  /// What it states it left out, from the project's folder: one line each, at most twenty.
  var paths: [String] {
    excluded.prefix(Self.listed).map { BoardText.place($0, root: root ?? "").plain(Self.longest) }
  }
  /// How many more it states beyond those, said in words.
  var more: String? {
    let more = excluded.count - paths.count
    return more > 0 ? "и ещё \(more)" : nil
  }
  /// Every line of what it left out, as the sheet shows them.
  var left: [String] { paths + (more.map { [$0] } ?? []) }
}

/// What `vault import` printed once the project was back.
struct Unpacked: Decodable {
  let restored: String
  var files, bytes: Int64?
  @Lenient var volumes: [String]
  /// A work folder of a killed run that was removed, and the like.
  @Lenient var warnings: [String]
}

extension Unpack {
  /// The place an export file names, when it may be offered back with one press. It is judged
  /// as the disk resolves it, not as the file spells it: strictly inside one of the folders the
  /// inventory scanned, never the home folder nor one above it, never directly in the home,
  /// never under `~/Library` in any case of its letters, under no folder whose name begins with
  /// a dot, inside no application, and through no link that leads elsewhere. The answer is the
  /// place as the disk spells it. Anything else is only shown: the file is no authority on
  /// where to write.
  nonisolated static func returnable(
    _ root: String?, roots: [String], home: String = NSHomeDirectory()
  ) -> String? {
    guard let root, root.hasPrefix("/"), root.plain(.max) == root,
      URL(fileURLWithPath: root).standardizedFileURL.path == root,
      let place = onDisk(root), let home = onDisk(home)
    else { return nil }
    let caseless = ignoresCase(place)
    func key(_ path: String) -> String {
      let plain = path.precomposedStringWithCanonicalMapping
      return caseless ? plain.lowercased() : plain
    }
    func within(_ path: String, _ folder: String) -> Bool {
      key(path).hasPrefix(key(folder) == "/" ? "/" : key(folder) + "/")
    }
    let parts = place.split(separator: "/")
    let library = home + "/Library"
    guard !parts.contains(where: { $0.hasPrefix(".") || $0.lowercased().hasSuffix(".app") }),
      key(place) != key(library), !within(place, library),
      key((place as NSString).deletingLastPathComponent) != key(home)
    else { return nil }
    // The home folder, and any folder above it, would let the whole home through.
    let scanned = roots.compactMap(onDisk).filter { key($0) != key(home) && !within(home, $0) }
    return scanned.contains { within(place, $0) } ? place : nil
  }
  /// A path as the disk spells it: its nearest part that is there, link or not, resolved by
  /// the file system with its own spelling and links followed, and the rest as written. `nil`
  /// when that part cannot be resolved, as for a link that leads nowhere.
  nonisolated static func onDisk(_ path: String) -> String? {
    var (head, rest) = (path, [String]())
    while (try? FileManager.default.attributesOfItem(atPath: head)) == nil {
      guard head != "/" else { return nil }
      rest.insert((head as NSString).lastPathComponent, at: 0)
      head = (head as NSString).deletingLastPathComponent
    }
    guard let resolved = realpath(head, nil) else { return nil }
    defer { free(resolved) }
    let real = String(cString: resolved)
    return rest.isEmpty ? real : (real == "/" ? "" : real) + "/" + rest.joined(separator: "/")
  }
  /// Whether the volume that holds a path ignores the case of letters, as a Mac's usually does.
  /// Unknown counts as ignoring it: the stricter for what must stay out.
  nonisolated static func ignoresCase(_ path: String) -> Bool {
    var url = URL(fileURLWithPath: path)
    while (try? FileManager.default.attributesOfItem(atPath: url.path)) == nil, url.path != "/" {
      url.deleteLastPathComponent()
    }
    let values = try? url.resourceValues(forKeys: [.volumeSupportsCaseSensitiveNamesKey])
    return values?.volumeSupportsCaseSensitiveNames != true
  }
}
