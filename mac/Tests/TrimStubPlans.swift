import Foundation

extension TrimStub {
  static let lifted = " Он под замком, это подтверждение снимает замок."

  /// The plan the engine makes for a choice: the snapshot first, then Git's own removals, the
  /// checkouts that go to the Trash, the moves, and the Git store last. A locked row goes only
  /// with its own press, and a ticked folder stays while a locked row inside it is not opened.
  /// Every step says whether it goes to the Trash and whether it lifts a lock.
  func plan(_ choice: Choice, token: String) -> [String: Any] {
    var stays: [[String: Any]] = []
    var cautions: [String] = []
    var phases: [[[String: Any]]] = [[], [], [], []]
    let known = Self.known
    let unlock = Set(choice.unlock)
    for id in choice.cut where !gone.contains(id) {
      guard var row = known[id] else { continue }
      if let change = changes[id] {
        row["state"] = change.state
        row["reason"] = change.reason ?? NSNull()
      }
      let state = row["state"] as? String ?? "held"
      let kind = row["kind"] as? String ?? ""
      let place = row["path"] as? String ?? row["name"] as? String ?? ""
      let opened = state == "locked" && unlock.contains(id)
      let inner = Self.listings[id]?.0.first {
        $0["state"] as? String == "locked" && !unlock.contains($0["id"] as? String ?? "")
      }
      if state == "held" || (state == "locked" && !opened) || inner != nil {
        let reason =
          inner.map {
            "Внутри \($0["title"] as? String ?? "") под замком: откройте и его, если он тоже уходит."
          }
          ?? row["reason"] as? String ?? "Движок не отпускает объект."
        stays.append([
          "kind": kind == "worktree" ? "worktree" : "part", "name": place, "reason": reason,
        ])
        continue
      }
      for caution in row["cautions"] as? [String] ?? [] where !cautions.contains(caution) {
        cautions.append(caution)
      }
      var step: [String: Any] = [
        "kind": "part", "name": NSNull(), "path": row["path"] ?? NSNull(),
        "bytes": row["bytes"] ?? NSNull(), "lifts": opened,
      ]
      var phase = 2
      switch kind {
      case "worktree" where !opened:
        step["kind"] = "worktree"
        step["effect"] =
          "Убрать рабочую копию Git (git worktree remove): она чистая и слита в основную."
        phase = 0
      case "worktree":
        step["kind"] = "worktree"
        step["effect"] =
          "В Корзину вместе с несохранённой работой, затем Git забывает эту рабочую копию (git worktree remove). Ветка wip остаётся в репозитории. Файлы можно вернуть из Корзины. Копия под замком, это подтверждение снимает замок."
        phase = 1
      case "git-compact", "git-shallow":
        step["kind"] = "history"
        step["path"] = Self.root + "/.git"
        step["bytes"] = NSNull()
        step["effect"] = row["title"]
        phase = 3
      case "claude-sessions", "codex-session":
        step["kind"] = "session_log"
        step["effect"] = "В Корзину: журнал сессий агента." + (opened ? Self.lifted : "")
      case _ where id.hasPrefix("t-"):
        step["kind"] = "leftover"
        step["effect"] =
          "В Корзину: остаток вне папки проекта под идентификатором, который проект объявляет своим."
          + (opened ? Self.lifted : "")
      default:
        step["effect"] =
          opened
          ? "В Корзину." + Self.lifted
          : row["restorable"] as? Bool == true
            ? "В Корзину. Его вернёт установка или сборка." : "В Корзину."
      }
      step["trash"] = (step["effect"] as? String ?? "").hasPrefix("В Корзину")
      phases[phase].append(step)
    }
    var steps = phases.flatMap { $0 }
    // What the Git store frees is known once it is done: its steps add nothing here.
    let sized = steps.filter { $0["kind"] as? String != "history" }
    let sizes = sized.map { $0["bytes"] as? Int64 }
    let frees: Any = sizes.contains { $0 == nil } ? NSNull() : sizes.compactMap { $0 }.reduce(0, +)
    let cuts = steps.count
    if choice.snapshot {
      steps.insert(
        [
          "kind": "snapshot", "name": NSNull(), "path": Self.root, "bytes": NSNull(),
          "effect":
            "Снимок папки проекта в архив и проверка всех его данных. Сборки и зависимости в него не входят.",
          "trash": false, "lifts": false,
        ], at: 0)
    }
    let blockers: [[String: Any]] =
      blocked && choice.snapshot
      ? [
        [
          "reason": "Архив не отвечает: папка /Volumes/Backup/QtClean недоступна.",
          "lift": "Подключите диск с архивом, затем запросите план заново.",
        ]
      ] : []
    return [
      "project": "harbor", "root": Self.root, "bytes": 46_200_000_000, "steps": steps,
      "stays": stays, "blockers": blockers, "frees": frees, "cautions": cautions,
      "token": blockers.isEmpty && cuts > 0 ? token : NSNull(),
    ]
  }

