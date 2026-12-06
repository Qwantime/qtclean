import AppKit
import SwiftUI

/// The engine's file search as the contracts need it: fixed answers, and a record of every
/// command it was given.
@MainActor final class FileStub {
  var calls: [[String]] = []
  static let home = NSHomeDirectory()
  static func path(_ name: String) -> String { home + "/Work/media/" + name }
  private let day = Date().timeIntervalSince1970 - 86400

  func run(_ args: [String]) throws -> Data {
    calls.append(args)
    switch args.first {
    case "large":
      let files: [[String: Any]] = [
        ["path": Self.path("season-2.mkv"), "bytes": 9_880_000_000, "modified": day, "kind": "video"],
        ["path": Self.path("course.zip"), "bytes": 3_270_000_000, "modified": day - 9e6, "kind": "archive"],
        ["path": Self.path("held-render.mov"), "bytes": 2_600_000_000, "modified": day, "kind": "video"],
        ["path": Self.path("qwen.gguf"), "bytes": 2_400_000_000, "modified": day - 4e6, "kind": "model"],
        ["path": Self.path("dump.bin"), "bytes": 610_000_000, "kind": "other"],
      ]
      let total = files.compactMap { $0["bytes"] as? Int64 ?? ($0["bytes"] as? Int).map(Int64.init) }
      return try JSONSerialization.data(withJSONObject: [
        "files": files, "total": total.reduce(0, +), "count": files.count, "limited": false,
      ])
    case "duplicates":
      return try JSONSerialization.data(withJSONObject: [
        "groups": [
          [
            "bytes": 300_000_000, "wasted": 300_000_000,
            "files": [
              ["path": Self.path("a/talk.mp4"), "modified": day - 100, "shared": false],
              ["path": Self.path("b/talk.mp4"), "modified": day - 900, "shared": false],
              ["path": Self.path("c/talk.mp4"), "modified": day, "shared": true],
            ],
          ],
          [
            "bytes": 50_000_000, "wasted": 50_000_000,
            "files": [
              ["path": Self.path("x/photos.zip"), "modified": day - 50, "shared": false],
              ["path": Self.path("y/photos.zip"), "modified": day - 20, "shared": false],
            ],
          ],
        ],
        "wasted": 350_000_000, "limited": false,
      ])
    case "file-preview":
      let paths = zip(args, args.dropFirst()).filter { $0.0 == "--path" }.map(\.1)
      return try JSONSerialization.data(
        withJSONObject: paths.map { path -> [String: Any] in
          path.contains("held")
            ? ["path": path, "token": NSNull(), "reason": "Файл открыт работающим процессом."]
            : ["path": path, "token": "t-" + (path as NSString).lastPathComponent, "reason": NSNull()]
        })
    case "recycle-file":
      let path = args[args.firstIndex(of: "--path")! + 1]
      let trash = Self.home + "/.Trash/" + (path as NSString).lastPathComponent
      return try JSONSerialization.data(withJSONObject: [
        "moved": [["source": path, "trash": trash]], "stopped": NSNull(),
      ])
    case "owner-preview":
      // The overview asks about the caches it could free. None in this fixture.
      return Data("[]".utf8)
    default:
      // The rest of the window may ask about the archive or the agent's ledger: nothing there.
      throw AppError("Ядро не знает команду " + (args.first ?? ""))
    }
  }
}

