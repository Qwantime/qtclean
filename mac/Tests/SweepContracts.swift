import AppKit
import SwiftUI

extension NativeContracts {
  /// The quick clean of the overview through a fake engine: the automatic look is quiet and
  /// fills in group by group, the first selection is the engine's smart rows less running
  /// applications, what the owner ticked and unticked survives a later look, a group's tick
  /// never takes more than the owner sees, and a fresh look is not repeated on return.
  @MainActor static func testSweep(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    try await testSweepDecoding()
    try testSweepHasNoHook()
    let engine = Fixture.Engine()
    let stub = engine.sweep
    let store = Fixture.store(engine, folder: temp)
    let sweep = store.sweep
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let large = NSSize(width: 1160, height: 740)
    let small = NSSize(width: 730, height: 490)
    func settled() async throws {
      for _ in 0..<500 where store.busy != nil || sweep.sweeping || sweep.taking {
        try await Task.sleep(for: .milliseconds(10))
      }
    }

    // The automatic look is the quiet one, and groups arrive one by one.
    store.report = Fixture.report
    stub.hold = 5
    stub.paused = true
    store.sweepIfDue()
    for _ in 0..<300 where sweep.counted.count < 5 { try await Task.sleep(for: .milliseconds(10)) }
    let order = ["tools", "apps", "browsers", "logs", "xcode"]
    guard Set(sweep.counted.keys) == Set(order), sweep.groups == nil,
      sweep.lines.filter(\.counting).count == 6, sweep.lines.prefix(5).map(\.id) == order,
      sweep.counted["tools"] == 14_740_000_000, stub.looks == [true]
    else { throw AppError("Группы пришли не по одной: \(sweep.counted) \(stub.looks)") }
    try await render(
      Inventory(store: store), to: shot("home-sweeping"), appearance: .darkAqua, size: large)
    precondition(stub.looks.count == 1, "Обзор запустил второй поиск поверх первого")
    stub.paused = false
    try await settled()

    // The first selection is the smart rows, less those of a running application: the
    // engine names the application by its bundle identifier, also for a browser.
    guard sweep.groups?.count == 11, sweep.ticked == Set(SweepStub.smart) else {
      throw AppError("Первый выбор не равен умному: \(sweep.ticked.sorted())")
    }
    func group(_ id: String) -> SweepGroup { sweep.groups!.first { $0.id == id }! }
    func row(_ id: String) -> SweepRow { sweep.groups!.flatMap(\.rows).first { $0.id == id }! }
    let apps = group("apps")
    guard sweep.note(row("a_harbor"), in: apps) == "приложение запущено",
      sweep.note(row("l_harbor"), in: group("logs")) == "приложение запущено",
      sweep.note(row("b_compass"), in: group("browsers")) == "приложение запущено",
      sweep.note(row("a_tide"), in: apps) == "приложение не установлено",
      sweep.note(row("a_apple"), in: apps) == nil,
      sweep.note(row("b_drift"), in: group("browsers")) == nil,
      sweep.note(row("a_ide"), in: apps) == SweepStub.ide,
      store.sweepTitle(row("a_lumen"), in: apps) == "Lumen Draw",
      store.sweepTitle(row("b_compass"), in: group("browsers")) == "Compass Browser",
      store.sweepTitle(row("t_pnpm"), in: group("tools")) == "pnpm · хранилище пакетов",
      store.sweepFinding(row("t_pnpm"), in: group("tools"))?.id == "pnpm",
      store.sweepTitle(row(stub.trash), in: group("trash")) == "14 объектов",
      store.sweepTitle(row("l_sync"), in: group("logs")) == "SyncAgent"
    else { throw AppError("Строки названы не так") }

    // On the card a group's tick switches between nothing and the safe set, never more.
    guard sweep.cardTick(apps) == .full, sweep.cardTick(group("tools")) == .full,
      sweep.cardTick(group("browsers")) == nil, sweep.cardTick(group("xcode")) == nil,
      sweep.cardTick(group("downloads")) == nil, sweep.cardTick(group("docker")) == .empty,
      sweep.beyond == 0,
      Sweep.size(sweep.shown(group("xcode"))) == "—"
    else { throw AppError("Галочки групп на карточке неверны") }
    // The Trash is one object, named by its sheet from a fresh look: its cell has a tick, off
    // by default, that takes the Trash row.
    let trash = group("trash")
    guard sweep.cardTick(trash) == .empty, !sweep.ticked.contains(stub.trash) else {
      throw AppError("У Корзины на карточке нет галочки")
    }
    sweep.cardToggle(trash)
    guard sweep.ticked.contains(stub.trash), sweep.cardTick(trash) == .full, sweep.beyond == 0
    else { throw AppError("Галочка Корзины на карточке не взяла её строку") }
    sweep.cardToggle(trash)
    guard !sweep.ticked.contains(stub.trash) else { throw AppError("Корзина не снялась") }
    // A press on a cell, its tick aside, opens the page on that group: also without a tick.
    let next = QuickClean.opening("downloads", sweep: sweep)
    guard next.route == .sweep, sweep.focus == "downloads",
      try await title("sweep-free", in: Inventory(store: store, destination: .sweep)) != nil
    else { throw AppError("Ячейка группы без галочки не открыла её страницу") }
    sweep.cardToggle(apps)
    let safe: Set = ["a_lumen", "a_tide", "a_quay"]
    guard sweep.cardTick(apps) == .empty, sweep.ticked.isDisjoint(with: Set(apps.rows.map(\.id)))
    else { throw AppError("Галочка группы не сняла группу") }
    sweep.cardToggle(apps)
    guard sweep.ticked.intersection(apps.rows.map(\.id)) == safe else {
      throw AppError("Галочка группы взяла больше безопасного: \(sweep.ticked.sorted())")
    }
    // Beyond the safe set a row is ticked by hand on the page, and the card says so.
    sweep.toggle(row("a_keeper"))
    sweep.toggle(row("a_ide"))
    guard sweep.cardTick(apps) == .part, sweep.beyond == 214_000_000,
      QuickClean.beyondLine(sweep.beyond) == "Отмечено вручную сверх безопасного: 214 МБ",
      !sweep.ticked.contains("a_ide")
    else { throw AppError("Сверх безопасного отмечено не так: \(sweep.beyond)") }
    // On the page a group's tick takes the rows the search shows, less running applications.
    let lumen = apps.rows.filter { $0.name.contains("lumen") }
    sweep.pageToggle(apps, rows: lumen)
    guard !sweep.ticked.contains("a_lumen"), sweep.ticked.contains("a_tide"),
      sweep.pageTick(apps, rows: lumen) == .empty
    else { throw AppError("Галочка группы под поиском тронула скрытые строки") }
    sweep.pageToggle(apps, rows: apps.rows)
    guard sweep.ticked.isSuperset(of: ["a_lumen", "a_tide", "a_quay", "a_keeper", "a_apple"]),
      !sweep.ticked.contains("a_harbor"), !sweep.ticked.contains("a_ide"),
      sweep.pageTick(apps, rows: apps.rows) == .full
    else { throw AppError("Галочка группы на странице взяла запущенное приложение") }

    // What the owner ticked and unticked by hand survives a new look, where the row is still
    // there and free; the rest is the default again.
    sweep.toggle(row("l_lumen"))
    sweep.toggle(row("d_film"))
    sweep.toggle(row("a_harbor"))
    stub.remove(["a_apple"])
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    let expected = Set(SweepStub.smart).subtracting(["l_lumen"])
      .union(["a_keeper", "d_film", "a_harbor"])
    guard sweep.ticked == expected else {
      throw AppError("Новый просмотр потерял руку владельца: \(sweep.ticked.symmetricDifference(expected))")
    }

    // The button names what goes at once; what goes to the Trash is said apart.
    let ids: [String] = SweepStub.smart.filter { $0 != "l_lumen" } + ["a_keeper", "a_harbor"]
    let now: Int64 = ids.map { row($0).bytes ?? 0 }.reduce(0, +)
    guard sweep.now == now, sweep.later == 8_420_000_000, store.depths.ready == now,
      QuickClean.trashLine(sweep.later) == "и 8,42 ГБ в Корзину",
      try await title("quick-clean", in: Inventory(store: store)) == "Освободить "
        + Finding.format(now)
    else { throw AppError("Кнопка не назвала то, что уйдёт сразу") }
    // The deck speaks of the sweep only while its page is on screen, not over a finding.
    guard try await title("sweep-free", in: Inventory(store: store, destination: .sweep)) != nil,
      try await title("sweep-free", in: Inventory(store: store, destination: .sweep, finding: "pnpm"))
        == nil
    else { throw AppError("Кнопка быстрой очистки осталась над находкой") }

    // The page; a place macOS would not let the engine read; a link that leads elsewhere.
    sweep.focus = "apps"
    try await render(
      Inventory(store: store, destination: .sweep), to: shot("sweep"), appearance: .darkAqua,
      size: large)
    sweep.focus = "tools"
    try await render(
      Inventory(store: store, destination: .sweep), to: shot("sweep-narrow"),
      appearance: .darkAqua, size: small)
    // Docker's build cache: one object without a path, and Docker's own note.
    sweep.focus = "docker"
    try await render(
      Inventory(store: store, destination: .sweep), to: shot("sweep-docker"),
      appearance: .darkAqua, size: large)
    stub.denied = true
    stub.linked = true
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    let denials = sweep.denials
    let privacy = denials.first(where: { $0.privacy })
    let link = denials.first(where: { !$0.privacy })
    guard denials.count == 2, privacy?.groups == ["Вложения Почты"],
      link?.sentence == SweepStub.link,
      sweep.cardTick(group("mail")) == nil, sweep.shown(group("mail")) == nil
    else { throw AppError("Закрытое место показано не так: \(denials)") }
    sweep.focus = "mail"
    try await render(
      Inventory(store: store, destination: .sweep), to: shot("sweep-denied"),
      appearance: .darkAqua, size: large)
    stub.denied = false
    stub.linked = false

    // Without Full Disk Access the automatic look leaves what macOS would ask about; the
    // owner's «Проверить» looks there and is remembered.
    stub.access = false
    store.sweepNow()
    try await settled()
    guard stub.looks.last == true, sweep.unasked == ["Установщики и образы", "Загрузки", "Вложения Почты", "Снимки экрана"],
      group("downloads").unasked, group("downloads").bytes == nil, row("b_safari").unasked,
      !sweep.can(row("b_safari"), in: group("browsers")), group("trash").privacy,
      !sweep.asked
    else { throw AppError("Тихий просмотр заглянул туда, где macOS спросила бы: \(sweep.unasked)") }
    try await render(
      Inventory(store: store), to: shot("home-quiet"), appearance: .darkAqua, size: large)
    store.sweepAsk()
    try await settled()
    store.sweepNow()
    try await settled()
    guard stub.looks.suffix(2) == [false, false], sweep.asked, sweep.unasked.isEmpty
    else { throw AppError("«Проверить» не спросило или не запомнилось: \(stub.looks)") }
    stub.access = true
    store.sweepNow()
    try await settled()

    // A look that answers no group is an error with «Повторить», never «Считаем…».
    let empty = Fixture.Engine()
    empty.sweep.hollow = true
    let blind = Fixture.store(empty, folder: temp.appendingPathComponent("hollow"))
    blind.report = Fixture.report
    await blind.sweep.look(blind.sweepScope(), epoch: blind.epoch)
    guard blind.sweep.groups == nil, blind.sweep.failure != nil, blind.readyLine == nil else {
      throw AppError("Пустой ответ стал списком групп")
    }
    try await render(
      Inventory(store: blind), to: shot("home-sweep-failed"), appearance: .darkAqua, size: large)
    try await testSweepMemory(store: store)
    try await testSweepRuns(store: store, stub: stub, shot: shot)
    try await testSweepDocker(store: store, stub: stub, shot: shot)

    // A sweep younger than ten minutes is not repeated when the overview appears again.
    let before = stub.looks.count
    try await render(
      Inventory(store: store), to: temp.appendingPathComponent("again.png"),
      appearance: .darkAqua, size: large)
    guard stub.looks.count == before, !sweep.due(epoch: store.epoch),
      sweep.due(Date().addingTimeInterval(601), epoch: store.epoch),
      sweep.due(epoch: store.epoch + 1)
    else { throw AppError("Свежий поиск повторён при возврате на обзор") }
    print(
      "The quick clean looked quietly, kept the owner's own ticks across looks, ticked no more than the safe set on the card, and sent exactly what was confirmed."
    )
  }

