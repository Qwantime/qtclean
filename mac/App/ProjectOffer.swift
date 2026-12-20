import Foundation

struct RootPreview: Decodable {
  let bytes: Int64?
  let token: String?
  let reason: String
}
struct OfferItem: Identifiable {
  let pick: Pick
  let reason: String
  let suggested: Bool
  var id: String { pick.id }
}
struct ProjectOffer {
  let days: Int
  /// The inventory it was worked out for. It holds across quiet refreshes of the same shape.
  let epoch: Int
  let items: [OfferItem]
  let issues: [String]
}
struct DockerProof: Decodable { let id, fingerprint: String }
struct DockerReview: Decodable {
  struct Resource: Decodable {
    let name, kind: String
    let owners, evidence: [String]
  }
  let candidates: [DockerProof]
  let resources: [Resource]
  let warning: String?
}
struct DockerPermit: Codable {
  let model, decision, scan, project, id, fingerprint: String
  let checkedAt: Int
}

extension Store {
  func projectHasHold(_ project: Project) -> Bool {
    let ids = index.ids(in: project)
    return notebook.entries.values.contains {
      $0.mark?.holds == true && ids.contains($0.target.finding)
    }
  }
  func projectFor(_ pick: Pick) -> Project? {
    if case .project(let p, _) = pick.source { return p }
    if let extra = tailFindings[pick.parentID] { return extra.1 }
    if pick.parentID.hasPrefix("folder/"),
      let own = index.projects.first(where: { $0.folderID == pick.parentID })
    {
      return own
    }
    guard let owners = index.owners[pick.parentID], owners.count == 1 else { return nil }
    return owners[0]
  }
  func validPermit(_ pick: Pick) -> DockerPermit? {
    guard let p = projectFor(pick), let value = dockerPermits[pick.id],
      value.project == p.id, value.scan == report?.scanId, value.decision == "allow",
      (0...1800).contains(Int(Date().timeIntervalSince1970) - value.checkedAt)
    else { return nil }
    return value
  }
  func addPicks(_ items: [Pick]) {
    var result = picks
    for item in items where canSelect(item) {
      if let path = item.filePath {
        if result.values.contains(where: { current in
          guard let dir = current.filePath else { return false }
          return current.id != item.id && (path == dir || path.hasPrefix(dir + "/"))
        }) {
          continue
        }
        result = result.filter { _, old in !(old.filePath?.hasPrefix(path + "/") ?? false) }
      }
      result[item.id] = item
    }
    picks = result
  }
  func scopeArgs(_ project: Project) throws -> [String] {
    guard let scan = report?.scanId else { throw AppError("Откройте проверку проекта.") }
    return [
      "--report", folder.appendingPathComponent("last.json").path, "--scan", scan, "--project",
      project.id,
    ]
  }
  func checkRoot(_ project: Project) {
    guard report != nil else { return }
    let asked = epoch
    operation("Проверяем основную папку") {
      let result = try await self.run(["project-root"] + self.scopeArgs(project))
      guard self.epoch == asked else { return }
      let preview = try JSONDecoder.wire.decode(RootPreview.self, from: result)
      self.rootPreviews[project.id] = preview
      if let token = preview.token {
        self.addPicks([Pick(project: project, token: token, bytes: preview.bytes)])
      }
    }
  }
  func loadOffer(_ project: Project) async throws -> ProjectOffer {
    guard report != nil else { throw CancellationError() }
    let threshold = days
    if let offer = offers[project.id], offer.days == threshold && offer.epoch == epoch {
      return offer
    }
    let findings = index.ids(in: project).compactMap { index.items[$0] }
    let key = "\(epoch)/\(project.id)/\(threshold)"
    if let job = computingOffers[key] { return try await job.value }
    let job = Task { try await resolveOffer(findings, threshold: threshold) }
    computingOffers[key] = job
    defer { computingOffers[key] = nil }
    let offer = try await job.value
    offers[project.id] = offer
    return offer
  }
  func resolveOffer(_ findings: [Finding], threshold: Int) async throws -> ProjectOffer {
    let asked = epoch
    var result: [OfferItem] = []
    var errors: [String] = []
    for item in findings.sorted(by: { $0.id < $1.id })
    where (index.owners[item.id]?.count ?? 0) <= 1 {
      try Task.checkCancellation()
      if let pick = Pick(item) {
        result.append(
          .init(
            pick: pick, reason: item.evidence.last ?? item.title,
            suggested: pick.method == .git))
      } else if item.hasBackupInventory {
        await inspectBackups(item)
        if let e = backupErrors[item.id] { errors.append(item.title + " · " + e) }
        for file in backupInventories[item.id]?.files ?? [] {
          if let pick = Pick(item, copy: file), let kept = file.duplicate?.retained {
            result.append(
              .init(pick: pick, reason: "Совпадает SHA-256. Останется " + kept, suggested: true))
          }
        }
      } else if let kind = item.cleanup {
        do {
          let listing = try await choices(for: item, days: threshold, eligibleOnly: true)
          for entry in listing.entries {
            if let pick = Pick(item, entry: entry, days: threshold) {
              let reason = entry.assessment?.reason ?? item.evidence.last ?? item.title
              result.append(.init(pick: pick, reason: reason, suggested: kind != "dependency"))
            }
          }
        } catch is CancellationError { throw CancellationError() } catch {
          errors.append(
            item.title + " · " + (assessment(item)?.reason ?? error.localizedDescription))
        }
      }
    }
    try Task.checkCancellation()
    guard epoch == asked, days == threshold else { throw CancellationError() }
    return ProjectOffer(
      days: threshold, epoch: asked,
      items: result.sorted { ($0.pick.bytes ?? 0, $0.id) > ($1.pick.bytes ?? 0, $1.id) },
      issues: errors)
  }
}
