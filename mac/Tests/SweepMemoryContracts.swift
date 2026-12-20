import AppKit
import SwiftUI

extension NativeContracts {
  /// What the quick clean remembers of the owner's hand: an untick survives a relaunch and a
  /// row's move from one group to another, and is forgotten only when its row was not seen for
  /// thirty days. A group's tick in the side list that is not the open group's takes no more
  /// than the card's. A denial says what closed the place, and a helper of an installed
  /// application is named after it.
  @MainActor static func testSweepMemory(store: Store) async throws {
    let suite = "dev.qtclean.contract.sweep"
    let memory = UserDefaults(suiteName: suite)!
    defer { memory.removePersistentDomain(forName: suite) }
    memory.removePersistentDomain(forName: suite)
    let stub = SweepStub()
    var world = stub.world
    world.memory = memory
    func made() -> Sweep {
      Sweep(stream: { try await stub.run($0, input: $1, line: $2) }, world: world)
    }
    func row(_ sweep: Sweep, _ id: String) -> SweepRow {
      sweep.groups!.flatMap(\.rows).first { $0.id == id }!
    }
    let first = made()
    await first.look([], epoch: 0)
    first.toggle(row(first, "l_lumen"))
    first.toggle(row(first, "t_go"))
    guard !first.ticked.contains("l_lumen"), !first.ticked.contains("t_go") else {
      throw AppError("Снятая галочка не снялась")
    }
    // A relaunch: the unticks are read back, and a row that moved from the tools to the
    // applications, the same folder, stays unticked.
    stub.moved = true
    let again = made()
    await again.look([], epoch: 0)
    guard !again.ticked.contains("l_lumen"), !again.ticked.contains("a_go"),
      again.ticked.contains("a_lumen")
    else { throw AppError("Снятая галочка не пережила перезапуск: \(again.ticked.sorted())") }
    stub.moved = false
    // An untick whose row was not seen for thirty days is forgotten; one seen is kept.
    var kept = memory.dictionary(forKey: "sweepUnticked") as? [String: Double] ?? [:]
    let month = Date().timeIntervalSince1970 - 31 * 86400
    kept["delete:/nowhere/Library/Caches/old.app"] = month
    for key in kept.keys where key.hasSuffix("app.example.lumen") { kept[key] = month }
    memory.set(kept, forKey: "sweepUnticked")
    let third = made()
    await third.look([], epoch: 0)
    let now = memory.dictionary(forKey: "sweepUnticked") as? [String: Double] ?? [:]
    guard now["delete:/nowhere/Library/Caches/old.app"] == nil,
      now.contains(where: { $0.key.hasSuffix("Logs/app.example.lumen") && $0.value > month }),
      !third.ticked.contains("l_lumen")
    else { throw AppError("Старая снятая галочка не забылась или свежая потерялась: \(now)") }

    // In the side list a group that is not open ticks as on the card.
    let groups = third.groups!
    let apps = groups.first { $0.id == "apps" }!
    let tools = groups.first { $0.id == "tools" }!
    guard SweepPage.tickRows(apps, open: tools, shown: apps.rows) == nil,
      SweepPage.tickRows(tools, open: tools, shown: tools.rows)?.count == tools.rows.count
    else { throw AppError("Галочка закрытой группы взяла её невидимые строки") }
    third.cardToggle(apps)
    third.cardToggle(apps)
    let safe = Set(third.safe(apps).map(\.id))
    guard third.ticked.intersection(apps.rows.map(\.id)) == safe, !safe.contains("a_keeper")
    else { throw AppError("Галочка закрытой группы взяла больше безопасного") }

    // A denial says what closed the place; only macOS's privacy offers the settings.
    stub.closed = true
    stub.denied = true
    stub.linked = true
    await third.look([], epoch: 0)
    let said = Dictionary(uniqueKeysWithValues: third.groups!.map { ($0.id, $0.closed) })
    guard said["mail"] == "нет доступа", said["browsers"] == "это ссылка",
      said["xcode"] == "другой том", said["screenshots"] == "не читается",
      third.denials.filter(\.privacy).flatMap(\.groups) == ["Вложения Почты"]
    else { throw AppError("Причина закрытого места названа не так: \(said)") }
    stub.closed = false
    stub.denied = false
    stub.linked = false

    // A helper of an installed application is named after it, with no note.
    stub.helper = true
    await third.look([], epoch: 0)
    let ship = row(third, "a_ship")
    let host = third.groups!.first { $0.id == "apps" }!
    guard third.named(ship) == "Lumen Draw · ShipIt",
      third.note(ship, in: host) == nil
    else { throw AppError("Помощник приложения назван не так") }
    stub.helper = false
  }
}
