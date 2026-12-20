import AppKit
import SwiftUI

extension NativeContracts {
  /// The quick clean's runs through the store: what is sent, what the result says, how a
  /// failure, a look in flight, an application that started and the Trash's sheet are met.
  @MainActor static func testSweepRuns(
    store: Store, stub: SweepStub, shot: (String) -> URL
  ) async throws {
    let sweep = store.sweep
    let large = NSSize(width: 1160, height: 740)
    func settled() async throws {
      for _ in 0..<500 where store.busy != nil || sweep.sweeping || sweep.taking {
        try await Task.sleep(for: .milliseconds(10))
      }
    }
    func sent() throws -> [String] {
      struct Take: Decodable { let take: [String] }
      return try JSONDecoder().decode(Take.self, from: Data((stub.inputs.last ?? "").utf8)).take
    }
    func row(_ id: String) -> SweepRow { sweep.groups!.flatMap(\.rows).first { $0.id == id }! }
    func bytes(_ ids: [String]) -> Int64 { ids.map { row($0).bytes ?? 0 }.reduce(0, +) }
    /// One run of exactly these rows, ticked by hand.
    func run(_ ids: [String]) async throws {
      sweep.ticked = []
      for id in ids { sweep.toggle(row(id)) }
      store.freeSweep()
      try await settled()
    }

    // A run sends exactly the ticked ids; the result names what was deleted, what the disk
    // gained, what went to the Trash and what stayed and why; a fresh look follows with the
    // plain default again.
    // The runs start from the plain default: the hand of the earlier checks is forgotten.
    sweep.byHand = [:]
    sweep.consented = []
    let quay = "Не удалось удалить 3 шт., например «Cache.db»: Operation not permitted."
    stub.kept = ["a_quay": quay]
    stub.gained = .bytes(300_000_000)
    sweep.ticked = Set(SweepStub.smart).union(["i_lumen"])
    let expected = sweep.take
    let deleted = bytes(expected.filter { !["a_quay", "i_lumen"].contains($0) })
    let tools = bytes(expected.filter { $0.hasPrefix("t_") })
    let looks = stub.looks.count
    store.freeSweep()
    precondition(store.busy != nil && sweep.taking, "Очистка без Корзины не началась сразу")
    try await settled()
    guard try sent() == expected, let done = sweep.done, done.freed == deleted,
      done.lines == [
        "Удалено " + Finding.format(deleted) + ", на диске прибавилось 300 МБ.",
        "В Корзину ушло 1,18 ГБ.",
      ],
      done.kept == [.init(what: "~/Library/Caches/app.example.quay", reason: quay)],
      !done.nothing, store.history.count == expected.count - 1,
      store.history.contains(where: { $0.effect == "В Корзину" && $0.name == "Lumen-2.4.dmg" }),
      store.history.contains(where: { $0.name == "pnpm · хранилище пакетов" }),
      store.finished.contains("pnpm"), store.freed == tools, store.receipt?.moved.count == 1,
      stub.looks.count == looks + 1, sweep.ticked == ["a_quay"], store.issue == nil
    else { throw AppError("Итог очистки показан не так: \(String(describing: sweep.done))") }
    stub.kept = [:]
    sweep.focus = "apps"
    sweep.unfold = true
    try await render(
      Inventory(store: store, destination: .sweep), to: shot("sweep-done"),
      appearance: .darkAqua, size: large)

    // Files moved by a later run join what still lies in the Trash.
    try await run(["m_1"])
    guard store.receipt?.moved.count == 2 else {
      throw AppError("Новое перемещение затёрло прежнее: \(store.receipt?.moved.count ?? 0)")
    }

    // Without the volume's reading nothing freed is made up; with none gained it is said. An
    // untick survives the run: its row stays on disk and is not ticked again by default.
    stub.gained = .unknown
    sweep.toggle(row("a_quay"))
    try await run(["a_keeper"])
    guard sweep.done?.lines == ["Удалено 214 МБ."], !sweep.ticked.contains("a_quay") else {
      throw AppError("Без замера тома итог выдумал освобождённое: \(sweep.done?.lines ?? [])")
    }
    stub.gained = .bytes(0)
    try await run(["b_drift"])
    guard sweep.done?.lines == ["Удалено 468 МБ. Свободное место пока не изменилось."] else {
      throw AppError("Нулевой прирост сказан не так: \(sweep.done?.lines ?? [])")
    }
    stub.gained = .same

    // A run where everything stayed is no success: the warning, and the reasons open.
    stub.keepAll = true
    try await run(["a_quay"])
    guard let none = sweep.done, none.nothing, none.lines == ["Ничего не удалено."],
      none.kept.count == 1, sweep.unfold
    else { throw AppError("Пустой прогон выглядит как успех: \(String(describing: sweep.done))") }
    stub.keepAll = false
    try await render(
      Inventory(store: store), to: shot("home-sweep-kept"), appearance: .darkAqua, size: large)

    // An application that started after the look is left out, unless the owner ticked that
    // very row while it showed «приложение запущено»; the result names what was left.
    stub.running.insert("app.example.quay")
    try await run(["a_quay", "a_harbor"])
    stub.running.remove("app.example.quay")
    guard try sent() == ["a_harbor"], sweep.done?.skipped == ["Quay Mail"],
      sweep.done?.lines.last == "Не тронуто, потому что приложение запущено: Quay Mail."
    else { throw AppError("Запущенное после просмотра приложение потеряло кэш: \(try sent())") }

    // A run that failed is followed by a fresh look and the quiet refresh; ticks do not stay
    // on rows that are gone, and the engine's words are shown as they are.
    stub.garble = true
    store.freshness.wanted = nil
    let before = stub.looks.count
    try await run(["a_quay"])
    guard sweep.refusal != nil, stub.looks.count == before + 1, store.freshness.wanted != nil,
      !sweep.ticked.contains("a_quay"), sweep.groups?.flatMap(\.rows).contains(where: { $0.id == "a_quay" }) == false
    else { throw AppError("После сбоя не посмотрели заново: \(sweep.ticked.sorted())") }
    let refusal = "Отчёт сохранён другой проверкой. Запустите проверку ещё раз."
    stub.refusal = refusal
    let journal = store.history.count
    try await run(["d_data"])
    guard sweep.refusal == refusal, sweep.ticked.contains("d_data"),
      store.history.count == journal, store.issue == nil
    else { throw AppError("Отказ ядра показан не так: \(sweep.refusal ?? "нет")") }

    try await testTrashSheet(store: store, stub: stub, shot: shot)
  }

