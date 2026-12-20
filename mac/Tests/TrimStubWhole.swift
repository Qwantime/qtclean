import Foundation

/// The whole-project plan of `harbor` as the engine lays it out for each choice of what stands
/// in for the project: `archive`, `none` or `export:<file>`.
extension TrimStub {
  /// The SHA-256 the note beside every export of the stub records.
  static let digest = "4c1f0a9be27d5e83" + "b61a0f2c9d47e813" + "5ab09c6e2f7d41b8" + "a3c5e9076d2f1b4e"
  /// What a build brings back: left out of a snapshot and of an export that stands in for it.
  static let excluded: [(String, Int64)] = [
    (root + "/target", 28_400_000_000), (root + "/web/node_modules", 6_400_000_000),
    (root + "/web/.next", 3_100_000_000),
  ]

  /// Under `archive` a snapshot, the Docker volume, a clean checkout, a session log and the
  /// folder; under `none` the volume stays; under an export the file is read first, and a file
  /// of another project or a project changed since blocks. It names no `frees`, and has
  /// `cautions` and `checked` only when given.
  func wholePlan(_ token: String, keep: String = "archive") -> [String: Any] {
    func step(
      _ kind: String, _ name: String?, _ path: String?, _ bytes: Int64?, _ effect: String,
      trash: Bool = false, lifts: Bool = false
    ) -> [String: Any] {
      [
        "kind": kind, "name": name ?? NSNull(), "path": path ?? NSNull(),
        "bytes": bytes ?? NSNull(), "effect": effect, "trash": trash, "lifts": lifts,
      ]
    }
    let file = keep.hasPrefix("export:") ? String(keep.dropFirst("export:".count)) : nil
    let saving = keep == "archive"
    var steps: [[String: Any]] = []
    var stays: [[String: Any]] = []
    var blockers: [[String: Any]] = []
    if saving {
      steps.append(
        step(
          "snapshot", nil, VaultStub.repo, nil,
          "Снимок папки проекта и тома harbor_pg в архив, проверка всех данных."))
      if !archiveSet {
        blockers.append([
          "reason": "Архив не настроен: снимок проекта некуда сохранить.",
          "lift":
            "Настройте хранилище архива в QtClean или выберите в приложении другой способ сохранить проект, затем запросите план заново.",
        ])
      }
    }
    if let file {
      steps.append(
        step(
          "export", nil, file, nil,
          "Заменяет снимок. До первого удаления файл читается целиком и сверяется с SHA-256 из заметки рядом с ним."
        ))
      if Archive.name(file).hasPrefix("atlas") {
        blockers.append([
          "reason": "Выгрузка \(file) сделана из другой папки: \(Self.home)/Work/atlas.",
          "lift":
            "Выберите файл выгрузки этого проекта или другой способ сохранить его, затем запросите план заново.",
        ])
      } else if exportStale {
        blockers.append([
          "reason": "Проект изменился после выгрузки: notes.md изменён позже неё.",
          "lift": "Выгрузите его заново, затем запросите план заново.",
        ])
      }
      if volumeChanged {
        blockers.append([
          "reason": "Том harbor_pg изменился после выгрузки.",
          "lift":
            "Остановите контейнеры проекта и выгрузите проект заново, затем запросите план заново.",
        ])
      }
    }
    if checkoutBusy && keep == "none" {
      blockers.append([
        "reason":
          "Рабочая копия Git \(Self.home)/Work/harbor-wip используется: в ней работает процесс, а в Корзину уходит только то, чем никто не пользуется.",
        "lift":
          "Закройте программы, которые работают в этой копии: терминал, редактор, сервер разработки, затем запросите план заново.",
      ])
    }
    let docker = "Без снимка объекты Docker остаются на месте."
    if running && keep == "none" {
      stays.append(["kind": "container", "name": "harbor-db-1", "reason": docker])
    } else if running {
      steps.append(
        step(
          "container", "harbor-db-1", nil, 2_400_000,
          "Остановить и удалить контейнер вместе с тем, что он записал вне томов."))
    }
    if keep == "none" {
      stays.append(["kind": "volume", "name": "harbor_pg", "reason": docker])
    } else {
      steps.append(
        step(
          "volume", "harbor_pg", nil, 18_600_000_000,
          saving
            ? "Docker удаляет том после снимка."
            : "Удалить том. Его копия — в выгрузке, из неё том можно развернуть заново."))
    }
    // Without a snapshot only moves to the Trash happen, to a linked checkout as well.
    let checkout =
      keep == "none"
      ? "В Корзину: рабочая копия Git со всем, что в ней есть. Запись о ней остаётся в репозитории, который уходит в Корзину вместе с папкой проекта. Чтобы вернуть, верните из Корзины и папку проекта, и эту копию на прежние места."
      : "Убрать рабочую копию Git (git worktree remove): она чистая и слита в основную."
    steps += [
      step(
        "worktree", nil, Self.home + "/Work/harbor-clean", 840_000_000, checkout,
        trash: keep == "none"),
      step(
        "session_log", nil, Self.home + "/.claude/projects/-Users-me-Work-harbor", 2_400_000_000,
        "В Корзину: журнал сессий агента." + Self.lifted, trash: true, lifts: true),
      step(
        "folder", nil, Self.root, 46_200_000_000, "В Корзину: папка проекта целиком.",
        trash: true),
    ]
    stays.append([
      "kind": "worktree", "name": Self.home + "/Work/trees/harbor-release",
      "reason": "Копия заперта командой git worktree lock.",
    ])
    let excluded = Self.excluded.map { ["path": $0.0, "bytes": $0.1] as [String: Any] }
    let export: Any =
      file.map {
        [
          "file": $0, "taken_at": Fixture.now - 3600, "volumes": ["harbor_pg"],
          "excluded": Self.excluded.map(\.0), "sha256": Self.digest,
        ] as [String: Any]
      } ?? NSNull()
    var plan: [String: Any] = [
      "project": "harbor", "root": Self.root, "bytes": 46_200_000_000, "steps": steps,
      "stays": stays, "blockers": blockers, "token": blockers.isEmpty ? token : NSNull(),
      "keep": misplan ? "archive" : file == nil ? keep : "export",
      "export": export,
      "archive": [
        "configured": archiveSet, "reachable": archiveSet,
        "repo": archiveSet ? VaultStub.repo : NSNull(), "problem": NSNull(),
        "excluded": excluded, "volumes": saving ? ["harbor_pg"] : [String](),
      ],
    ]
    plan["cautions"] = wholeCautions
    plan["checked"] = wholeChecked
    if folderPartial, var steps = plan["steps"] as? [[String: Any]], !steps.isEmpty {
      steps[steps.count - 1]["partial"] = true
      plan["steps"] = steps
    }
    return plan
  }
}