  /// An unknown group, an unknown way and unknown fields decode; missing sizes are a dash;
  /// a look with no group at all is an error.
  @MainActor static func testSweepDecoding() async throws {
    let board = """
      {"groups": [
        {"id": "tools", "way": "delete", "state": "looked", "bytes": null, "denied": null,
         "cause": null, "more": null, "rows": [
          {"id": "r1", "name": "store", "path": "/x/store", "bytes": null, "changed_at": null,
           "state": "free", "reason": null, "smart": true, "bundle": null, "glow": 3}]},
        {"id": "cloud", "way": "evaporate", "bytes": 5, "rows": [
          {"id": "r2", "name": "a", "path": "/x/a", "bytes": 5, "state": "free", "smart": true}],
         "shape": {"a": 1}},
        {"id": "logs", "way": "delete", "rows": [{"name": "no id"}]},
        {"id": "downloads", "way": "trash", "state": "unasked", "bytes": null, "rows": []},
        {"id": "mail", "way": "trash", "denied": "Ссылка.", "cause": "link", "rows": [
          {"id": "r3", "name": "Safari", "path": "/x/s", "state": "unasked", "bundle": "a.b.c"}]}
      ], "future": true}
      """
    let stub = SweepStub()
    let probe = Sweep(stream: { _, _, _ in Data(board.utf8) }, world: stub.world)
    await probe.look([], epoch: 0)
    guard let groups = probe.groups, groups.map(\.id) == ["tools", "cloud", "logs", "downloads", "mail"],
      groups[0].title == "Кэши инструментов", groups[1].title == "cloud", groups[1].way == nil,
      groups[0].bytes == nil, groups[0].rows[0].bytes == nil, groups[2].rows.isEmpty,
      groups[3].unasked, !groups[0].unasked, groups[4].privacy == false,
      groups[4].rows[0].unasked, groups[4].rows[0].bundle == "a.b.c",
      Sweep.size(probe.shown(groups[0])) == "—", probe.pageTick(groups[1], rows: groups[1].rows) == nil,
      probe.ticked == ["r1"], probe.lines.map(\.title).contains("cloud"), probe.failure == nil
    else { throw AppError("Поиск с неизвестными полями разобран не так: \(probe.failure ?? "")") }
    let receipt = try JSONDecoder.wire.decode(
      SweepReceipt.self,
      from: Data(
        """
        {"deleted": [{"path": "/x", "bytes": 5, "inode": 1}],
         "kept": [{"id": "r9", "path": null, "reason": "Этой строки больше нет в списке."}],
         "freed": 5, "spare": []}
        """.utf8))
    let tally = try JSONDecoder.wire.decode(
      SweepTally.self, from: Data(#"{"group": "cloud", "bytes": null, "x": 1}"#.utf8))
    guard receipt.moved.isEmpty, receipt.emptied == nil, receipt.gained == nil,
      receipt.kept.first?.path == nil, receipt.deleted.first?.bytes == 5, tally.group == "cloud"
    else { throw AppError("Квитанция с неизвестными полями разобрана не так") }
    let empty = Sweep(stream: { _, _, _ in Data(#"{"groups": []}"#.utf8) }, world: stub.world)
    await empty.look([], epoch: 0)
    guard empty.groups == nil, empty.failure != nil, empty.blind else {
      throw AppError("Ответ без групп не стал ошибкой")
    }
  }

  /// What the quick clean needs from outside comes in when the store is made: the app's own
  /// sources hold no hook a contract could set.
  static func testSweepHasNoHook() throws {
    let folder = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
      .appendingPathComponent("mac/App")
    let sources = try FileManager.default.contentsOfDirectory(atPath: folder.path)
      .filter { $0.hasSuffix(".swift") }
    precondition(!sources.isEmpty, "Исходники приложения не найдены")
    for name in sources {
      let text = try String(contentsOf: folder.appendingPathComponent(name), encoding: .utf8)
      guard !text.contains("standIn") else { throw AppError("В \(name) осталась подмена для проверок") }
    }
  }

  /// The title of a native button once the view has drawn it, in a window off screen.
  @MainActor static func title(_ id: String, in view: some View) async throws -> String? {
    let window = NSWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 1160, height: 740),
      styleMask: [.borderless], backing: .buffered, defer: false)
    let host = NSHostingView(rootView: view)
    window.contentView = host
    window.isReleasedWhenClosed = false
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    for _ in 0..<40 where button(id, in: host) == nil {
      try await Task.sleep(for: .milliseconds(20))
    }
    return button(id, in: host)?.title
  }
}
