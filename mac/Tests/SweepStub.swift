import AppKit

/// The engine's sweep as the contracts and the gallery need it: a made-up home with every
/// group, a record of each command and of what it read on stdin, and a run that moves and
/// deletes nothing.
@MainActor final class SweepStub {
  enum Gain { case same, unknown, bytes(Int64) }
  var calls: [[String]] = []
  /// What `sweep-apply` read on stdin, one entry per run.
  var inputs: [String] = []
  /// The next run is refused with these words.
  var refusal: String?
  /// Every look fails with these words while they are set.
  var failure: String?
  /// Rows a run leaves where they are, with the engine's reason.
  var kept: [String: String] = [:]
  /// Every row of a run is kept, as when the look at open files failed.
  var keepAll = false
  /// The next run takes what it was given and then answers something that is no receipt.
  var garble = false
  /// How much the free space grew over a run.
  var gained = Gain.same
  /// The sweep stops after this many groups while `paused` is set.
  var hold: Int?
  var paused = false
  /// A run waits while this is set.
  var stalled = false
  /// macOS lets the engine read everything.
  var access = true
  var denied = false
  /// The browsers' caches are a link to elsewhere.
  var linked = false
  /// Something lands in the Trash: its row is another row.
  var trashChanged = false
  /// The look answers with no group at all.
  var hollow = false
  /// The go-build cache is no finding of the inventory any more: it is a row of `apps`.
  var moved = false
  /// An installed application's helper keeps a cache of its own.
  var helper = false
  /// A running process holds the Trash.
  var trashHeld = false
  /// Emptying the Trash leaves part of every entry: bytes go, nothing goes whole.
  var trashPartly = false
  /// Places closed for other reasons than privacy: another volume, a file, plain rights.
  var closed = false
  /// No Docker on this Mac: its group is not in the answer.
  var dockerAbsent = false
  /// Docker is not running.
  var dockerStopped = false
  static let dockerStopping = "Docker не запущен: кэш сборки не измерен."
  /// Applications that run now, by bundle identifier.
  var running: Set<String> = ["app.example.harbor", "app.example.compass"]
  /// Rows a run took: the next sweep no longer finds them.
  private(set) var taken: Set<String> = []

  static let apps = [
    "app.example.harbor": "Harbor Notes", "app.example.lumen": "Lumen Draw",
    "app.example.quay": "Quay Mail", "app.example.compass": "Compass Browser",
  ]
  /// The first selection: the engine's smart rows less those of a running application.
  static let smart = [
    "t_pnpm", "t_go", "t_cargo", "t_playwright", "t_npm", "a_lumen", "a_tide", "a_quay", "l_lumen",
    "l_sync",
  ]
  static let denial = "macOS не дал прочитать эту папку. Включите QtClean в «Полном доступе к диску»."
  static let link = "Папка ведёт по ссылке в другое место. QtClean её не трогает."
  static let ide = "Здесь лежит не только кэш: локальная история IDE. Очистите его в самой программе."
  static let changed = "Корзина изменилась после проверки. Проверьте ещё раз."

  /// Made-up answers about this Mac: what runs is this stub's set, a few applications are
  /// installed, and macOS could purge 8.7 GB.
  var world: SweepWorld {
    SweepWorld(
      running: { [unowned self] in self.running },
      app: { id in Self.apps[id].map { SweepApp(name: $0, icon: nil) } },
      purgeable: { 8_700_000_000 }, memory: nil)
  }
  /// The trash row's id names what lies in it.
  var trash: String { trashChanged ? "x_trash-15" : "x_trash-14" }

