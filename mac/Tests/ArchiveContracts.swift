import AppKit
import SwiftUI

/// The engine's archive as the contracts need it: it answers from memory, records what it
/// was asked and what it was fed, and reports progress the way the engine does.
@MainActor final class VaultStub {
  var configured = false
  var restic = true
  var snapshots: [[String: Any]] = []
  var calls: [[String]] = []
  var inputs: [String?] = []
  /// The next operation is refused with these words.
  var refusal: String?
  /// Milliseconds between two lines of progress.
  var pace = 30
  private var counter = 0

  static let repo = NSHomeDirectory() + "/Backups/QtClean"
  private func json(_ value: Any) throws -> Data { try JSONSerialization.data(withJSONObject: value) }
  private func orNull(_ value: Any?) -> Any { value ?? NSNull() }
  private func value(_ args: [String], _ flag: String) -> String? {
    args.firstIndex(of: flag).map { args[$0 + 1] }
  }
  private func values(_ args: [String], _ flag: String) -> [String] {
    zip(args, args.dropFirst()).filter { $0.0 == flag }.map(\.1)
  }
  func add(project: String, volume: String? = nil, label: String? = nil, age: Double, bytes: Int)
    -> [String: Any]
  {
    counter += 1
    let id = String(format: "%08x", counter * 0x1b0e75d) + String(repeating: "0", count: 56)
    let time = ISO8601DateFormatter().string(from: Date(timeIntervalSinceNow: -age))
      .replacingOccurrences(of: "Z", with: ".834536+00:00")
    let row: [String: Any] = [
      "id": id, "short_id": String(id.prefix(8)), "time": time,
      "kind": volume == nil ? "project" : "volume", "project": project,
      "volume": orNull(volume), "label": orNull(label),
      "paths": [volume.map { "/docker-volumes/\($0).tar" } ?? Fixture.home + "/Work/" + project],
      "tags": ["qtclean"], "files": 1200, "bytes": bytes, "added_bytes": bytes / 3,
      "stored_bytes": bytes / 5,
    ]
    snapshots.append(row)
    return row
  }
  /// The status and the list of snapshots, which the app asks through its plain runner.
  func read(_ args: [String]) throws -> Data {
    if args[1] == "status" {
      let held = snapshots.compactMap { $0["bytes"] as? Int }.reduce(0, +)
      return try json([
        "restic": ["found": restic, "path": "/opt/homebrew/bin/restic", "version": "0.19.1"],
        "configured": configured, "repo": orNull(configured ? Self.repo : nil),
        "password": orNull(configured ? "keychain" : nil),
        "compression": orNull(configured ? "auto" : nil), "reachable": configured && restic,
        "problem": orNull(restic ? nil : "Установите restic: brew install restic"),
        "snapshots": orNull(configured ? snapshots.count : nil),
        "last_snapshot": orNull(snapshots.compactMap { $0["time"] as? String }.max()),
        "stored_bytes": held / 5, "unique_bytes": held / 3, "logical_bytes": held,
      ])
    }
    guard args[1] == "snapshots" else { throw AppError("Неизвестная команда архива") }
    return try json(snapshots)
  }
  func run(_ args: [String], input: Data?, line: @escaping (Data) -> Void) async throws -> Data {
    calls.append(args)
    inputs.append(input.map { String(decoding: $0, as: UTF8.self) })
    if let refusal {
      self.refusal = nil
      throw AppError(refusal)
    }
    func progress(_ stage: String, _ item: String, _ percent: Double?) async throws {
      line(
        try json([
          "progress": stage, "item": item, "percent": orNull(percent),
          "bytes_done": Int((percent ?? 0.4) * 480_000_000),
          "total_bytes": orNull(percent == nil ? nil : 480_000_000), "files_done": 3,
          "total_files": 9,
        ]))
      try await Task.sleep(for: .milliseconds(pace))
    }
    switch args[1] {
    case "setup":
      configured = true
      return try json([
        "repo": value(args, "--repo") ?? "", "password": value(args, "--password") ?? "",
        "compression": value(args, "--compression") ?? "", "created": true,
      ])
    case "backup":
      let project = ((value(args, "--project") ?? "") as NSString).lastPathComponent
      try await progress("backup", "project", 0.25)
      try await progress("backup", "project", 0.75)
      var saved = [add(project: project, label: value(args, "--label"), age: 0, bytes: 480_000_000)]
      for volume in values(args, "--volume") {
        try await progress("backup", "volume:" + volume, nil)
        saved.append(add(project: project, volume: volume, age: 0, bytes: 90_000_000))
      }
      return try json([
        "project": project, "root": value(args, "--project") ?? "", "snapshots": saved,
        "files": 9, "bytes": 570_000_000, "added_bytes": 360_000_000,
        "stored_bytes": 120_000_000, "helper_image": NSNull(), "warnings": [String](),
        "duration_seconds": 1.6,
      ])
    case "restore":
      try await progress("restore", "files", 0.5)
      return try json([
        "snapshot": value(args, "--snapshot") ?? "", "short_id": "", "kind": "project",
        "target": value(args, "--target") ?? Fixture.home + "/Work/harbor",
        "volume": orNull(value(args, "--volume")), "entries": 11, "bytes": 480_000_000,
        "verified": !args.contains("--volume"), "created": false,
        "replaced": args.contains("--replace"), "helper_image": NSNull(), "duration_seconds": 1.7,
      ])
    case "forget":
      snapshots.removeAll { $0["id"] as? String == value(args, "--snapshot") }
      return try json([
        "snapshot": value(args, "--snapshot") ?? "", "short_id": "", "freed_bytes": 96_000_000,
        "duration_seconds": 2.1,
      ])
    case "verify":
      return try json([
        "checked": "structure", "errors": 0, "duration_seconds": 1.8,
        "snapshot": orNull(
          args.contains("--snapshot")
            ? ["id": "", "short_id": "", "time": "", "files": 9, "bytes": 480_000_000] : nil),
      ])
    default: throw AppError("Неизвестная команда архива")
    }
  }
}