  /// What a run did: its steps in order, up to `upTo` of them, or to the first when the run is
  /// to stop with `self.stopped`. The Git store's steps say what the store was and became.
  func receipt(
    _ plan: [String: Any], snapshot: Bool, whole: Bool, upTo: Int? = nil,
    stopped: String? = nil
  ) -> [String: Any] {
    let steps = (plan["steps"] as? [[String: Any]] ?? []).filter {
      $0["kind"] as? String != "snapshot"
    }
    var moved: [[String: Any]] = []
    var removed: [[String: Any]] = []
    var history: [String: Any] = ["compact": NSNull(), "shallow": NSNull()]
    var freed: Int64 = 0
    let limit = upTo ?? (self.stopped != nil ? 1 : steps.count)
    var proven = false
    for step in steps.prefix(limit) {
      // The export that stands in for the snapshot is read, not removed.
      if step["kind"] as? String == "export" {
        proven = true
        continue
      }
      if follows, let path = step["path"] as? String {
        let rows = Self.known.filter { $0.value["path"] as? String == path }
        gone.formUnion(rows.keys)
      }
      let effect = step["effect"] as? String ?? ""
      if step["kind"] as? String == "history" {
        if effect.hasPrefix("Сжать") {
          history["compact"] = ["before": 1_900_000_000, "after": 1_200_000_000]
          freed += 700_000_000
        } else {
          history["shallow"] = [
            "way": "remote", "before": 1_900_000_000, "after": 310_000_000,
            "commits_before": 1204, "snapshots": [String](), "checked": !unchecked,
          ]
          freed += 1_590_000_000
        }
      } else if step["trash"] as? Bool == true, let path = step["path"] as? String {
        let trash = Self.home + "/.Trash/" + (path as NSString).lastPathComponent
        moved.append(["source": path, "trash": trash])
        freed += step["bytes"] as? Int64 ?? 0
      } else {
        removed.append([
          "kind": step["kind"] ?? NSNull(), "name": step["name"] ?? NSNull(),
          "path": step["path"] ?? NSNull(),
        ])
        freed += step["bytes"] as? Int64 ?? 0
      }
    }
    let said = stopped ?? self.stopped
    var receipt: [String: Any] = [
      "project": "harbor", "root": Self.root, "archive": snapshot ? VaultStub.repo : NSNull(),
      "snapshots": snapshot ? ["4f2a9c1e" + String(repeating: "0", count: 56)] : [],
      "verified": snapshot ? [["checked": "snapshot", "errors": 0]] : [],
      "removed": removed, "moved": moved, "kept": plan["stays"] ?? [],
      "stopped": said ?? NSNull(), "done": said == nil && !unchecked,
    ]
    if !whole {
      receipt["freed"] = freed
      receipt["history"] = history
    } else {
      receipt["keep"] = plan["keep"] ?? "archive"
      if proven, let export = plan["export"] as? [String: Any] {
        receipt["export"] = ["file": export["file"] ?? NSNull(), "sha256": export["sha256"] ?? NSNull()]
      }
    }
    return receipt
  }
}
