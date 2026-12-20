import Combine
import Foundation

struct BackupInventory: Decodable {
  struct File: Decodable, Identifiable {
    struct Duplicate: Decodable {
      let retained: String
      let token: String?
    }
    let relative, role, fingerprint: String
    let bytes: Int64
    let modified: Double
    let duplicate: Duplicate?
    var assessment: Assessment? = nil
    var id: String { relative }
  }
  let files: [File]
  let references: [String]
  let partial, hashesLimited: Bool
}
extension Finding {
  var hasBackupInventory: Bool {
    path != nil && group == .workspace && ["backups", "runtime-backups"].contains(rule)
  }
}
enum OwnerMark: String, CaseIterable, Codable, Identifiable {
  case keep, verify, later, discard
  var id: Self { self }
  var label: String {
    switch self {
    case .keep: "Оставить"
    case .verify: "Проверить копию"
    case .later: "Отложить"
    case .discard: "К удалению"
    }
  }
  var icon: String {
    switch self {
    case .keep: "shield.lefthalf.filled"
    case .verify: "doc.on.doc"
    case .later: "clock"
    case .discard: "trash"
    }
  }
  var holds: Bool { self != .discard }
}
struct ReviewTarget: Codable, Equatable {
  let finding: String
  let relative, fingerprint: String?
  init(_ item: Finding, _ file: BackupInventory.File? = nil) {
    finding = item.id
    relative = file?.relative
    fingerprint = file?.fingerprint
  }
  var key: String {
    guard let relative, let fingerprint else { return finding }
    return finding + "/" + fingerprint + "/" + relative
  }
}
struct FindingAdvice: Codable {
  let assessment, nextStep: String
  let reasons: [String]
}
struct ReviewTurn: Codable {
  let question, model, scan: String
  let date: Date
  let answer: FindingAdvice
}
struct ReviewEntry: Codable, Identifiable {
  let target: ReviewTarget
  var mark: OwnerMark?
  var turns: [ReviewTurn] = []
  var changedAt: Date? = nil
  var id: String { target.key }
}
/// Human decisions and agent replies share a subject. Only a human action writes a mark.
@MainActor
final class ReviewNotebook: ObservableObject {
  typealias Reply = (String) async throws -> FindingAdvice
  @Published private(set) var entries: [String: ReviewEntry] = [:]
  @Published private(set) var pending: Set<String> = []
  @Published private(set) var errors: [String: String] = [:]
  private var tasks: [String: Task<Void, Never>] = [:]
  private let url: URL
  private let reply: Reply
  private var readError: String?
  init(folder: URL, load: Bool, reply: @escaping Reply) {
    url = folder.appendingPathComponent("finding-reviews.json")
    self.reply = reply
    guard load, FileManager.default.fileExists(atPath: url.path) else { return }
    do {
      entries = try JSONDecoder().decode([String: ReviewEntry].self, from: Data(contentsOf: url))
    } catch { readError = "Не удалось прочитать сохранённый разбор. \(error.localizedDescription)" }
  }
  func mark(_ value: OwnerMark?, for target: ReviewTarget) throws {
    var entry = entries[target.key] ?? ReviewEntry(target: target)
    entry.mark = value
    entry.changedAt = Date()
    try save(entry)
  }
  func ask(
    _ question: String, target: ReviewTarget, scan: String, context: ReviewContext,
    directory: String? = nil
  ) {
    let key = target.key
    let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !pending.contains(key), !q.isEmpty else { return }
    if let readError {
      errors[key] = readError
      return
    }
    errors[key] = nil
    pending.insert(key)
    let prior = entries[key]?.turns.suffix(3) ?? []
    tasks[key] = Task {
      defer {
        pending.remove(key)
        tasks.removeValue(forKey: key)
      }
      do {
        var evidence = context
        if let directory {
          evidence.directory = await Task.detached(priority: .utility) {
            DirectorySample.inspect(directory)
          }.value
        }
        try Task.checkCancellation()
        let packet = try FindingAdvisor.prompt(question: q, context: evidence, previous: Array(prior))
        let answer = try await reply(packet)
        try Task.checkCancellation()
        var entry = entries[key] ?? ReviewEntry(target: target)
        entry.turns.append(
          .init(
            question: String(q.prefix(2000)), model: FindingAdvisor.model, scan: scan, date: Date(),
            answer: answer))
        entry.turns = Array(entry.turns.suffix(12))
        entry.changedAt = Date()
        try save(entry)
      } catch { if !Task.isCancelled { errors[key] = error.localizedDescription } }
    }
  }
  func cancel(_ target: ReviewTarget) { tasks[target.key]?.cancel() }
  private func save(_ entry: ReviewEntry) throws {
    if let readError { throw AppError(readError) }
    var updated = entries
    updated[entry.id] = entry.mark == nil && entry.turns.isEmpty ? nil : entry
    let folder = url.deletingLastPathComponent()
    try FileManager.default.createDirectory(
      at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    let data = try JSONEncoder().encode(updated)
    try data.write(to: url, options: [.atomic])
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    entries = updated
  }
}
/// A bounded report of local evidence. No paths above the project, transcripts or file bodies.
struct ReviewContext: Encodable {
  var directory: DirectorySample?
  var scannedAt: Double?
  struct File: Encodable {
    let name, role: String
    let bytes: Int64
    let modified: Double
    let retainedIdenticalFile: String?
    let canSelectCopy: Bool
    init(_ file: BackupInventory.File) {
      name = file.relative
      role = file.role
      bytes = file.bytes
      modified = file.modified
      retainedIdenticalFile = file.duplicate?.retained
      canSelectCopy = file.duplicate?.token != nil
    }
  }
  struct Owner: Encodable {
    let project: String
    let relationships: [String]
    let associatedSessions: Int
  }
  struct Resource: Encodable {
    let title, rule: String
    let bytes: Int64?
    let owners: [String]
    let relatedCount: Int
  }
  let title, rule, classification: String
  let location: String?
  let allocatedBytes: Int64?
  let sizePartial: Bool
  let owners: [Owner]
  let linkedResources: [Resource]
  let linkedCount: Int
  let facts: [String]
  let confirmedAction: String?
  let selectedFile: File?
  let fileCount: Int?
  let types: [String: Int]?
  let largestOrDuplicateFiles: [File]?
  let nearbyFilesReferencingBackupDirectory: [String]?
  let limitedInventory, limitedHashes: Bool?
  let inspectionError: String?
  let ownerMark: String?
  init(
    item: Finding, file: BackupInventory.File?, inventory: BackupInventory?, error: String?,
    index: InventoryIndex, mark: OwnerMark?
  ) {
    func bounded(_ s: String) -> String {
      String(s.replacingOccurrences(of: NSHomeDirectory() + "/", with: "~/").prefix(480))
    }
    title = bounded(item.title)
    rule = item.rule
    classification = item.verdict.label
    let projects = index.owners[item.id] ?? []
    if let path = item.path, let p = projects.first(where: { path.hasPrefix($0.path + "/") }) {
      location = String(path.dropFirst(p.path.count + 1))
    } else {
      location = item.path.map { ($0 as NSString).lastPathComponent }
    }
    allocatedBytes = item.bytes
    sizePartial = item.partial
    owners = projects.prefix(8).map { p in
      Owner(
        project: p.name,
        relationships: Array(Set(p.links.filter { $0.findingId == item.id }.map(\.relation)))
          .sorted(),
        associatedSessions: p.sessions.filter { $0.related.contains(item.id) }.count)
    }
    let resources = index.related(to: item)
    linkedCount = resources.count
    linkedResources = resources.prefix(20).map { resource in
      Resource(
        title: bounded(resource.title), rule: resource.rule, bytes: resource.bytes,
        owners: (index.owners[resource.id] ?? []).prefix(8).map(\.name),
        relatedCount: resource.related?.count ?? 0)
    }
    facts = item.evidence.prefix(12).map(bounded)
    confirmedAction =
      file != nil
      ? (file?.duplicate?.token == nil ? nil : "Перемещение выбранной копии в Корзину")
      : Pick(item)?.effect ?? item.cleanup.map { "Поштучный просмотр кэша " + $0 }
    selectedFile = file.map(File.init)
    fileCount = inventory?.files.count
    types = inventory.map { Dictionary(grouping: $0.files, by: \.role).mapValues(\.count) }
    largestOrDuplicateFiles = inventory.map { $0.files.prefix(48).map(File.init) }
    nearbyFilesReferencingBackupDirectory = inventory?.references
    limitedInventory = inventory?.partial
    limitedHashes = inventory?.hashesLimited
    inspectionError = error.map(bounded)
    ownerMark = mark?.label
  }
}

struct DirectorySample: Encodable {
  let inspected: Int
  let limited: Bool
  let kinds: [String: Int]
  let markers: [String]
  let mostRecentChange: Date?

