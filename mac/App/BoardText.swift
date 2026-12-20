import SwiftUI

/// What the board says: the groups by name, the facts of Git, what stays, and the sizes the
/// engine may not all know.
enum BoardText {
  static func title(_ group: String) -> String {
    switch group {
    case "rebuild": "Сборки и зависимости"
    case "worktrees": "Рабочие копии Git"
    case "history": "История Git"
    case "agents": "Следы агентов"
    case "backups": "Резервные копии и восстановление"
    case "local": "Локальные материалы"
    case "docker": "Docker"
    case "tails": "Хвосты вне папки"
    default: group
    }
  }
  /// What the group is, in one quiet line. A group a newer engine names has none.
  static func line(_ group: String) -> String? {
    switch group {
    case "rebuild": "Вернёт сборка или установка."
    case "worktrees":
      "Чистые и слитые убирает Git. Копия с несохранённым уходит в Корзину, ветка остаётся."
    case "history": "Хранилище .git. Сжатие ничего не теряет."
    case "agents": "Журналы сессий и рабочие файлы агентов."
    case "backups": "Единственные копии данных. Под замком: решаете вы."
    case "local": "Лежит вне Git, движок не знает, что это."
    case "docker": "Уходит вместе с проектом целиком или со страницы Docker."
    case "tails": "Найдено по имени проекта в ~/Library и ~/.config."
    default: nil
    }
  }
  static func tile(_ group: String) -> (icon: String, tint: Color) {
    switch group {
    case "rebuild": (Category.build.icon, Category.build.tone)
    case "worktrees": (Category.worktrees.icon, Category.worktrees.tone)
    case "history": ("clock.arrow.circlepath", Category.worktrees.tone)
    case "agents": (Category.agents.icon, Category.agents.tone)
    case "backups": ("archivebox", Category.workspace.tone)
    case "local": (Category.workspace.icon, Category.workspace.tone)
    case "docker": (Category.docker.icon, Category.docker.tone)
    case "tails": ("tray.full", Theme.sand)
    default: ("questionmark.folder", Theme.mist)
    }
  }
  /// A group counts its ticks unless its rows are actions or shown for information.
  static func counted(_ group: String) -> Bool { !["history", "docker"].contains(group) }

  /// The facts of Git, without advice: the last commit, the branch, what is not sent or not
  /// committed. A folder without a repository says so.
  static func facts(_ git: Survey.Git?) -> String {
    guard let git else { return "Git не ответил" }
    guard git.repository == true || git.enclosing != nil else { return "Git нет" }
    var parts: [String] = []
    if let enclosing = git.enclosing {
      parts.append(
        "Папка внутри репозитория " + (enclosing as NSString).abbreviatingWithTildeInPath)
    }
    if let at = git.lastCommitAt {
      let ago = RelativeDateTimeFormatter()
      ago.locale = Wording.locale
      parts.append(
        "Последний коммит "
          + ago.localizedString(for: Date(timeIntervalSince1970: at), relativeTo: Date()))
    }
    if let branch = git.branch { parts.append("ветка " + branch) }
    if let ahead = git.localOnlyCommits, ahead > 0 {
      parts.append("не отправлено: \(ahead) " + numberWord(ahead, "коммит", "коммита", "коммитов"))
    } else if let remote = git.remote, git.localOnlyCommits == 0 {
      parts.append("всё отправлено на " + remote)
    } else if git.repository == true, git.remote == nil {
      parts.append("удалённого репозитория нет")
    }
    if let changed = git.changed, changed > 0 {
      parts.append("не закоммичено: \(changed) " + numberWord(changed, "файл", "файла", "файлов"))
    }
    if let stashes = git.stashes, stashes > 0 { parts.append("отложенных правок: \(stashes)") }
    guard let first = parts.first else { return "Git ничего не сообщил" }
    parts[0] = first.prefix(1).uppercased() + first.dropFirst()
    return parts.joined(separator: " · ")
  }

  /// «Останется»: the size, then the first new files and settings.
  static func stays(_ stays: Survey.Stays?, git: Survey.Git?) -> String {
    let what = git?.repository == true ? "код и записи под Git" : "файлы проекта"
    var line = "Останется" + (stays?.bytes.map { " " + Wording.size($0) } ?? "") + ": " + what
    if let names = stays?.untracked, !names.isEmpty { line += " · новые файлы: " + first(names) }
    if let names = stays?.settings, !names.isEmpty {
      line += " · настройки вне Git: " + first(names)
    }
    return line
  }
  /// The projects of the inventory inside this one's folder, which the survey left out.
  static func nested(_ count: Int?) -> String? {
    guard let count, count > 0 else { return nil }
    return "Внутри ещё \(count) " + numberWord(count, "проект", "проекта", "проектов") + ": "
      + (count == 1 ? "он не посчитан." : "они не посчитаны.")
  }
  private static func first(_ names: [String]) -> String {
    names.prefix(3).joined(separator: ", ") + (names.count > 3 ? " и ещё \(names.count - 3)" : "")
  }

