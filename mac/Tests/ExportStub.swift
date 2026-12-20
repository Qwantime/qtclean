import Foundation

/// The engine's export and its way back as the contracts need them, over the board's stub: the
/// records folder `record --probe` names, `vault export` with its five stages and its receipt,
/// `vault import --list` without a password and `vault import` with one. It records every call
/// and what it was fed, and writes only the project an import puts in place, when asked to.
@MainActor final class ExportStub {
  let trim = TrimStub()
  var calls: [[String]] = []
  var inputs: [String?] = []
  /// QtClean's folder for records and exports, as the settings name it.
  var folder: String
  /// The one password the stub's export files open with.
  var password = "correct horse 12"
  /// The project folder the export file says it was taken of.
  var root = TrimStub.root
  /// The next export or import is refused with these words.
  var refusal: String?
  /// Milliseconds between two lines of progress.
  var pace = 20
  /// A stop comes too late: the engine finishes all the same.
  var heedless = false
  /// The engine ends on a stop without a word, as when it is ended before it could say one.
  var silent = false
  /// What ends a stopped engine instead of its sentence: a crash's words, or the runtime's.
  var noise: Error?
  /// The import fails on its volume with these words, once the project is in place.
  var volumeFails: String?
  /// The import puts the project in place, as on a disk, before it reports the volumes.
  var places = false
  /// The next whole-project plan is refused with these words, once it was asked.
  var planRefusal: String?
  /// The plan for this `--keep` answers that many milliseconds late.
  var slow: (keep: String, milliseconds: Int)?
  /// What an export file says about itself, when a contract gives its own words.
  var told: [String: Any] = [:]
  /// The work folder a killed export left behind, which the next export removes first.
  var tidied: String { folder + "/Выгрузки/.qtclean-export-4242" }

  init(folder: String) { self.folder = folder }

  private func json(_ value: Any) throws -> Data { try JSONSerialization.data(withJSONObject: value) }
  private func value(_ args: [String], _ flag: String) -> String? {
    args.firstIndex(of: flag).map { args[$0 + 1] }
  }
  func run(_ args: [String]) async throws -> Data {
    switch (args.first, args.dropFirst().first) {
    case ("record", "--probe"):
      calls.append(args)
      inputs.append(nil)
      return try json(["found": false, "path": NSNull(), "version": NSNull(), "folder": folder])
    case ("vault", "import"):
      calls.append(args)
      inputs.append(nil)
      let file = value(args, "--file") ?? ""
      guard file.hasSuffix(".qtclean.tar") else {
        throw AppError(
          "\(file) — не файл выгрузки QtClean: он не начинается с описания export.json.")
      }
      return try json(manifest)
    case ("whole-plan", _):
      let data = try await trim.run(args)
      if let refused = planRefusal {
        planRefusal = nil
        throw AppError(refused)
      }
      if let slow, TrimStub.keep(args) == slow.keep {
        try await Task.sleep(for: .milliseconds(slow.milliseconds))
      }
      return data
    default:
      return try await trim.run(args)
    }
  }
  /// What an export file says about itself.
  var manifest: [String: Any] {
    told.merging(plain) { told, _ in told }
  }
  private var plain: [String: Any] {
    [
      "format": 1, "project": "harbor", "root": root, "taken_at": Fixture.now - 3600,
      "stamp": "1:2:3", "git": ["refs": NSNull(), "tree": NSNull()],
      "snapshots": [
        ["id": String(repeating: "a", count: 64), "kind": "folder", "name": "harbor"],
        ["id": String(repeating: "b", count: 64), "kind": "volume", "name": "harbor_pg"],
      ],
      "excluded": TrimStub.excluded.map { root + "/" + BoardText.place($0.0, root: TrimStub.root) },
      "bytes": 26_900_000_000, "tool": "qtclean 0.7.0", "restic": "0.19.1",
    ]
  }

