import AppKit
import SwiftUI

extension NativeContracts {
  /// The real engine lists a disposable project folder. One part the owner picked moves to the
  /// Finder Trash and comes back. Protected data keeps its lock until its own unlock.
  @MainActor static func testOwnerFolder(shot: URL) async throws {
    let fm = FileManager.default
    let base = URL(fileURLWithPath: fm.currentDirectoryPath)
      .appendingPathComponent("build", isDirectory: true)
      .appendingPathComponent("qtclean-owner-" + UUID().uuidString, isDirectory: true)
    try fm.createDirectory(at: base, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: base) }
    let project = base.resolvingSymlinksInPath().appendingPathComponent("Demo")
    let support = base.appendingPathComponent("QtClean")
    let runtime = project.appendingPathComponent(".runtime")
    let cache = runtime.appendingPathComponent("preview-cache")
    let backups = runtime.appendingPathComponent("local-backups")
    for folder in [cache, backups, support, project.appendingPathComponent("src")] {
      try fm.createDirectory(at: folder, withIntermediateDirectories: true)
    }
    let original = Data(repeating: 7, count: 256 * 1024)
    try original.write(to: cache.appendingPathComponent("blob.bin"))
    try Data("dump".utf8).write(to: backups.appendingPathComponent("db.sql"))
    try Data("{}".utf8).write(to: project.appendingPathComponent("package.json"))
    try Data("export {}".utf8).write(to: project.appendingPathComponent("src/index.js"))
    try Data(".runtime/\n".utf8).write(to: project.appendingPathComponent(".gitignore"))
    let git = URL(fileURLWithPath: "/usr/bin/git")
    for args in [
      ["init", "-q"], ["add", "."],
      ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "base"],
    ] { _ = try await Engine.run(args, using: git, directory: project) }
    let binary = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent(
      "target/release/qtclean")
    let scanArgs = ["scan", "--root", project.path, "--workspace-only", "--no-docker"]
    try await Engine.run(scanArgs, using: binary).write(
      to: support.appendingPathComponent("last.json"))
    let store = Store(
      load: false, storage: support,
      runner: { args in
        if args.first == "scan" {
          let fresh = try await Engine.run(scanArgs, using: binary)
          try fresh.write(to: support.appendingPathComponent("last.json"))
          return fresh
        }
        // Every path in every command of this test belongs to the fixture.
        guard args.filter({ $0.hasPrefix("/") }).allSatisfy({ $0.hasPrefix(base.path) }) else {
          throw AppError("Команда вышла за границы тестового проекта")
        }
        return try await Engine.run(args, using: binary)
      })
    store.report = try Report.parse(
      Data(contentsOf: support.appendingPathComponent("last.json")))
    guard let root = store.index.projects.first(where: { $0.path == project.path }),
      let folder = store.index.items.values.first(where: { $0.path == runtime.path })
    else { throw AppError("Тестовая папка не попала в отчёт") }

    await store.loadOwnerOptions(Array(store.index.items.values))
    let listing = try await store.loadFolder(runtime.path)
    guard listing.entries.map(\.name) == ["preview-cache", "local-backups"],
      let part = listing.entries.first, part.bytes >= 256 * 1024,
      let pick = Pick(
        parent: folder, path: part.path, name: part.name, bytes: part.bytes, option: part.option),
      let locked = store.ownerOptions[backups.path], locked.locked, locked.token == nil,
      store.ownerOptions[runtime.path]?.locked == true
    else { throw AppError(store.message ?? "Состав тестовой папки не совпал с ожидаемым") }
    let source = try await store.loadFolder(project.path).entries.first { $0.name == "src" }
    guard let source, source.token == nil, source.reason?.contains("Git") == true else {
      throw AppError("Исходный код должен оставаться недоступным для переноса")
    }

    try await render(
      Inventory(
        store: store, destination: .project(root.id), tab: .links, unfolded: [runtime.path]),
      to: shot, appearance: .darkAqua, size: NSSize(width: 1120, height: 700))
    // The project page opens its board, whose survey runs Git in the project. The unlock waits
    // for it, so that the only Git the engine meets there is not one of its own calls.
    for _ in 0..<3000 {
      let desk = store.board.desks[root.id]
      if desk?.reading == false { break }
      try await Task.sleep(for: .milliseconds(10))
    }

    store.unlock(backups.path)
    while store.busy != nil { try await Task.sleep(for: .milliseconds(20)) }
    guard let lifted = store.ownerOptions[backups.path], lifted.locked, lifted.token != nil else {
      // The engine's own reason, if it gave one, says why the lock stayed.
      throw AppError(
        store.issue ?? store.ownerOptions[backups.path]?.reason ?? "Замок с тестовой папки не снят"
      )
    }

    store.toggle(pick)
    store.confirmSelection()
    while store.busy != nil { try await Task.sleep(for: .milliseconds(20)) }
    guard let moved = store.receipt?.moved.first, moved.source == cache.path,
      let trash = moved.trash, !fm.fileExists(atPath: cache.path),
      fm.fileExists(atPath: backups.appendingPathComponent("db.sql").path)
    else { throw AppError(store.issue ?? "Нет квитанции о переносе тестовой папки") }
    try fm.moveItem(at: URL(fileURLWithPath: trash), to: cache)
    guard try Data(contentsOf: cache.appendingPathComponent("blob.bin")) == original else {
      throw AppError("Тестовая папка не восстановлена из Корзины")
    }
    print(
      "The real engine listed a disposable folder, moved one chosen part to Finder Trash and it was restored. Tracked source stayed unavailable and protected data kept its lock until unlocked."
    )
  }
}