extension NativeContracts {
  /// The archive through a stubbed engine: the page follows the status, setup hands over the
  /// password as input only, a backup names its excludes and volumes and shows its progress,
  /// and a refusal reaches the owner word for word.
  @MainActor static func testArchive(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = Fixture.Engine()
    let vault = engine.vault
    let store = Fixture.store(engine, folder: temp)
    let archive = store.archive
    store.report = Fixture.report
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let large = NSSize(width: 1160, height: 740)
    let small = NSSize(width: 730, height: 490)
    let sheet = NSSize(width: 560, height: 520)
    func settled() async throws {
      for _ in 0..<400 where archive.job != nil { try await Task.sleep(for: .milliseconds(10)) }
      for _ in 0..<100 where archive.loading { try await Task.sleep(for: .milliseconds(10)) }
    }
    func flags(_ flag: String) -> [String] {
      let last = vault.calls.last ?? []
      return zip(last, last.dropFirst()).filter { $0.0 == flag }.map(\.1)
    }

    // Not set up: the page says what the archive is for, and the overview offers the step.
    await archive.load()
    precondition(archive.status?.configured == false && !archive.usable)
    try await render(
      Inventory(store: store, destination: .archive), to: shot("archive-empty"),
      appearance: .darkAqua, size: large)
    try await render(
      Inventory(store: store, destination: .archive), to: shot("archive-empty-narrow"),
      appearance: .darkAqua, size: small)
    try await render(
      Inventory(store: store), to: shot("home-archive-step"), appearance: .darkAqua, size: large)
    try await render(
      ArchiveSetupSheet(archive: archive), to: shot("sheet-archive-setup"), appearance: .darkAqua,
      size: sheet)
    vault.restic = false
    await archive.load(again: true)
    precondition(archive.status?.problem == "Установите restic: brew install restic")
    try await render(
      Inventory(store: store, destination: .archive), to: shot("archive-no-restic"),
      appearance: .darkAqua, size: large)
    vault.restic = true
    await archive.load(again: true)

    // Setup: the standard folder, a password of twelve characters typed twice. The password
    // reaches the engine as one line of input and is no argument.
    let draft = ArchiveDraft(archive.status)
    precondition(draft.repo == VaultStub.repo && draft.protected && !draft.ready)
    draft.password = "short"
    draft.again = "short"
    precondition(!draft.ready && draft.hint?.contains("12") == true)
    draft.password = "correct horse 12"
    draft.again = "correct horse 13"
    precondition(!draft.ready && draft.hint == "Пароли не совпадают.")
    draft.again = draft.password
    vault.refusal = "Папка /Volumes/Disk не пуста и не хранилище restic. Выберите новую или пустую папку."
    guard draft.ready, await draft.save(to: archive) == false,
      draft.problem
        == "Папка /Volumes/Disk не пуста и не хранилище restic. Выберите новую или пустую папку.",
      !archive.configured
    else { throw AppError("Отказ настройки архива не показан как есть") }
    guard await draft.save(to: archive), let setup = vault.calls.last(where: { $0[1] == "setup" }),
      setup == [
        "vault", "setup", "--config", temp.path, "--repo", VaultStub.repo, "--password",
        "keychain", "--compression", "auto",
      ], vault.inputs[vault.calls.lastIndex(of: setup)!] == "correct horse 12\n",
      archive.configured, archive.usable, draft.password.isEmpty
    else { throw AppError("Настройка архива передана ядру не так: \(vault.calls)") }
    draft.protected = false
    draft.compression = "max"
    guard await draft.save(to: archive), let open = vault.calls.last(where: { $0[1] == "setup" }),
      open.suffix(4) == ["--password", "none", "--compression", "max"],
      vault.inputs[vault.calls.lastIndex(of: open)!] == nil
    else { throw AppError("Архив без пароля настроен не так") }

    // A backup leaves out the dependency and build folders the report lists, takes the
    // project's Docker volumes and shows the engine's progress while it runs.
    let crm = store.index.projects.first { $0.id == "harbor" }!
    let excludes = store.archiveExcludes(crm).compactMap(\.path)
    let volumes = store.archiveVolumes(crm).map(\.title)
    precondition(
      excludes == ["target", "web/.next", "web/node_modules"].map { crm.path + "/" + $0 }
        && volumes == ["harbor_pg"], "Состав снимка прочитан из отчёта не так")
    try await render(
      BackupSheet(store: store, archive: archive, project: crm), to: shot("sheet-archive-backup"),
      appearance: .darkAqua, size: sheet)
    vault.pace = 700
    archive.backup(crm, excludes: excludes, volumes: volumes, label: "  перед чисткой ")
    for _ in 0..<200 where archive.job?.step == nil { try await Task.sleep(for: .milliseconds(10)) }
    guard let step = archive.job?.step, step.item == "project", step.percent == 0.25,
      step.totalBytes == 480_000_000
    else { throw AppError("Ход архивации не дошёл до интерфейса") }
    try await render(
      Inventory(store: store, destination: .archive), to: shot("archive-running"),
      appearance: .darkAqua, size: large)
    vault.pace = 30
    try await settled()
    guard flags("--project") == [crm.path], flags("--exclude") == excludes,
      flags("--volume") == volumes, flags("--label") == ["перед чисткой"],
      let saved = archive.outcome, !saved.failed, saved.title.hasPrefix("Снимки "),
      saved.lines.first?.contains(Wording.size(570_000_000)) == true, archive.snapshots.count == 2
    else { throw AppError("Архивация передана ядру не так: \(vault.calls.last ?? [])") }

    // The page: snapshots under their project, newest first, and the two sizes.
    _ = vault.add(project: "atlas", label: "до переезда", age: 9 * 86400, bytes: 4_200_000_000)
    _ = vault.add(project: "harbor", age: 30 * 86400, bytes: 39_000_000_000)
    await archive.load(again: true)
    let groups = ArchivePage.groups(archive.snapshots)
    guard groups.map(\.name) == ["harbor", "atlas"], groups[0].rows.count == 3,
      groups[0].rows.last?.bytes == 39_000_000_000, archive.status?.snapshots == 4,
      Home.archiveLine(archive.status!).hasPrefix("Архив: последний снимок ")
    else { throw AppError("Снимки сгруппированы не так") }
    archive.outcome = nil
    for (name, size) in [("archive", large), ("archive-narrow", small)] {
      try await render(
        Inventory(store: store, destination: .archive), to: shot(name), appearance: .darkAqua,
        size: size)
    }
    try await render(
      Inventory(store: store), to: shot("home-archive-line"), appearance: .darkAqua, size: large)
    try await render(
      SettingsView(store: store, tab: .archive), to: shot("settings-archive-configured"),
      appearance: .darkAqua, size: NSSize(width: 640, height: 520))

    // Restore: to the original place only when that is gone or empty, to a folder, or into a
    // named volume.
    let old = groups[1].rows[0]
    precondition(
      RestoreSheet.free(temp.appendingPathComponent("gone").path)
        && !RestoreSheet.free(NSHomeDirectory()) && !RestoreSheet.free(nil))
    try await render(
      RestoreSheet(archive: archive, snapshot: old), to: shot("sheet-archive-restore"),
      appearance: .darkAqua, size: NSSize(width: 560, height: 380))
    for (place, tail) in [
      (VaultPlace.original, ["--original"]), (.folder("/Volumes/Disk/atlas"), ["--target", "/Volumes/Disk/atlas"]),
      (.volume("atlas_pg", replace: true), ["--volume", "atlas_pg", "--replace"]),
    ] {
      archive.restore(old, to: place)
      try await settled()
      guard let asked = vault.calls.last(where: { $0[1] == "restore" }),
        asked == ["vault", "restore", "--config", temp.path, "--snapshot", old.id] + tail,
        archive.outcome?.failed == false
      else { throw AppError("Разворот передан ядру не так: \(vault.calls)") }
    }

    // Verify and forget name the snapshot by its full id. The confirmation says what goes.
    archive.verify(old)
    try await settled()
    precondition(
      vault.calls.last { $0[1] == "verify" }?.suffix(2) == ["--snapshot", old.id]
        && archive.outcome?.title == "Снимок \(old.shortId) цел")
    archive.verify()
    try await settled()
    precondition(vault.calls.last { $0[1] == "verify" } == ["vault", "verify", "--config", temp.path])
    let loss = ArchivePage.loss(old)
    precondition(
      loss.contains("проект atlas") && loss.contains(old.date!.stamp)
        && loss.contains(Wording.size(4_200_000_000)) && loss.contains("вернуть его нельзя"))
    archive.forget(old)
    try await settled()
    guard vault.calls.last(where: { $0[1] == "forget" })?.suffix(2) == ["--snapshot", old.id],
      !archive.snapshots.contains(old), archive.outcome?.lines.first?.contains(
        Wording.size(96_000_000)) == true
    else { throw AppError("Удаление снимка передано ядру не так") }

    // The engine's refusal is shown as it is, and a long run can be stopped.
    vault.refusal = "Хранилище занято другой операцией restic. Дождитесь её окончания и повторите."
    archive.verify()
    try await settled()
    precondition(
      archive.outcome
        == .init(
          failed: true,
          title: "Хранилище занято другой операцией restic. Дождитесь её окончания и повторите."),
      "Отказ ядра изменён по дороге")
    vault.pace = 5000
    archive.backup(crm, excludes: [], volumes: [], label: "")
    for _ in 0..<100 where archive.job?.step == nil { try await Task.sleep(for: .milliseconds(10)) }
    precondition(vault.calls.last { $0[1] == "backup" }?.contains("--label") == false)
    archive.cancel()
    try await settled()
    precondition(archive.outcome?.title == "Архивация остановлена." && archive.job == nil)
    vault.pace = 30
    try await testEngineStream()
    print(
      "The archive page followed the status; setup fed the password as input; a backup named its excludes and volumes and showed progress; refusals arrived word for word."
    )
  }