extension NativeContracts {
  /// The owner's own files through a stubbed engine: kinds and totals, a refused file stays
  /// unchosen, a duplicate keeps its oldest copy, every removal of a copy names the copy that
  /// stays, a group never loses its last file, and each move lands in the journal.
  @MainActor static func testFiles(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = FileStub()
    let store = Store(
      load: false, storage: temp, terminalResources: nil, runner: { try engine.run($0) },
      disk: { DiskSpace(free: 138_420_000_000, total: 994_660_000_000) }, atRest: { false })
    store.report = Fixture.report
    let hunt = store.files
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let large = NSSize(width: 1160, height: 740)
    let small = NSSize(width: 730, height: 490)
    func settled() async throws {
      for _ in 0..<400 where store.busy != nil { try await Task.sleep(for: .milliseconds(10)) }
    }

    try await render(
      Inventory(store: store, destination: .large), to: shot("files-large-empty"),
      appearance: .darkAqua, size: large)
    // The search goes through the folders of the inventory, from the size the owner chose.
    await hunt.search(.large, roots: store.fileRoots)
    guard let asked = engine.calls.last, asked.prefix(5) == ["large", "--limit", "500", "--min-mb", "50"],
      asked.contains("--root"), let found = hunt.large, found.count == 5
    else { throw AppError("Поиск крупных файлов передан ядру не так: \(engine.calls)") }
    let kinds = LargeFilesPage.kinds(found.files)
    guard kinds.map(\.kind) == ["video", "archive", "model", "other"], kinds[0].count == 2,
      kinds[0].bytes == 12_480_000_000
    else { throw AppError("Виды файлов сгруппированы не так: \(kinds)") }

    // A file the engine refuses keeps its reason and is never chosen.
    let film = FileStub.path("season-2.mkv")
    let held = FileStub.path("held-render.mov")
    await hunt.toggle(film)
    await hunt.toggle(held)
    guard hunt.chosen[film] == "t-season-2.mkv", hunt.chosen[held] == nil,
      hunt.refused[held] == "Файл открыт работающим процессом.", hunt.moves(.large).count == 1
    else { throw AppError("Выбор файла проверен ядром не так") }
    for (name, size) in [("files-large", large), ("files-large-narrow", small)] {
      try await render(
        Inventory(store: store, destination: .large), to: shot(name), appearance: .darkAqua,
        size: size)
    }
    store.recycleFiles(.large)
    try await settled()
    guard
      engine.calls.last == ["recycle-file", "--path", film, "--confirm", "t-season-2.mkv"],
      store.history.last?.id == film, store.receipt?.moved.last?.source == film,
      hunt.large?.files.contains(where: { $0.path == film }) == false,
      hunt.large?.count == 4, store.message?.hasPrefix("В Корзине: 1 файл") == true
    else { throw AppError("Перенос крупного файла прошёл не так: \(store.message ?? "")") }

    // Duplicates: the oldest copy stays, and the extras leave the copies that share blocks.
    await hunt.search(.copies, roots: store.fileRoots)
    guard let groups = hunt.copies?.groups, groups.count == 2,
      hunt.kept[groups[0].id] == FileStub.path("b/talk.mp4"),
      hunt.kept[groups[1].id] == FileStub.path("x/photos.zip")
    else { throw AppError("Остающаяся копия выбрана не так") }
    await hunt.chooseExtras()
    let chosen = Set(hunt.choices(.copies))
    guard chosen == [FileStub.path("a/talk.mp4"), FileStub.path("y/photos.zip")] else {
      throw AppError("Лишние копии выбраны не так: \(chosen)")
    }
    // The copy that stays cannot be chosen: a group keeps at least one file.
    await hunt.toggle(FileStub.path("b/talk.mp4"))
    precondition(hunt.chosen[FileStub.path("b/talk.mp4")] == nil)
    // Keeping a chosen copy drops it from the choice.
    hunt.keep(FileStub.path("a/talk.mp4"), in: groups[0])
    await hunt.toggle(FileStub.path("b/talk.mp4"))
    guard hunt.chosen[FileStub.path("a/talk.mp4")] == nil,
      hunt.chosen[FileStub.path("b/talk.mp4")] != nil
    else { throw AppError("Смена остающейся копии не сняла её выбор") }
    for (name, size) in [("files-copies", large), ("files-copies-narrow", small)] {
      try await render(
        Inventory(store: store, destination: .copies), to: shot(name), appearance: .darkAqua,
        size: size)
    }
    let before = engine.calls.count
    store.recycleFiles(.copies)
    try await settled()
    let moves = engine.calls.dropFirst(before).filter { $0.first == "recycle-file" }
    guard
      moves.map({ $0.suffix(2) }) == [
        ["--copy-of", FileStub.path("a/talk.mp4")], ["--copy-of", FileStub.path("x/photos.zip")],
      ],
      hunt.copies?.groups.count == 1, hunt.copies?.groups[0].files.count == 2,
      hunt.kept[groups[0].id] == FileStub.path("a/talk.mp4"), hunt.kept[groups[1].id] == nil
    else { throw AppError("Перенос копий прошёл не так: \(Array(moves))") }
    try await render(
      Inventory(store: store, destination: .home), to: shot("home-files-steps"),
      appearance: .darkAqua, size: large)
    print(
      "Large files grouped by kind, a refused file stayed unchosen, every copy left with the copy that stays named, and each move reached the journal."
    )
  }
}
