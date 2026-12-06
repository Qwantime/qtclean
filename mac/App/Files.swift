import Foundation

/// The owner's own large files and exact copies. They are not leftovers of a project and
/// nothing proves them unneeded: the engine finds and measures them, and moves one to the
/// Trash only as the file the owner confirmed. The results are not part of the inventory and
/// a refresh leaves them alone.
@MainActor
final class FileHunt: ObservableObject {
  enum Kind: Hashable { case large, copies }
  /// Where to look: the folders the inventory covers, or the whole home folder.
  enum Scope: Hashable { case projects, home }

  struct Big: Decodable, Identifiable, Equatable {
    let path: String
    let bytes: Int64
    var modified: Double? = nil
    let kind: String
    var id: String { path }
  }
  struct Large: Decodable, Equatable {
    let files: [Big]
    let total: Int64
    let count: Int
    let limited: Bool
  }
  struct Copy: Decodable, Identifiable, Equatable {
    let path: String
    var modified: Double? = nil
    /// Shares its blocks with another file of the group: removing it frees nothing.
    let shared: Bool
    var id: String { path }
  }
  struct Group: Decodable, Identifiable, Equatable {
    let bytes, wasted: Int64
    let files: [Copy]
    var id: String { files.first?.path ?? "" }
  }
  struct Copies: Decodable, Equatable {
    let groups: [Group]
    let wasted: Int64
    let limited: Bool
  }
  /// One file the owner confirmed, as the engine will be asked to move it.
  struct Move: Equatable {
    let path, token: String
    let bytes: Int64
    /// For a duplicate: the copy that stays and is compared again before the move.
    let keeps: String?
  }

  @Published var scope: Scope = .projects
  @Published var least: [Kind: Int] = [.large: 50, .copies: 1]
  @Published private(set) var large: Large?
  @Published private(set) var copies: Copies?
  @Published private(set) var searching: Kind?
  @Published private(set) var failure: [Kind: String] = [:]
  /// The engine's token for every chosen file, and its reason for every refused one.
  @Published private(set) var chosen: [String: String] = [:]
  @Published private(set) var refused: [String: String] = [:]
  @Published private(set) var checking: Set<String> = []
  /// The copy that stays in each group of duplicates, by group.
  @Published private(set) var kept: [String: String] = [:]
  private let run: ([String]) async throws -> Data

  init(run: @escaping ([String]) async throws -> Data) { self.run = run }

  /// Searches anew. What was chosen on that page is forgotten with the old answer.
  func search(_ kind: Kind, roots: [String]) async {
    guard searching == nil, !roots.isEmpty else { return }
    searching = kind
    failure[kind] = nil
    defer { searching = nil }
    let mb = String(least[kind] ?? 1)
    let command = kind == .large ? ["large", "--limit", "500"] : ["duplicates", "--limit", "300"]
    let args = command + ["--min-mb", mb] + roots.flatMap { ["--root", $0] }
    do {
      let data = try await run(args)
      forget(kind)
      if kind == .large {
        large = try JSONDecoder.wire.decode(Large.self, from: data)
      } else {
        let found = try JSONDecoder.wire.decode(Copies.self, from: data)
        copies = found
        for group in found.groups { kept[group.id] = Self.oldest(group) }
      }
    } catch {
      if !Task.isCancelled { failure[kind] = error.localizedDescription }
    }
  }
  /// The copy that stays unless the owner says otherwise: the oldest, the first by path when
  /// the dates are equal or unknown.
  nonisolated static func oldest(_ group: Group) -> String? {
    group.files.min { ($0.modified ?? .infinity, $0.path) < ($1.modified ?? .infinity, $1.path) }?
      .path
  }
  private func forget(_ kind: Kind) {
    for path in paths(kind) {
      chosen[path] = nil
      refused[path] = nil
    }
    if kind == .copies { kept = [:] }
  }
  private func paths(_ kind: Kind) -> [String] {
    kind == .large
      ? (large?.files ?? []).map(\.path) : (copies?.groups ?? []).flatMap(\.files).map(\.path)
  }
  func choices(_ kind: Kind) -> [String] { paths(kind).filter { chosen[$0] != nil } }

  /// Chooses or drops one file. A file is chosen only with the engine's token for it now.
  func toggle(_ path: String) async {
    if chosen[path] != nil {
      chosen[path] = nil
      return
    }
    guard !isKept(path) else { return }
    await ask([path])
  }
  /// Every copy beyond the one that stays, in every group. Copies that share their blocks
  /// with another free nothing and are left out.
  func chooseExtras() async {
    let extras = (copies?.groups ?? []).flatMap { group in
      group.files.filter { !$0.shared && $0.path != kept[group.id] && chosen[$0.path] == nil }
        .map(\.path)
    }
    await ask(extras)
  }
  /// The copy of a group that stays. It cannot be chosen, so a group never loses its last.
  func keep(_ path: String, in group: Group) {
    kept[group.id] = path
    chosen[path] = nil
  }
  func isKept(_ path: String) -> Bool { kept.values.contains(path) }
  private func ask(_ paths: [String]) async {
    let fresh = paths.filter { !checking.contains($0) }
    guard !fresh.isEmpty else { return }
    checking.formUnion(fresh)
    defer { checking.subtract(fresh) }
    struct Preview: Decodable {
      let path: String
      var token, reason: String?
    }
    do {
      let data = try await run(["file-preview"] + fresh.flatMap { ["--path", $0] })
      for row in try JSONDecoder.wire.decode([Preview].self, from: data) {
        chosen[row.path] = row.token
        refused[row.path] = row.token == nil ? row.reason ?? "Движок не разрешает перенос." : nil
      }
    } catch {
      for path in fresh { refused[path] = error.localizedDescription }
    }
  }

