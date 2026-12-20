import Foundation

enum Category: String, CaseIterable, Codable, Identifiable {
  case build, packages, docker, worktrees, workspace, agents
  var id: Self { self }
  var label: String {
    switch self {
    case .build: "Сборки"
    case .packages: "Пакеты"
    case .docker: "Docker"
    case .worktrees: "Worktree"
    case .workspace: "Проекты"
    case .agents: "Агенты"
    }
  }
  var icon: String {
    switch self {
    case .build: "hammer"
    case .packages: "shippingbox"
    case .docker: "square.3.layers.3d"
    case .worktrees: "arrow.triangle.branch"
    case .workspace: "folder"
    case .agents: "terminal"
    }
  }
}
enum Verdict: String, Codable {
  case rebuildable, review, protected
  var label: String {
    switch self {
    case .rebuildable: "Восстанавливаемый кэш"
    case .review: "Требует разбора"
    case .protected: "Сохранять"
    }
  }
  var icon: String {
    switch self {
    case .rebuildable: "arrow.clockwise.circle"
    case .review: "magnifyingglass.circle"
    case .protected: "lock.shield"
    }
  }
}
struct Finding: Codable, Identifiable {
  let id, rule, title: String
  let group: Category
  let verdict: Verdict
  let path: String?
  let bytes: Int64?
  let partial: Bool
  let evidence: [String]
  let cleanup: String?
  var action: ObjectTicket? = nil
  var related: [String]? = nil
  var assessment: Assessment? = nil
  var canChoose: Bool { cleanup != nil || action != nil }
  var isDockerSummary: Bool {
    ["docker-volumes", "docker-images", "docker-containers", "docker-build"].contains(rule)
  }
  /// A folder without a narrower engine rule: the owner decides about it and its parts.
  var ownerDecides: Bool {
    path != nil && action == nil && group != .docker && group != .worktrees
  }
  var isCandidate: Bool {
    canChoose || (verdict != .protected && group != .workspace && !isDockerSummary)
  }
  var size: String {
    guard let bytes else { return "—" }
    return (partial ? "≥ " : "") + Self.format(bytes)
  }
  static func format(_ bytes: Int64) -> String { Wording.size(bytes) }
  var shortPath: String? { path.map { ($0 as NSString).abbreviatingWithTildeInPath } }
}
struct Report: Codable {
  let schema: Int
  let revision, scanId: String
  var quick: Bool? = nil
  var roots: [String]? = nil
  let scannedAt: Double
  let findings: [Finding]
  let warnings: [String]
  var projects: [Project]? = nil
  /// A digest of what belongs to what: roots, projects, links and each finding's place and
  /// verdict, without sizes or times. Reports saved by older versions lack it.
  var shape: String? = nil
  /// The volume of the home folder as the engine saw it.
  var volume: DiskSpace? = nil
  var date: Date { Date(timeIntervalSince1970: scannedAt) }
  var summary: ScanSummary {
    .init(
      scannedAt: date, findings: findings.count,
      worktrees: quick == true ? nil : findings.filter { $0.group == .worktrees }.count)
  }
  static func parse(_ data: Data) throws -> Self {
    let report = try JSONDecoder.wire.decode(Self.self, from: data)
    guard report.schema == 1, Set(report.findings.map(\.id)).count == report.findings.count else {
      throw AppError("Неподдерживаемая версия или повтор записей в отчёте.")
    }
    return report
  }
}
struct Project: Codable, Identifiable {
  struct Link: Codable { let findingId, relation: String }
  struct Session: Codable, Identifiable {
    let id, cwd: String
    var agent: String? = nil
    let updatedAt: Double
    let archived: Bool
    let related: [String]
    var date: Date { Date(timeIntervalSince1970: updatedAt) }
    /// Reports saved before sessions named their agent came from the Codex index.
    var label: String { (agent == "claude" ? "Claude Code · " : "Codex · ") + id.prefix(8) }
  }
  let id, path: String
  let links: [Link]
  let sessions: [Session]
  var name: String { (path as NSString).lastPathComponent }
  var shortPath: String { (path as NSString).abbreviatingWithTildeInPath }
  /// The project's own folder as a row of its page, so a project with nothing to clean still
  /// shows what it holds. The row is no finding of the report: its id names the project.
  var folderID: String { "folder/" + id }
  func folder(_ listing: FolderListing?, without gone: Set<String> = []) -> Finding {
    let entries = listing?.entries.filter { !gone.contains($0.path) }
    return Finding(
      id: folderID, rule: "project-folder", title: "Папка проекта", group: .workspace,
      verdict: .protected, path: path, bytes: entries.map { $0.map(\.bytes).reduce(0, +) },
      partial: listing.map { $0.limited || $0.entries.contains(where: \.partial) } ?? false,
      evidence: ["Всё, что лежит в папке проекта сейчас."], cleanup: nil)
  }
}
struct ObjectTicket: Codable {
  struct Object: Codable {
    let kind: String
    var main, path, daemon, id: String?
  }
  let object: Object
  let token: String
}
struct CacheChoice: Codable, Identifiable {
  var title, reason: String?
  let path: String
  let bytes: Int64
  let token: String
  var assessment: Assessment? = nil
  var sizeKnown: Bool? = nil
  var id: String { path }
}
struct CacheListing: Identifiable {
  let item: Finding
  let days: Int
  let entries: [CacheChoice]
  var id: String { item.id }
}
struct Pick: Identifiable {
  enum Source {
    case project(Project, token: String)
    case object(ObjectTicket)
    case duplicate(root: String, relative: String, token: String)
    case file(kind: String, root: String, days: Int, choice: CacheChoice)
    case path(String, token: String, unlock: Bool)
  }
  let id, parentID, name, detail: String
  let bytes: Int64?
  let source: Source
  enum Method: String { case trash, docker, git }
  var method: Method {
    switch source {
    case .duplicate, .file, .project, .path: .trash
    case .object(let t): t.object.kind == "worktree" ? .git : .docker
    }
  }
  var effect: String {
    switch method {
    case .trash: "В Корзину"
    case .git: "Удалить копию Git · ветка сохранится"
    case .docker: "Удалить из Docker"
    }
  }
  init(project: Project, token: String, bytes: Int64? = nil) {
    id = "project/" + project.id
    parentID = project.id
    name = project.name + " целиком"
    detail = project.path
    self.bytes = bytes
    source = .project(project, token: token)
  }
  var token: String {
    switch source {
    case .project(_, let token), .duplicate(_, _, let token), .path(_, let token, _): token
    case .object(let ticket): ticket.token
    case .file(_, _, _, let choice): choice.token
    }
  }
  var filePath: String? {
    switch source {
    case .project(let p, _): p.path
    case .path(let path, _, _): path
    case .duplicate(let root, let relative, _): (root as NSString).appendingPathComponent(relative)
    case .file(_, _, _, let choice): choice.path
    case .object(let ticket): ticket.object.path
    }
  }
  /// The owner's own decision about a folder or file from the inventory.
  init?(parent: Finding, path: String, name: String, bytes: Int64?, option: OwnerOption) {
    guard let token = option.token else { return nil }
    id = path
    parentID = parent.id
    self.name = name
    detail = (path as NSString).abbreviatingWithTildeInPath
    self.bytes = bytes
    source = .path(path, token: token, unlock: option.locked)
  }
  init?(_ f: Finding) {
    guard let ticket = f.action else { return nil }
    id = f.id
    parentID = f.id
    name = f.title
    detail = f.shortPath ?? ticket.object.id ?? f.title
    bytes = f.bytes
    source = .object(ticket)
  }
  init?(_ f: Finding, entry: CacheChoice, days: Int) {
    guard entry.reason == nil, !entry.token.isEmpty, let root = f.path, let kind = f.cleanup else {
      return nil
    }
    id = entry.path
    parentID = f.id
    name = entry.title ?? (entry.path as NSString).lastPathComponent
    detail = (entry.path as NSString).abbreviatingWithTildeInPath
    bytes = entry.bytes
    source = .file(kind: kind, root: root, days: days, choice: entry)
  }
  init?(_ f: Finding, copy: BackupInventory.File) {
    guard f.hasBackupInventory, let root = f.path, let token = copy.duplicate?.token else {
      return nil
    }
    parentID = f.id
    id = ReviewTarget(f, copy).key
    name = (copy.relative as NSString).lastPathComponent
    let path = URL(fileURLWithPath: root).appendingPathComponent(copy.relative)
    detail = (path.path as NSString).abbreviatingWithTildeInPath
    bytes = copy.bytes
    source = .duplicate(root: root, relative: copy.relative, token: token)
  }
}
struct InventoryIndex {
  private(set) var items: [String: Finding] = [:]
  private(set) var owners: [String: [Project]] = [:]
  /// The finding at each path, for a choice made by path inside a listed folder.
  private(set) var located: [String: String] = [:]
  private var memberships: [String: Set<String>] = [:]
  private(set) var projects: [Project] = []
  /// Measured leftovers linked to each project. A folder inside another linked folder counts once.
  private(set) var weights: [String: Int64] = [:]
  /// Everything measured on this disk, counted once. Docker objects live inside the disk image
  /// of its virtual machine, which is one file among the findings.
  private(set) var found: Int64 = 0
  init(_ report: Report?) {
    guard let report else { return }
    items = Dictionary(uniqueKeysWithValues: report.findings.map { ($0.id, $0) })
    located = Dictionary(
      report.findings.compactMap { f in f.path.map { ($0, f.id) } },
      uniquingKeysWith: { first, _ in first })
    found = weight(Set(report.findings.filter { $0.path != nil || $0.group != .docker }.map(\.id)))
    let unsorted = report.projects ?? []
    for project in unsorted {
      let ids = Set(project.links.map(\.findingId))
      memberships[project.id] = ids
      for id in ids { owners[id, default: []].append(project) }
      weights[project.id] = weight(ids)
    }
    projects = unsorted.sorted {
      let a = weights[$0.id, default: 0]
      let b = weights[$1.id, default: 0]
      return a == b ? $0.path.localizedStandardCompare($1.path) == .orderedAscending : a > b
    }
  }
  func ids(in project: Project) -> Set<String> { memberships[project.id] ?? [] }
  func weight(_ ids: Set<String>) -> Int64 {
    let rows = ids.compactMap { items[$0] }
    let folders = rows.compactMap { $0.path.map { $0 + "/" } }
    return rows.reduce(0) { sum, row in
      let nested = row.path.map { path in folders.contains { path.hasPrefix($0) } }
      return nested == true ? sum : sum + (row.bytes ?? 0)
    }
  }
  func related(to item: Finding) -> [Finding] {
    let children =
      item.rule == "docker-vm"
      ? items.values.filter(\.isDockerSummary)
      : (item.related ?? []).compactMap { items[$0] }
    return children.sorted {
      if $0.bytes != $1.bytes { return ($0.bytes ?? -1) > ($1.bytes ?? -1) }
      return $0.id < $1.id
    }
  }
}
/// The engine's answer about moving one object to the Trash on the owner's decision.
struct OwnerOption: Decodable {
  let token: String?
  let locked: Bool
  let reason: String?
  let cautions: [String]
}
struct FolderListing: Decodable {
  struct Entry: Decodable, Identifiable {
    let name, path, kind: String
    let bytes: Int64
    let partial: Bool
    let modified: Double?
    let token: String?
    let locked: Bool
    let reason: String?
    let cautions: [String]
    var id: String { path }
    var option: OwnerOption {
      .init(token: token, locked: locked, reason: reason, cautions: cautions)
    }
    var size: String { (partial ? "≥ " : "") + Finding.format(bytes) }
  }
  let entries: [Entry]
  let limited: Bool
}
struct CleanupRecord: Codable {
  let id, name, detail, effect: String
  var executor: String? = nil
}
struct Outcome: Codable {
  struct Transfer: Codable {
    let source: String
    let trash: String?
  }
  let moved: [Transfer]
  let stopped: String?
}
struct AppError: LocalizedError {
  let errorDescription: String?
  init(_ message: String) { errorDescription = message }
}
extension JSONDecoder {
  static var wire: JSONDecoder {
    let d = JSONDecoder()
    d.keyDecodingStrategy = .convertFromSnakeCase
    return d
  }
}
extension JSONEncoder {
  static var wire: JSONEncoder {
    let e = JSONEncoder()
    e.keyEncodingStrategy = .convertToSnakeCase
    e.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
    return e
  }
}