  private static func row(
    _ id: String, _ name: String, _ path: String, _ bytes: Int64, smart: Bool = false,
    held: String? = nil, days: Double = 2, bundle: String? = nil
  ) -> [String: Any] {
    [
      "id": id, "name": name, "path": Fixture.home + "/" + path, "bytes": bytes,
      "changed_at": Int(Fixture.now - days * 86400), "state": held == nil ? "free" : "held",
      "reason": held ?? NSNull(), "smart": smart && held == nil, "origin": "fixture",
      "bundle": bundle ?? NSNull(),
    ]
  }
  private static func group(
    _ id: String, _ way: String, _ rows: [[String: Any]], denied: (String, String)? = nil,
    more: (Int, Int64)? = nil
  ) -> [String: Any] {
    let bytes = rows.compactMap { $0["bytes"] as? Int64 }.reduce(0, +) + (more?.1 ?? 0)
    return [
      "id": id, "way": way, "state": "looked", "bytes": bytes, "denied": denied?.0 ?? NSNull(),
      "cause": denied?.1 ?? NSNull(),
      "more": more.map { ["count": $0.0, "bytes": $0.1] as [String: Any] } ?? NSNull(),
      "rows": rows,
    ]
  }
  private static func unasked(_ id: String, _ way: String) -> [String: Any] {
    [
      "id": id, "way": way, "state": "unasked", "bytes": NSNull(), "denied": NSNull(),
      "cause": NSNull(), "more": NSNull(), "rows": [[String: Any]](),
    ]
  }
  static let mail = "Library/Containers/com.apple.mail/Data/Library/Mail Downloads/"
  static let safari = "Library/Containers/com.apple.Safari/Data/Library/Caches"
  /// Every group in the engine's order. A quiet look without Full Disk Access leaves what
  /// macOS would ask about.
  func board(quiet: Bool) -> [[String: Any]] {
    typealias S = SweepStub
    let gb = S.gb
    let spare = quiet && !access
    let privacy = (S.denial, "privacy")
    var safari = S.row(
      "b_safari", "com.apple.Safari", S.safari, 310_000_000, days: 1, bundle: "com.apple.Safari")
    if spare {
      safari["state"] = "unasked"
      safari["bytes"] = NSNull()
      safari["reason"] = "Без полного доступа к диску QtClean сюда не заглядывал."
    }
    let groups: [[String: Any]?] = [
      S.group(
        "tools", "delete",
        [
          S.row("t_pnpm", "store", "Library/pnpm/store", 5_200_000_000, smart: true, days: 1),
          S.row(
            "t_uv", "uv", ".cache/uv", 3_900_000_000,
            held: "Файл здесь открыт процессом uv. Закройте его и повторите.", days: 0.2),
          moved
            ? nil
            : S.row("t_go", "go-build", "Library/Caches/go-build", 2_300_000_000, smart: true, days: 4),
          S.row("t_cargo", "registry", ".cargo/registry", 1_600_000_000, smart: true, days: 8),
          S.row(
            "t_playwright", "ms-playwright", "Library/Caches/ms-playwright", 1_100_000_000,
            smart: true, days: 30),
          S.row(
            "t_npm", "sha512", ".npm/_cacache/content-v2/sha512", 640_000_000, smart: true, days: 5),
        ].compactMap { $0 }),
      S.group(
        "apps", "delete",
        [
          S.row(
            "a_harbor", "app.example.harbor", "Library/Caches/app.example.harbor", 1_420_000_000,
            smart: true, days: 0.1, bundle: "app.example.harbor"),
          S.row("a_ide", "ExampleIDE", "Library/Caches/ExampleIDE", 905_000_000, held: S.ide),
          S.row(
            "a_lumen", "app.example.lumen", "Library/Caches/app.example.lumen", 812_000_000,
            smart: true, days: 6, bundle: "app.example.lumen"),
          S.row(
            "a_tide", "org.example.tidepool", "Library/Caches/org.example.tidepool", 640_000_000,
            smart: true, days: 40, bundle: "org.example.tidepool"),
          S.row(
            "a_quay", "app.example.quay", "Library/Caches/app.example.quay", 380_000_000,
            smart: true, days: 3, bundle: "app.example.quay"),
          S.row(
            "a_apple", "com.apple.example.cache", "Library/Caches/com.apple.example.cache",
            260_000_000, days: 2, bundle: "com.apple.example.cache"),
          S.row("a_keeper", "venvkeeper", "Library/Caches/venvkeeper", 214_000_000, days: 12),
          moved
            ? S.row("a_go", "go-build", "Library/Caches/go-build", 2_300_000_000, smart: true, days: 4)
            : nil,
          helper
            ? S.row(
              "a_ship", "app.example.lumen.ShipIt", "Library/Caches/app.example.lumen.ShipIt",
              96_000_000, smart: true, bundle: "app.example.lumen.ShipIt")
            : nil,
        ].compactMap { $0 }),
      S.group(
        "browsers", "delete",
        linked
          ? []
          : [
            S.row(
              "b_compass", "Compass", "Library/Caches/Compass", 2_140_000_000, days: 0.3,
              bundle: "app.example.compass"),
            S.row(
              "b_drift", "org.example.drift", "Library/Caches/org.example.drift", 468_000_000,
              days: 20, bundle: "org.example.drift"),
            safari,
          ], denied: linked ? (S.link, "link") : nil),
      S.group(
        "logs", "delete",
        [
          S.row(
            "l_harbor", "app.example.harbor", "Library/Logs/app.example.harbor", 31_000_000,
            smart: true, days: 0.1, bundle: "app.example.harbor"),
          S.row(
            "l_lumen", "app.example.lumen", "Library/Logs/app.example.lumen", 12_400_000,
            smart: true, bundle: "app.example.lumen"),
          S.row("l_sync", "SyncAgent", "Library/Logs/SyncAgent", 7_600_000, smart: true, days: 9),
        ]),
      S.group(
        "xcode", "delete", [],
        denied: closed ? ("Папка на другом томе. QtClean её не трогает.", "volume") : nil),
      dockerAbsent
        ? nil
        : S.group(
          "docker", "delete",
          dockerStopped
            ? []
            : [
              [
                "id": "k_docker", "name": "Кэш сборки Docker", "path": NSNull(),
                "bytes": Int64(13_800_000_000), "changed_at": NSNull(), "state": "free",
                "reason": NSNull(), "smart": false, "bundle": NSNull(),
              ]
            ], denied: dockerStopped ? (S.dockerStopping, "other") : nil),
      spare
        ? S.unasked("installers", "trash")
        : S.group(
          "installers", "trash",
          [
            S.row("i_lumen", "Lumen-2.4.dmg", "Downloads/Lumen-2.4.dmg", 1_180_000_000, days: 25),
            S.row("i_harbor", "HarborSetup.pkg", "Desktop/HarborSetup.pkg", 64_000_000, days: 61),
          ]),
      spare
        ? S.unasked("downloads", "trash")
        : S.group(
          "downloads", "trash",
          [
            S.row("d_film", "season-finale.mov", "Downloads/season-finale.mov", 8_420_000_000),
            S.row(
              "d_data", "dataset-2026.zip", "Downloads/dataset-2026.zip", 3_270_000_000, days: 90),
            S.row("d_talk", "talk-recording.m4a", "Downloads/talk-recording.m4a", 420_000_000),
            S.row("d_notes", "notes-export", "Downloads/notes-export", 96_000_000, days: 14),
          ], more: (214, 18 * gb + 700_000_000)),
      spare
        ? S.unasked("mail", "trash")
        : S.group(
          "mail", "trash",
          denied
            ? []
            : [
              S.row("m_1", "B3F2C1D0-6A1E", S.mail + "B3F2C1D0-6A1E", 6_100_000, days: 33),
              S.row("m_2", "4C55-9E0B-1F2A", S.mail + "4C55-9E0B-1F2A", 1_700_000, days: 70),
            ], denied: denied ? privacy : nil),
      spare
        ? S.unasked("screenshots", "trash")
        : S.group(
          "screenshots", "trash",
          closed
            ? []
            : [
              S.row(
                "s_1", "Снимок экрана 2026-12-01 в 10.14.22.png",
                "Desktop/Снимок экрана 2026-12-01 в 10.14.22.png", 141_000, days: 18)
            ], denied: closed ? ("Права доступа этой папки не дают её прочитать.", "other") : nil),
      access
        ? S.group(
          "trash", "empty",
          [
            S.row(
              trash, trashChanged ? "15" : "14", ".Trash", 12_040_000_000,
              held: trashHeld ? "Объект использует работающий процесс «Finder»." : nil, days: 1)
          ])
        : S.group("trash", "empty", [], denied: privacy),
    ]
    return groups.compactMap { $0 }.map { group in
      var group = group
      let rows = (group["rows"] as? [[String: Any]] ?? []).filter {
        !taken.contains($0["id"] as? String ?? "")
      }
      let gone = (group["rows"] as? [[String: Any]] ?? []).count - rows.count
      if gone > 0 {
        group["rows"] = rows
        group["bytes"] = rows.compactMap { $0["bytes"] as? Int64 }.reduce(0, +)
      }
      return group
    }
  }
  static let gb: Int64 = 1_000_000_000
  /// One row of the board by id.
  func row(_ id: String) -> (way: String, row: [String: Any])? {
    for group in board(quiet: false) {
      if let row = (group["rows"] as? [[String: Any]])?.first(where: { $0["id"] as? String == id }) {
        return (group["way"] as? String ?? "", row)
      }
    }
    return nil
  }
  /// Rows the next look no longer finds, as if something else removed them.
  func remove(_ ids: [String]) { taken.formUnion(ids) }
  /// Rows that come back, as a Trash that filled again.
  func bring(_ ids: [String]) { taken.subtract(ids) }
  /// The sweeps asked so far, and whether each was quiet.
  var looks: [Bool] { calls.filter { $0.first == "sweep" }.map { $0.contains("--quiet") } }