  /// What the owner confirmed on a page, in the order of the list.
  func moves(_ kind: Kind) -> [Move] {
    switch kind {
    case .large:
      return (large?.files ?? []).compactMap { file in
        chosen[file.path].map { Move(path: file.path, token: $0, bytes: file.bytes, keeps: nil) }
      }
    case .copies:
      return (copies?.groups ?? []).flatMap { group in
        group.files.compactMap { file in
          guard let token = chosen[file.path], let keeps = kept[group.id], keeps != file.path
          else { return nil }
          return Move(path: file.path, token: token, bytes: group.bytes, keeps: keeps)
        }
      }
    }
  }
  /// A file left for the Trash: it leaves the lists, and a group of one is no group.
  func left(_ path: String) {
    chosen[path] = nil
    refused[path] = nil
    if let found = large {
      let files = found.files.filter { $0.path != path }
      let gone = found.files.count - files.count
      large = Large(
        files: files, total: found.total - found.files.filter { $0.path == path }.map(\.bytes)
          .reduce(0, +), count: found.count - gone, limited: found.limited)
    }
    if let found = copies {
      let groups = found.groups.compactMap { group -> Group? in
        let files = group.files.filter { $0.path != path }
        guard files.count > 1 else { return nil }
        let stored = Int64(files.filter { !$0.shared }.count)
        return Group(bytes: group.bytes, wasted: group.bytes * max(0, stored - 1), files: files)
      }
      for gone in found.groups where !groups.contains(where: { $0.id == gone.id }) {
        kept[gone.id] = nil
      }
      for group in groups where kept[group.id] == nil { kept[group.id] = Self.oldest(group) }
      copies = Copies(groups: groups, wasted: groups.map(\.wasted).reduce(0, +), limited: found.limited)
    }
  }
  func refuse(_ path: String, _ reason: String) {
    chosen[path] = nil
    refused[path] = reason
  }
}

extension Store {
  /// The folders a file search goes through: those of the inventory, or the home folder.
  /// Without either the engine's own default stands, the projects folder.
  var fileRoots: [String] {
    let home = FileManager.default.homeDirectoryForCurrentUser.path
    if files.scope == .home { return [home] }
    let inventory = report?.roots ?? []
    return !inventory.isEmpty ? inventory : !roots.isEmpty ? roots : [home + "/Work"]
  }
  /// Moves the files the owner confirmed on a page, one by one, through the engine's checks.
  /// A file that changed or is held open stays, with the engine's reason beside it.
  func recycleFiles(_ kind: FileHunt.Kind) {
    let batch = files.moves(kind)
    guard !batch.isEmpty, busy == nil else { return }
    message = nil
    stopping = false
    operation("Очистка", mayCancel: false) {
      defer {
        self.progress = nil
        self.stopping = false
      }
      var moved = 0
      var bytes: Int64 = 0
      var kept: [String] = []
      for move in batch {
        if self.stopping { break }
        let name = (move.path as NSString).lastPathComponent
        self.progress = (moved, batch.count, name)
        var args = ["recycle-file", "--path", move.path, "--confirm", move.token]
        if let keeps = move.keeps { args += ["--copy-of", keeps] }
        do {
          let outcome = try JSONDecoder.wire.decode(Outcome.self, from: try await self.run(args))
          for transfer in outcome.moved { self.recordFileMove(transfer) }
          self.files.left(move.path)
          moved += 1
          bytes += move.bytes
        } catch {
          self.files.refuse(move.path, error.localizedDescription)
          kept.append(name)
        }
      }
      var said = "В Корзине: \(moved) " + numberWord(moved, "файл", "файла", "файлов")
      if moved > 0 { said += ", " + Wording.size(bytes) }
      said += "."
      if !kept.isEmpty { said += " Остались на месте: " + kept.joined(separator: ", ") + "." }
      self.message = said
      await self.soundings.take()
    }
  }
  /// A file the owner moved: in the journal and the last receipt, like any cleanup.
  func recordFileMove(_ move: Outcome.Transfer) {
    history.append(
      .init(
        id: move.source, name: (move.source as NSString).lastPathComponent,
        detail: (move.source as NSString).abbreviatingWithTildeInPath, effect: "В Корзину"))
    receipt = Outcome(moved: (receipt?.moved ?? []) + [move], stopped: nil)
    try? persist(try JSONEncoder.wire.encode(history), name: "last-cleanup.json")
    try? persist(try JSONEncoder.wire.encode(receipt), name: "last-move.json")
  }
}