  func stream(_ args: [String], _ input: Data?, _ line: @escaping (Data) -> Void) async throws
    -> Data
  {
    guard args.first == "vault" else { return try await trim.stream(args, input, line) }
    calls.append(args)
    inputs.append(input.map { String(decoding: $0, as: UTF8.self) })
    if let refusal {
      self.refusal = nil
      throw AppError(refusal)
    }
    /// One line of progress, then a pause, then what the stage leaves on the disk. A stop
    /// arrives as the task's cancellation; the engine then ends with its sentence, or silent.
    func progress(
      _ stage: String, _ item: String, _ percent: Double?, then: () throws -> Void = {}
    ) async throws {
      line(
        try json([
          "progress": stage, "item": item, "percent": percent ?? NSNull(),
          "bytes_done": Int((percent ?? 0.3) * 8_300_000_000),
          "total_bytes": percent == nil ? NSNull() : 8_300_000_000, "files_done": 12,
          "total_files": NSNull(),
        ]))
      // An engine that does not heed a stop keeps its own pace after one.
      if heedless {
        let pace = pace
        await Task.detached { try? await Task.sleep(for: .milliseconds(pace)) }.value
      } else {
        try? await Task.sleep(for: .milliseconds(pace))
      }
      try then()
      guard Task.isCancelled, !heedless else { return }
      if silent { throw AppError(Unpack.silent) }
      if let noise { throw noise }
      // The project is in place before its volumes are filled.
      if stage == "volume" {
        throw AppError(
          "Проект развёрнут в \(value(args, "--to") ?? ""), но том \(item) не заполнен: остановлено по вашей команде."
        )
      }
      throw AppError("Остановлено по вашей команде.")
    }
    switch args[1] {
    case "export":
      for (stage, item, percent) in [
        ("tidy", tidied, nil), ("init", "repository", nil), ("backup", "project", 0.25),
        ("backup", "project", 0.75),
        ("backup", "volume:harbor_pg", nil), ("prove", "snapshots", 0.5), ("pack", "file", 0.6),
        ("check", "file", 0.9),
      ] as [(String, String, Double?)] {
        try await progress(stage, item, percent)
      }
      let file = (value(args, "--to") ?? "") + "/harbor-2026-12-19.qtclean.tar"
      let volumes = zip(args, args.dropFirst()).filter { $0.0 == "--volume" }.map(\.1)
      return try json([
        "file": file, "note": (file as NSString).deletingPathExtension + ".md",
        "bytes": 9_410_000_000, "saved": 26_900_000_000, "sha256": TrimStub.digest,
        "snapshots": [["id": "a", "kind": "folder", "name": "harbor"]]
          + volumes.map { ["id": "b", "kind": "volume", "name": $0] },
        "stamp": "1:2:3", "took_seconds": 41.5,
        "warnings": ["Удалена рабочая папка прерванной выгрузки: \(tidied)."],
      ])
    case "import":
      guard input == Data((password + "\n").utf8) else {
        throw AppError("Пароль не подходит к этому файлу выгрузки.")
      }
      try await progress("unpack", "file", 0.5)
      // The project takes its place once restored, before the volumes are even looked for.
      try await progress("restore", "files", 0.7) {
        guard places, let to = value(args, "--to") else { return }
        try FileManager.default.createDirectory(atPath: to, withIntermediateDirectories: true)
        try Data("# harbor\n".utf8).write(to: URL(fileURLWithPath: to + "/README.md"))
      }
      let targets = zip(args, args.dropFirst()).filter { $0.0 == "--volume" }.map(\.1)
      for target in targets {
        let name = String(target.split(separator: "=").last ?? "")
        try await progress("volume", name, nil) {
          if let fails = volumeFails { throw AppError(fails) }
        }
      }
      return try json([
        "restored": value(args, "--to") ?? "", "files": 1204, "bytes": 8_300_000_000,
        "volumes": targets.map { String($0.split(separator: "=").last ?? "") },
        "warnings": [String](),
      ])
    default:
      throw AppError("Ядро не знает команду архива " + args[1])
    }
  }
  /// A store whose engine is this stub, with the fixture's inventory.
  func store(_ folder: URL) -> Store {
    let store = Store.contract(
      storage: folder, runner: { try await self.run($0) },
      streamer: { try await self.stream($0, $1, $2) }, disk: { Fixture.disk }, atRest: { false })
    store.report = Fixture.report
    return store
  }
  /// The last call of an archive or records command, with what it was fed.
  func last(_ verb: String) -> (args: [String], input: String?) {
    guard let at = calls.lastIndex(where: { $0.dropFirst().first == verb }) else { return ([], nil) }
    return (calls[at], inputs[at])
  }
}
