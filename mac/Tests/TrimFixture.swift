import Foundation

/// The fixture projects as the stubbed engine shows them: `harbor` by groups, with a folder
/// that unfolds, locked and held rows, a nested backup, and leftovers outside the folder.
extension TrimStub {
  fileprivate static let locked = "Защищённые данные. Снимите замок, если решили убрать объект."
  fileprivate static let only = "Единственная копия данных: такой же копии в проекте нет."
  fileprivate static let keys = "Внутри настройки или ключи: media/.env.local."

  static func row(
    _ id: String, _ title: String, _ path: String?, _ gigabytes: Double?, _ state: String = "free",
    reason: String? = nil, kind: String = "entry", finding: String? = nil, days: Double? = 3,
    restorable: Bool = false, cautions: [String] = [], name: String? = nil
  ) -> [String: Any] {
    [
      "id": id, "parent": NSNull(), "title": title, "kind": kind, "path": path ?? NSNull(),
      "name": name ?? NSNull(), "bytes": gigabytes.map { Int64($0 * 1_000_000_000) } ?? NSNull(),
      "changed_at": days.map { Fixture.now - $0 * 86400 } ?? NSNull(), "state": state,
      "reason": reason ?? NSNull(), "cautions": cautions, "restorable": restorable,
      "finding": finding ?? NSNull(),
    ]
  }
  static let groups: [(String, Double?, [[String: Any]])] = [
    (
      "rebuild", 50.7,
      [
        row(
          "r-target", "Cargo · результаты сборки", root + "/target", 41.2, kind: "cargo-target",
          finding: "crm-target", days: 12, restorable: true),
        row(
          "r-modules", "Node.js · зависимости", root + "/web/node_modules", 6.4,
          kind: "node-modules", finding: "crm-modules", days: 45, restorable: true),
        row(
          "r-next", "Next.js · сборка", root + "/web/.next", 3.1, kind: "next-build",
          finding: "crm-next", days: 52, restorable: true),
      ]
    ),
    (
      "worktrees", 2.3,
      [
        row(
          "w-clean", "harbor-clean", home + "/Work/harbor-clean", 0.84, kind: "worktree", days: 30),
        row(
          "w-wip", "harbor-wip", home + "/Work/harbor-wip", 0.5, "locked",
          reason: "В копии есть несохранённая работа: 2 файла.", kind: "worktree", days: 1,
          cautions: ["Ветка wip не отправлена на сервер."]),
        row(
          "w-release", "harbor-release", home + "/Work/trees/harbor-release", 0.96, "held",
          reason: "Копия заперта командой git worktree lock.", kind: "worktree",
          finding: "crm-tree", days: 9),
      ]
    ),
    (
      "history", 1.9,
      [
        row("h-compact", "Сжать историю без потерь", nil, nil, kind: "git-compact", days: nil),
        row(
          "h-shallow", "Оставить последний снимок", nil, nil, "locked",
          reason: "Старые коммиты уйдут с диска. Сервер origin хранит их целиком.",
          kind: "git-shallow", days: nil),
      ]
    ),
    (
      "agents", 3.1,
      [
        row(
          "a-claude", "Claude Code · журналы сессий",
          home + "/.claude/projects/-Users-me-Work-harbor", 2.4, "locked", reason: locked,
          kind: "claude-sessions", days: 1),
        row(
          "a-desk", ".claude/worktrees", root + "/.claude/worktrees", 0.39,
          kind: "agent-artifact", days: 6, restorable: true),
        row(
          "a-codex", "Codex · журнал сессии", home + "/.codex/sessions/2026/11/rollout-1.jsonl",
          0.31, "locked", reason: locked, kind: "codex-session", days: 14),
      ]
    ),
    (
      "backups", 8.1084,
      [
        row(
          "b-dumps", "migration/dumps", root + "/migration/dumps", 5.4, "locked", reason: only,
          days: 40),
        row(
          "b-backups", "migration/backups", root + "/migration/backups", 2.2, "locked",
          reason: only, finding: "crm-backups", days: 20,
          cautions: ["Внутри дамп базы данных: db.sql."]),
        row("b-old", "migration/backups-old", root + "/migration/backups-old", 0.5, days: 90),
        // A backup inside a folder no rule recognized: its bytes count here, not in `local`.
        child(
          "b-nested", ".local/backups", root + "/.local/backups", 0.0084, "locked", reason: only,
          parent: "l-local"),
      ]
    ),
    (
      "local", 40.2,
      [
        row("l-output", "output", root + "/output", 28.4, days: 2),
        row("l-media", "media", root + "/media", 8.6, "locked", reason: keys, days: 8),
        row(
          "l-live", "data/live", root + "/data/live", 1.2, "held",
          reason: "Файл открыт работающим процессом: postgres.", days: 0.1),
        row("l-scratch", "scratch.sqlite", root + "/scratch.sqlite", nil, days: 5),
        row("l-local", ".local", root + "/.local", 0.0346, days: 7),
      ]
    ),
    (
      "docker", 18.6,
      [
        row(
          "d-pg", "harbor_pg", nil, 18.6, "held",
          reason: "Объект Docker показан для сведения: в этом разборе он не убирается.",
          kind: "volume", days: nil, name: "harbor_pg")
      ]
    ),
  ]
  static let tails: [[String: Any]] = [
    row("t-cache", "Library/Caches/harbor", home + "/Library/Caches/harbor", 0.31, days: 3),
    row(
      "t-config", ".config/harbor", home + "/.config/harbor", 0.09, "locked",
      reason: "Совпало только имя проекта: возможно, это чужие данные.", days: 60),
  ]
  static let squeeze = ["r-target", "r-modules", "r-next", "w-clean", "h-compact", "a-desk"]
  static let code = squeeze + ["b-old", "l-output", "l-scratch"]
  static let listings: [String: ([[String: Any]], [String: Any]?)] = [
    "l-output": (
      [
        row("o-runs", "output/runs", root + "/output/runs", 20.1, days: 2),
        row("o-cache", "output/cache", root + "/output/cache", 7.9, days: 4),
        row(
          "o-live", "output/live.log", root + "/output/live.log", 0.4, "held",
          reason: "Файл открыт работающим процессом: render.", days: 0.01),
        row(
          "o-keys", "output/keys", root + "/output/keys", 0.01, "locked",
          reason: "Внутри настройки или ключи: output/keys/.env.", days: 30),
      ], ["count": 12, "bytes": 4_000_000]
    ),
    "l-media": (
      [
        row("m-raw", "media/raw", root + "/media/raw", 8.0, "locked", reason: keys, days: 8),
        row("m-thumbs", "media/thumbs", root + "/media/thumbs", 0.6, "locked", reason: keys),
      ], nil
    ),
  ]
  static func child(
    _ id: String, _ title: String, _ path: String, _ gigabytes: Double, _ state: String,
    reason: String?, parent: String
  ) -> [String: Any] {
    var row = row(id, title, path, gigabytes, state, reason: reason, days: 11)
    row["parent"] = parent
    return row
  }
}
