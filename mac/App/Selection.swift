import Foundation

/// How the current selection reads in the interface.
extension Store {
  func toggleAll(_ visible: [Pick]) {
    guard busy == nil else { return }
    let available = visible.filter(canSelect)
    let remove = available.allSatisfy { picks[$0.id] != nil }
    if remove {
      for pick in available { picks.removeValue(forKey: pick.id) }
    } else {
      addPicks(available)
    }
  }
  func toggle(_ pick: Pick) {
    guard busy == nil else { return }
    if picks.removeValue(forKey: pick.id) != nil { return }
    guard canSelect(pick) else { return }
    addPicks([pick])
  }
  var selected: [Pick] {
    picks.values.sorted { $0.detail.localizedStandardCompare($1.detail) == .orderedAscending }
  }
  var selectedSize: String {
    let known = picks.values.compactMap(\.bytes)
    if known.isEmpty { return "размер не определён" }
    return Finding.format(known.reduce(0, +)) + (known.count < picks.count ? " +" : "")
  }
  var confirmationTitle: String {
    let methods = Set(picks.values.map(\.method))
    if methods == [.trash] { return "В Корзину" }
    if methods == [.docker] { return "Удалить из Docker" }
    if methods == [.git] {
      return picks.count == 1 ? "Удалить worktree" : "Удалить worktree (\(picks.count))"
    }
    return "Очистить выбранное"
  }
  var selectionEffects: String {
    let counts = Dictionary(grouping: picks.values, by: \.method).mapValues(\.count)
    if counts.count == 1 {
      if counts[.trash] != nil { return "Можно восстановить из Корзины" }
      if counts[.docker] != nil { return "Docker удалит выбранные объекты сразу" }
      return "Git сохранит ветку и её коммиты"
    }
    return [
      (Pick.Method.trash, "в Корзину"), (.docker, "удалить из Docker"),
      (.git, "удалить из Git worktree"),
    ]
    .compactMap { method, name in counts[method].map { "\($0) " + name } }.joined(separator: " · ")

  }
}