  func run(_ args: [String], input: Data?, line: (Data) -> Void) async throws -> Data {
    calls.append(args)
    func json(_ value: Any) throws -> Data { try JSONSerialization.data(withJSONObject: value) }
    switch args.first {
    case "sweep":
      if let failure { throw AppError(failure) }
      if hollow { return try json(["groups": [Any]()]) }
      let groups = board(quiet: args.contains("--quiet"))
      for (index, group) in groups.enumerated() {
        if index == hold {
          while paused { try await Task.sleep(for: .milliseconds(10)) }
        }
        line(try json(["group": group["id"]!, "bytes": group["bytes"]!]))
      }
      return try json(["groups": groups, "version": 1])
    case "sweep-apply":
      inputs.append(String(decoding: input ?? Data(), as: UTF8.self))
      while stalled { try await Task.sleep(for: .milliseconds(10)) }
      if let refusal {
        self.refusal = nil
        throw AppError(refusal)
      }
      return try receipt(input)
    default: throw AppError("Ядро не знает команду " + (args.first ?? ""))
    }
  }
  private func receipt(_ input: Data?) throws -> Data {
    struct Take: Decodable { let take: [String] }
    let take = try JSONDecoder().decode(Take.self, from: input ?? Data()).take
    var deleted: [[String: Any]] = []
    var moved: [[String: Any]] = []
    var emptied: Any = NSNull()
    var kept: [[String: Any]] = []
    var freed: Int64 = 0
    for id in take {
      if id.hasPrefix("x_trash"), id != trash {
        kept.append(["id": id, "path": Fixture.home + "/.Trash", "reason": Self.changed])
        continue
      }
      guard let (way, row) = row(id) else {
        let reason = "Этой строки больше нет в списке. Обновите его."
        kept.append(["id": id, "path": NSNull(), "reason": reason])
        continue
      }
      let path = row["path"] as? String ?? ""
      let place: Any = path.isEmpty ? NSNull() : path
      let bytes = row["bytes"] as? Int64 ?? 0
      if keepAll || self.kept[id] != nil {
        let reason = self.kept[id] ?? "Не удалось проверить, чем заняты файлы: lsof не ответил."
        kept.append(["id": id, "path": place, "reason": reason])
        continue
      }
      taken.insert(id)
      switch way {
      case "delete":
        deleted.append(["id": id, "path": place, "bytes": bytes])
        freed += bytes
      case "trash":
        moved.append([
          "source": path, "trash": Fixture.home + "/.Trash/" + (path as NSString).lastPathComponent,
        ])
      default:
        if trashPartly {
          emptied = ["count": 0, "bytes": 5_000_000_000]
          freed += 5_000_000_000
          let reason = "Не удалось удалить 3 шт., например «Отчёт.pages»: Operation not permitted."
          kept.append(["id": id, "path": path, "reason": reason])
        } else {
          emptied = ["count": Int(row["name"] as? String ?? "") ?? 0, "bytes": bytes]
          freed += bytes
        }
      }
    }
    if garble {
      garble = false
      return Data("thread panicked at lsof".utf8)
    }
    let gain: Any =
      switch gained {
      case .same: freed
      case .unknown: NSNull()
      case .bytes(let bytes): bytes
      }
    return try JSONSerialization.data(withJSONObject: [
      "deleted": deleted, "moved": moved, "emptied": emptied, "kept": kept, "freed": freed,
      "gained": gain, "took": take.count,
    ])
  }
}