  /// What a group or a folder holds beyond the rows it shows, by the engine's own count. Only
  /// a rest of known sizes is smaller than what is shown.
  static func more(_ more: Survey.More) -> String? {
    let count = more.count ?? 0
    guard count > 0 else {
      return more.bytes == nil ? "Движок прочёл папку не целиком: показано прочитанное." : nil
    }
    let shown = count.formatted(.number.locale(Wording.locale))
    guard let bytes = more.bytes else { return "и ещё \(shown), их размер не измерен" }
    return "и ещё \(shown) на \(Wording.size(bytes)): они меньше показанных"
  }
  /// Under a row inside a ticked folder: it goes with the folder, or, locked or held, keeps
  /// the folder in place.
  static func under(_ row: Survey.Row) -> String {
    switch row.state {
    case .free: "Уходит вместе с папкой выше"
    case .locked: "Под замком: папка выше останется, пока вы не откроете и этот замок"
    case .held: "Держит папку выше: она останется"
    }
  }

  /// The note of an earlier cut of the history, under its group.
  static func cut(_ group: Survey.Group) -> String? {
    guard group.id == "history", let cut = group.cut else { return nil }
    let day = cut.time.map { Assessment.date($0) } ?? "раньше"
    return "История обрезана " + day + (day.hasSuffix(".") ? "" : ".")
      + " Вернуть её можно целиком."
  }

  /// Where a row is: inside the project from its folder, elsewhere from home.
  static func place(_ path: String, root: String) -> String {
    path.hasPrefix(root + "/")
      ? String(path.dropFirst(root.count + 1)) : (path as NSString).abbreviatingWithTildeInPath
  }
}

extension Board {
  /// A sum of sizes, by one rule everywhere: the known sizes added up, «≥» in front when a row
  /// outside the Git store has none. A row of the store adds nothing: what a pack or a cut
  /// frees is known once it is done. `nil` bytes: nothing with a size, or no size known.
  struct Weight: Equatable {
    var bytes: Int64?
    var partial = false
  }
  static func text(_ bytes: Int64?) -> String { bytes.map(Wording.size) ?? "—" }
  static func text(_ weight: Weight) -> String {
    guard let bytes = weight.bytes else { return "—" }
    return (weight.partial ? "≥ " : "") + Wording.size(bytes)
  }
  /// « · 12,3 ГБ» after a word, or nothing when nothing chosen has a size.
  static func suffix(_ weight: Weight) -> String {
    weight.bytes == nil && !weight.partial ? "" : " · " + text(weight)
  }
  func weigh(_ ids: [String], in project: String) -> Weight {
    guard let desk = desks[project] else { return Weight() }
    let sized = ids.filter { !desk.store($0) }
    let known = sized.compactMap { desk.row($0)?.bytes }
    guard !sized.isEmpty else { return Weight() }
    return Weight(
      bytes: known.isEmpty ? nil : known.reduce(0, +), partial: known.count < sized.count)
  }
  /// What is ticked: the rows that go on their own, also those the board no longer shows, and
  /// what they weigh.
  func going(_ project: String) -> (count: Int, weight: Weight) {
    let rows = desks[project]?.going ?? []
    return (rows.count, weigh(rows.map(\.id), in: project))
  }
  /// The header's figure: what «Сжать» takes, which loses nothing.
  func squeeze(_ project: String) -> Weight? {
    guard let ids = desks[project]?.survey?.presets?.squeeze else { return nil }
    let weight = weigh(ids, in: project)
    return weight.bytes == nil && !weight.partial ? Weight(bytes: 0) : weight
  }
  /// After a chip: what is still under lock, and how much of it has a size. It is the owner's
  /// to decide, and no invitation: the cut of the history is no part of it.
  func lockNote(_ project: String) -> String? {
    guard active(project) != nil, let desk = desks[project], let survey = desk.survey else {
      return nil
    }
    let shut = survey.groups.flatMap(\.rows).filter {
      $0.state == .locked && !desk.unlock.contains($0.id) && !desk.store($0.id)
    }
    let ids = Set(shut.map(\.id))
    let outer = shut.filter { row in !desk.ancestors(row.id).contains(where: ids.contains) }
    guard !outer.isEmpty else { return nil }
    let n = outer.count
    let weight = weigh(outer.map(\.id), in: project)
    let size = weight.bytes == nil ? "" : " на " + Board.text(weight)
    return "Под замком " + numberWord(n, "осталась", "остались", "осталось") + " \(n) "
      + numberWord(n, "строка", "строки", "строк") + size + ": их решаете вы."
  }
}