  static func inspect(_ path: String) -> Self? {
    let root = URL(fileURLWithPath: path).standardizedFileURL
    let keys: Set<URLResourceKey> = [
      .isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey, .contentModificationDateKey,
    ]
    guard root.resolvingSymlinksInPath() == root,
      (try? root.resourceValues(forKeys: keys).isDirectory) == true
    else { return nil }
    var partial = false
    guard
      let entries = FileManager.default.enumerator(
        at: root, includingPropertiesForKeys: Array(keys),
        options: [.skipsSubdirectoryDescendants, .skipsPackageDescendants],
        errorHandler: { _, _ in
          partial = true
          return true
        })
    else { return nil }
    var kinds: [String: Int] = [:]
    var markers: [String] = []
    var recent: Date?
    var inspected = 0
    let known = [
      "Cargo.toml", "Cargo.lock", "package.json", "package-lock.json", "pnpm-lock.yaml",
      "yarn.lock",
      "pyproject.toml", "Package.swift", "go.mod", "compose.yaml", "docker-compose.yml",
      "Dockerfile", "Makefile",
      ".git", "node_modules", "target", "dist", "build", "backups", "src", "README.md",
    ]
    for case let child as URL in entries {
      guard inspected < 256 else {
        partial = true
        break
      }
      inspected += 1
      guard let values = try? child.resourceValues(forKeys: keys) else {
        partial = true
        continue
      }
      guard values.isSymbolicLink != true else { continue }
      let name = child.lastPathComponent
      if known.contains(name) { markers.append(name) }
      let ext = child.pathExtension.lowercased()
      let kind: String
      if values.isDirectory == true {
        kind = "Папка"
      } else if ["zip", "tgz", "gz", "zst", "tar", "bak"].contains(ext) {
        kind = "Архив"
      } else if ["sql", "db", "dump", "sqlite", "sqlite3"].contains(ext) {
        kind = "База или дамп"
      } else if ["png", "jpeg", "jpg", "mp4", "mov", "webp", "heic"].contains(ext) {
        kind = "Медиа"
      } else if ["log", "trace"].contains(ext) {
        kind = "Журнал"
      } else {
        kind = "Другой файл"
      }
      kinds[kind, default: 0] += 1
      if let date = values.contentModificationDate, recent == nil || date > recent! {
        recent = date
      }
    }
    return Self(
      inspected: inspected, limited: partial, kinds: kinds, markers: markers.sorted(),
      mostRecentChange: recent)
  }
}