extension Store {
  /// A store for the contracts: the engine they give, and for the quick clean a made-up home
  /// and made-up answers about this Mac. Anything else streamed goes to `streamer`, or fails
  /// as it does in a store without a bundled engine; lines come from `runner` once it answered,
  /// unless `liner` prints them. The quick look is off and has no model: a contract that needs
  /// it gives its own.
  @MainActor static func contract(
    storage: URL? = nil, terminalResources: TerminalResources? = nil,
    runner: @escaping ([String]) async throws -> Data, streamer: Engine.Stream? = nil,
    liner: Engine.Lines? = nil,
    sweep given: SweepStub? = nil, disk: @escaping () -> DiskSpace? = DiskSpace.measure,
    atRest: @escaping @MainActor () -> Bool = {
      NSApp.isActive && !NSApp.windows.contains { $0.attachedSheet != nil }
    }
  ) -> Store {
    let stub = given ?? SweepStub()
    let store = Store(
      load: false, storage: storage, terminalResources: terminalResources, runner: runner,
      streamer: { args, input, line in
        if args.first?.hasPrefix("sweep") == true {
          return try await stub.run(args, input: input, line: line)
        }
        guard let streamer else { throw AppError("В комплекте приложения отсутствует Rust-ядро.") }
        return try await streamer(args, input, line)
      }, liner: liner, world: stub.world, disk: disk, atRest: atRest)
    store.glance.enabled = { false }
    store.glance.ask = { _, _ in throw AppError("В проверке нет модели.") }
    return store
  }
}
