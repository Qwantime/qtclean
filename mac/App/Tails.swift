import Foundation

/// The engine's list of leftovers named after a project outside its folder.
struct TailReport: Decodable {
  struct Hit: Decodable {
    let path, zone, kind, matched: String
    let bytes: Int64
    let partial: Bool
    let token: String?
    let locked: Bool
    let reason: String?
    let cautions: [String]
  }
  let identifiers: [String]
  let hits: [Hit]
}

extension Store {
  /// Each hit becomes an unchecked extra that the agent has to justify before the owner sees it.
  func outsideTails(_ project: Project) async throws -> [OfferItem] {
    let data = try await run(["tails"] + scopeArgs(project))
    let report = try JSONDecoder.wire.decode(TailReport.self, from: data)
    return report.hits.compactMap { hit in
      let name = (hit.path as NSString).lastPathComponent
      let place = "~/" + hit.zone
      let finding = Finding(
        id: "tail/" + hit.path, rule: "project-tail", title: name, group: .workspace,
        verdict: .review, path: hit.path, bytes: hit.bytes, partial: hit.partial,
        evidence: ["Лежит в \(place). Имя содержит «\(hit.matched)»."] + hit.cautions,
        cleanup: nil)
      let option = OwnerOption(
        token: hit.token, locked: hit.locked, reason: hit.reason, cautions: hit.cautions)
      guard
        let pick = Pick(
          parent: finding, path: hit.path, name: name, bytes: hit.bytes, option: option)
      else { return nil }
      tailFindings[finding.id] = (finding, project)
      return OfferItem(
        pick: pick,
        reason: "Вне папки проекта, в \(place). Имя содержит «\(hit.matched)», "
          + "это название проекта из его манифестов. Принадлежность проекту не доказана.",
        suggested: false)
    }
  }
}