  /// The real engine through the streaming runner: stdout is the answer, a refusal on stderr
  /// is the error, and input reaches the engine.
  @MainActor static func testEngineStream() async throws {
    let fm = FileManager.default
    let binary = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent(
      "target/release/qtclean")
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try fm.createDirectory(at: temp, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: temp) }
    let config = ["--config", temp.appendingPathComponent("app").path]
    let status = try JSONDecoder.wire.decode(
      VaultStatus.self,
      from: try await Engine.stream(["vault", "status"] + config, using: binary, input: nil) { _ in })
    precondition(!status.configured && !status.reachable)
    // A password shorter than the engine allows is refused before any keychain is touched,
    // which proves that the line of input arrived.
    let repo = temp.appendingPathComponent("repo").path
    do {
      _ = try await Engine.stream(
        ["vault", "setup"] + config + ["--repo", repo, "--password", "keychain"], using: binary,
        input: Data("short\n".utf8)
      ) { _ in }
      throw AppError("Короткий пароль принят")
    } catch {
      let said = error.localizedDescription
      guard said.contains("12") || said.contains("restic") else {
        throw AppError("Ядро не получило строку ввода: " + said)
      }
    }
    guard status.restic.found else { return }
    _ = try await Engine.stream(
      ["vault", "setup"] + config + ["--repo", repo, "--password", "none"], using: binary,
      input: nil
    ) { _ in }
    let project = temp.appendingPathComponent("demo")
    try fm.createDirectory(at: project, withIntermediateDirectories: true)
    try Data(repeating: 3, count: 4096).write(to: project.appendingPathComponent("a.bin"))
    let saved = try JSONDecoder.wire.decode(
      VaultBackup.self,
      from: try await Engine.stream(
        ["vault", "backup"] + config + ["--project", project.path], using: binary, input: nil
      ) { line in
        precondition((try? JSONDecoder.wire.decode(VaultStep.self, from: line)) != nil)
      })
    precondition(saved.snapshots.count == 1 && saved.files == 1)
    do {
      _ = try await Engine.stream(
        ["vault", "backup"] + config + ["--project", project.path, "--exclude", "../other"],
        using: binary, input: nil
      ) { _ in }
      throw AppError("Исключение вне проекта принято")
    } catch {
      guard error.localizedDescription.contains("вне папки проекта") else {
        throw AppError("Отказ ядра потерян: " + error.localizedDescription)
      }
    }
  }
}
