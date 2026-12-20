import AppKit
import SwiftUI

@MainActor
func testFindingReview(at output: URL) async throws {
  let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: temp) }
  let root = "/fixture/Studio/migration/backups"
  let item = Finding(
    id: "backup-case", rule: "backups", title: "Резервные копии", group: .workspace,
    verdict: .protected, path: root, bytes: 3_000_000, partial: false,
    evidence: ["Архивы проекта."], cleanup: nil)
  let project = Project(
    id: "studio", path: "/fixture/Studio",
    links: [.init(findingId: item.id, relation: "directory")], sessions: [])
  let report = Report(
    schema: 1, revision: "fixture", scanId: "trial", scannedAt: 1_800_000_000,
    findings: [item], warnings: [], projects: [project])
  let manifest = Data(
    #"""
    {"files":[{"relative":"site-copy.tgz","role":"Архив","bytes":1000000,"modified":1700000000,"fingerprint":"two","duplicate":{"retained":"site.tgz","token":"private-preview-token"}},{"relative":"site.tgz","role":"Архив","bytes":1000000,"modified":1700000000,"fingerprint":"one","duplicate":null},{"relative":"database.sql","role":"Дамп базы","bytes":1000000,"modified":1700000000,"fingerprint":"three","duplicate":null}],"references":["backup.sh"],"partial":false,"hashes_limited":false}
    """#.utf8)
  var requests: [String] = []
  var transfers: [String] = []
  let store = Store(
    load: false, storage: temp,
    reviewer: { prompt in
      requests.append(prompt)
      precondition(
        prompt.contains("site-copy.tgz") && prompt.contains("site.tgz") && prompt.contains("Studio")
      )
      precondition(!prompt.contains("private-preview-token") && !prompt.contains("/fixture"))
      return .init(
        assessment: "Здесь сохранены архив сайта и отдельный дамп базы.",
        nextStep: "Оставьте site.tgz и дамп. Второй экземпляр можно выбрать отдельно.",
        reasons: ["Два архива сайта совпадают по SHA‑256.", "Копия базы в этой папке одна."])
    },
    runner: { args in
      switch args.first {
      case "inspect-backups": return manifest
      case "recycle-copy":
        precondition(
          Array(args.prefix(7)) == [
            "recycle-copy", "--path", root, "--item", "site-copy.tgz", "--confirm",
            "private-preview-token",
          ])
        transfers.append("site-copy.tgz")
        return try JSONEncoder.wire.encode(
          Outcome(moved: [.init(source: root + "/site-copy.tgz", trash: nil)], stopped: nil))
      case "scan": return try JSONEncoder.wire.encode(report)
      default: throw AppError("Unexpected fixture request")
      }
    })
  store.report = report
  let window = NSWindow(
    contentRect: NSRect(x: -20000, y: -20000, width: 1260, height: 740),
    styleMask: [.borderless], backing: .buffered, defer: false)
  let host = NSHostingView(
    rootView: Inventory(store: store, destination: .project(project.id), finding: item.id))
  window.contentView = host
  window.isReleasedWhenClosed = false
  window.orderBack(nil)
  defer { window.orderOut(nil) }
  for _ in 0..<150 {
    if store.backupInventories[item.id] != nil
      && NativeContracts.button("ask-agent", in: host)?.isEnabled == true
    {
      break
    }
    try await Task.sleep(for: .milliseconds(15))
  }
  guard let ask = NativeContracts.button("ask-agent", in: host), ask.isEnabled,
    let list = store.backupInventories[item.id], let copy = list.files.first,
    let pick = Pick(item, copy: copy)
  else {
    let control = NativeContracts.button("ask-agent", in: host)
    throw AppError(
      "Missing review control. Window \(host.bounds), ask \(String(describing: control?.isEnabled)), files \(store.backupInventories[item.id]?.files.count ?? -1), error \(store.backupErrors[item.id] ?? "none")."
    )
  }
  let target = ReviewTarget(item, copy)
  let parent = ReviewTarget(item)
  ask.performClick(nil)
  for _ in 0..<100 {
    if store.notebook.entries[parent.key]?.turns.count == 1 { break }
    try await Task.sleep(for: .milliseconds(12))
  }
  precondition(
    requests.count == 1 && store.notebook.entries[parent.key]?.mark == nil && transfers.isEmpty
      && store.picks.isEmpty)
  let context = ReviewContext(
    item: item, file: nil, inventory: list, error: nil, index: store.index, mark: nil)
  store.notebook.ask(
    "Какой архив останется?", target: parent, scan: report.scanId, context: context)
  while store.notebook.pending.contains(parent.key) { try await Task.sleep(for: .milliseconds(5)) }
  precondition(
    requests.count == 2 && requests[1].contains("Второй экземпляр")
      && store.notebook.entries[parent.key]?.turns.count == 2)
  store.toggle(pick)
  store.setMark(.keep, target: parent)
  store.toggleAll([pick])
  precondition(store.picks.isEmpty && !store.canSelect(pick))
  store.setMark(nil, target: parent)
  for mark in [OwnerMark.keep, .verify, .later] {
    store.setMark(mark, target: target)
    store.toggle(pick)
    store.toggleAll([pick])
    store.confirmSelection()
    precondition(store.picks.isEmpty && transfers.isEmpty)
  }
  store.setMark(.discard, target: target)
  let restored = ReviewNotebook(
    folder: temp, load: true, reply: { _ in throw AppError("Unexpected call") })
  precondition(
    restored.entries[target.key]?.mark == .discard && restored.entries[parent.key]?.turns.count == 2
  )
  var calls = 0
  let isolated = ReviewNotebook(folder: temp.appendingPathComponent("retry"), load: false) { _ in
    calls += 1
    if calls == 1 { throw AppError("Офлайн") }
    if calls == 2 { try await Task.sleep(for: .seconds(10)) }
    return FindingAdvice(assessment: "Один файл", nextStep: "Сверить копию", reasons: [])
  }
  isolated.ask("Один файл?", target: target, scan: report.scanId, context: context)
  while isolated.pending.contains(target.key) { try await Task.sleep(for: .milliseconds(5)) }
  precondition(isolated.errors[target.key] == "Офлайн" && isolated.entries.isEmpty)
  isolated.ask("Ещё раз", target: target, scan: report.scanId, context: context)
  while calls < 2 { try await Task.sleep(for: .milliseconds(5)) }
  isolated.cancel(target)
  while isolated.pending.contains(target.key) { try await Task.sleep(for: .milliseconds(5)) }
  precondition(isolated.errors.isEmpty && isolated.entries.isEmpty)
  isolated.ask("Повторить", target: target, scan: report.scanId, context: context)
  while isolated.pending.contains(target.key) { try await Task.sleep(for: .milliseconds(5)) }
  precondition(
    isolated.entries[target.key]?.turns.count == 1 && isolated.entries[parent.key] == nil)
  try await NativeContracts.render(
    Inventory(store: store, destination: .project(project.id), finding: item.id),
    to: output, appearance: .darkAqua, size: NSSize(width: 1330, height: 770))
  guard let choose = NativeContracts.button("choose-" + target.key, in: host) else {
    throw AppError("Нет выбора отдельной копии")
  }
  choose.performClick(nil)
  try await Task.sleep(for: .milliseconds(40))
  guard store.picks.count == 1 && transfers.isEmpty,
    let confirm = NativeContracts.button("confirm-selection", in: host), confirm.isEnabled
  else {
    throw AppError("Копия недоступна для подтверждения")
  }
  confirm.performClick(nil)
  for _ in 0..<100 {
    if transfers.count == 1 && store.busy == nil { break }
    try await Task.sleep(for: .milliseconds(10))
  }
  precondition(transfers == ["site-copy.tgz"] && store.history.count == 1)
  print(
    "Inspector asked the agent, kept an item-scoped follow-up, persisted owner marks and confirmed one synthetic copy."
  )
}