  /// The Trash asks first, with the figures of a look taken at the press, and the sheet sends
  /// exactly what it was opened for, or nothing when a look lands underneath.
  @MainActor static func testTrashSheet(
    store: Store, stub: SweepStub, shot: (String) -> URL
  ) async throws {
    let sweep = store.sweep
    func settled() async throws {
      for _ in 0..<500 where store.busy != nil || sweep.sweeping || sweep.taking {
        try await Task.sleep(for: .milliseconds(10))
      }
    }
    func row(_ id: String) -> SweepRow { sweep.groups!.flatMap(\.rows).first { $0.id == id }! }
    struct Take: Decodable { let take: [String] }
    func open() async throws {
      store.freeSweep()
      for _ in 0..<300 where !sweep.confirming { try await Task.sleep(for: .milliseconds(10)) }
    }
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    sweep.toggle(row("d_notes"))
    let looks = stub.looks.count
    var applied = stub.inputs.count
    try await open()
    guard sweep.confirming, stub.looks.count == looks + 1, stub.inputs.count == applied,
      sweep.warning == "Корзина будет очищена: 12,04 ГБ, 14 объектов. Вернуть их будет нельзя."
    else { throw AppError("Корзина ушла без свежего просмотра: \(sweep.warning)") }
    try await render(
      TrashSheet(store: store, sweep: sweep), to: shot("sweep-confirm-trash"),
      appearance: .darkAqua, size: NSSize(width: 480, height: 250))
    sweep.cancel()
    guard !sweep.confirming, stub.inputs.count == applied else {
      throw AppError("«Отмена» отправила Корзину")
    }

    // The fresh look finds the Trash held: the card says why, and the rest goes without it.
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    sweep.toggle(row("s_1"))
    stub.trashHeld = true
    store.freeSweep()
    for _ in 0..<300 where stub.inputs.count == applied {
      try await Task.sleep(for: .milliseconds(10))
    }
    try await settled()
    stub.trashHeld = false
    let alone = try JSONDecoder().decode(Take.self, from: Data(stub.inputs.last!.utf8)).take
    guard !sweep.confirming, alone.contains("s_1"), !alone.contains(where: { $0.hasPrefix("x_trash") }),
      sweep.notice == "Корзина не очищена: Объект использует работающий процесс «Finder»."
    else { throw AppError("Недоступная Корзина остановила очистку молча: \(sweep.notice ?? "")") }
    // The store became busy while the fresh look went: that is said, and nothing is sent.
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    let sent = stub.inputs.count
    stub.hold = 3
    stub.paused = true
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    sweep.toggle(row("i_harbor"))
    store.freeSweep()
    for _ in 0..<300 where sweep.counted.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
    store.busy = "Идёт проверка"
    stub.paused = false
    stub.hold = nil
    for _ in 0..<300 where sweep.sweeping { try await Task.sleep(for: .milliseconds(10)) }
    for _ in 0..<5 { await Task.yield() }
    guard !sweep.confirming, stub.inputs.count == sent,
      sweep.notice == "QtClean занят другой работой: очистка не началась."
    else { throw AppError("Занятое приложение молча не начало очистку") }
    store.busy = nil
    applied = stub.inputs.count

    // A look that lands while the sheet is open closes it and says why; nothing is sent.
    try await open()
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    store.confirmSweep()
    guard !sweep.confirming, sweep.notice != nil, stub.inputs.count == applied else {
      throw AppError("Подтверждение пережило новый просмотр")
    }

    // The sheet sends exactly what it was opened for, whatever the selection became; while
    // the store is busy its button does nothing. A Trash that changed since is kept whole.
    try await open()
    let frozen = sweep.frozen?.ids ?? []
    sweep.ticked = []
    store.busy = "Идёт проверка"
    store.confirmSweep()
    guard sweep.confirming, stub.inputs.count == applied else {
      throw AppError("Кнопка листа сработала при занятом приложении")
    }
    store.busy = nil
    stub.trashChanged = true
    store.confirmSweep()
    try await settled()
    let took = try JSONDecoder().decode(Take.self, from: Data(stub.inputs.last!.utf8)).take
    guard took == frozen, frozen.contains("x_trash-14"), frozen.count > 1,
      sweep.done?.kept == [.init(what: "~/.Trash", reason: SweepStub.changed)]
    else { throw AppError("Лист отправил не то, для чего открыт: \(took) vs \(frozen)") }

    // After the Trash is emptied the app no longer says that moved objects lie in it.
    store.receipt = Outcome(
      moved: [.init(source: Fixture.home + "/Downloads/a", trash: Fixture.home + "/.Trash/a")],
      stopped: nil)
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    try await open()
    store.confirmSweep()
    try await settled()
    guard store.receipt == nil, store.history.contains(where: { $0.effect == "Корзина очищена" }),
      !store.history.contains(where: { $0.effect == "В Корзину" })
    else { throw AppError("После очистки Корзины приложение говорит о перемещённом в неё") }

    // No look starts while a run goes; a look that began under the sheet is dropped, not
    // reused, and one fresh look follows the run.
    stub.bring([stub.trash])
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    sweep.toggle(row("d_talk"))
    try await open()
    stub.hold = 2
    stub.paused = true
    store.sweepNow()
    for _ in 0..<200 where sweep.counted.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
    stub.stalled = true
    let under = sweep.frozen?.ids ?? []
    let before = stub.looks.count
    store.confirmSweep()
    guard !sweep.sweeping, sweep.taking else { throw AppError("Просмотр не уступил очистке") }
    store.sweepNow()
    store.sweepIfDue()
    for _ in 0..<5 { await Task.yield() }
    guard stub.looks.count == before, !sweep.sweeping else {
      throw AppError("Просмотр начался во время очистки")
    }
    stub.paused = false
    stub.stalled = false
    stub.hold = nil
    try await settled()
    let last = try JSONDecoder().decode(Take.self, from: Data(stub.inputs.last!.utf8)).take
    guard stub.looks.count == before + 1, sweep.failure == nil, last == under,
      under.contains("d_talk")
    else { throw AppError("После очистки не один свежий просмотр: \(stub.looks.count - before)") }
    stub.trashChanged = false

    // An application that starts between the sheet and «Очистить» is left out at that press.
    stub.bring(["a_lumen", stub.trash])
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    sweep.toggle(row("a_lumen"))
    try await open()
    guard sweep.frozen?.ids.contains("a_lumen") == true else {
      throw AppError("Лист открыт без кэша приложения")
    }
    stub.running.insert("app.example.lumen")
    store.confirmSweep()
    try await settled()
    stub.running.remove("app.example.lumen")
    let late = try JSONDecoder().decode(Take.self, from: Data(stub.inputs.last!.utf8)).take
    guard late == [stub.trash], sweep.done?.skipped == ["Lumen Draw"] else {
      throw AppError("«Очистить» не посмотрело на запущенные приложения: \(late)")
    }

    // A Trash of which every entry partly stayed freed bytes: that is no «Ничего не удалено».
    stub.bring([stub.trash])
    stub.trashPartly = true
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    sweep.ticked = []
    sweep.toggle(row(stub.trash))
    try await open()
    store.confirmSweep()
    try await settled()
    stub.trashPartly = false
    guard let partly = sweep.done, !partly.nothing, partly.freed >= 5_000_000_000,
      partly.lines.first?.hasPrefix("Освобождено") == true,
      partly.kept.contains(where: { $0.what == "~/.Trash" })
    else { throw AppError("Частично очищенная Корзина названа пустым прогоном") }
  }
}
