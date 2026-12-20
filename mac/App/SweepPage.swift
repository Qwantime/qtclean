import SwiftUI

/// The quick clean in full: the groups with their ticks beside the rows of the chosen one,
/// largest first, each with its own tick. A group's tick here stands for the rows the search
/// shows, never hidden ones, and never the cache of an application that runs.
struct SweepPage: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  let wide: Bool
  let inspect: (Finding) -> Void
  @State private var query = ""

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let groups = sweep.groups, !groups.isEmpty {
        let group =
          groups.first { $0.id == sweep.focus } ?? groups.first { !$0.rows.isEmpty } ?? groups[0]
        HStack(alignment: .top, spacing: 0) {
          if wide {
            ScrollView {
              VStack(spacing: Theme.Fathom.half) {
                ForEach(groups) { other in
                  side(
                    other, active: other.id == group.id,
                    rows: Self.tickRows(other, open: group, shown: shown(other, current: group)))
                }
              }
              .padding(Theme.Fathom.three)
            }
            .frame(width: 336)
            Rectangle().fill(Theme.seam).frame(width: 1)
          }
          VStack(alignment: .leading, spacing: 0) {
            header(group, in: groups, rows: shown(group, current: group))
            notes(group)
            Seam()
            list(group)
          }
        }
      } else if let failure = sweep.failure {
        EmptyNote(title: "Посмотреть не удалось", text: failure, icon: "exclamationmark.triangle")
      } else {
        EmptyNote(
          title: "Считаем",
          text: "Кэши, журналы, загрузки и Корзина в домашней папке. Обычно это пара секунд.",
          icon: "hourglass")
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .task { store.sweepIfDue() }
    .onChange(of: sweep.focus) { _, _ in query = "" }
  }
  /// The rows of a group as the page shows them: the search narrows the group on screen.
  private func shown(_ group: SweepGroup, current: SweepGroup) -> [SweepRow] {
    guard group.id == current.id, !query.isEmpty else { return group.rows }
    return group.rows.filter { row in
      [row.name, row.path, store.sweepTitle(row, in: group)].contains {
        $0.localizedCaseInsensitiveContains(query)
      }
    }
  }

  /// What a group's tick in the side list stands for: the open group's rows as the search
  /// shows them. A group that is not open ticks as on the card (nil): nobody sees its rows.
  static func tickRows(_ group: SweepGroup, open: SweepGroup, shown: [SweepRow]) -> [SweepRow]? {
    group.id == open.id ? shown : nil
  }
  /// A group in the side list: its tick, its mark, how many objects and where they go.
  private func side(_ group: SweepGroup, active: Bool, rows: [SweepRow]?) -> some View {
    HStack(spacing: Theme.Fathom.two) {
      if (rows.map { sweep.pageTick(group, rows: $0) } ?? sweep.cardTick(group)) != nil {
        SweepTick(store: store, sweep: sweep, group: group, rows: rows)
      } else {
        Color.clear.frame(width: 18, height: 18)
      }
      Button {
        sweep.focus = group.id
      } label: {
        HStack(spacing: Theme.Fathom.two) {
          Tile(icon: group.icon, tint: group.tint)
          VStack(alignment: .leading, spacing: 0) {
            Text(group.title).font(Theme.strong).lineLimit(1)
            Text(Self.subtitle(group)).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
          }
          Spacer(minLength: Theme.Fathom.one)
          size(group)
        }
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
      .accessibilityLabel(group.title).accessibilityIdentifier("sweep-group-open-" + group.id)
    }
    .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.row)
    .rowGround(chosen: active)
  }
  @ViewBuilder private func size(_ group: SweepGroup) -> some View {
    if group.unasked {
      Image(systemName: "questionmark.folder").font(.system(size: 11)).foregroundStyle(Theme.mist)
    } else if group.denied != nil, group.rows.isEmpty {
      Image(systemName: "lock").font(.system(size: 11)).foregroundStyle(Theme.amber)
    } else {
      let quiet = !group.rows.contains { sweep.ticked.contains($0.id) }
      Text(Sweep.size(sweep.shown(group))).font(Theme.sounding(13, .medium)).lineLimit(1)
        .foregroundStyle(quiet ? Theme.spray : Theme.foam)
    }
  }
  /// How many objects a group holds.
  static func subtitle(_ group: SweepGroup) -> String {
    if group.unasked { return "не проверялось" }
    if let closed = group.closed, group.rows.isEmpty { return closed }
    let count =
      group.way == .empty
      ? group.rows.compactMap { Int($0.name) }.reduce(0, +)
      : group.rows.count + (group.more?.count ?? 0)
    guard count > 0 else { return "пусто" }
    return "\(count) " + numberWord(count, "объект", "объекта", "объектов")
  }
  /// What happens to the rows of a group, said once above them.
  static func way(_ group: SweepGroup) -> String {
    if group.id == "docker" {
      return
        "Удаляется сразу. Docker соберёт кэш заново при следующей сборке образов: первая сборка после очистки будет дольше."
    }
    return switch group.way {
    case .delete: "Удаляются сразу, без Корзины."
    case .trash: "Уходят в Корзину, их можно вернуть."
    case .empty: "Очищается навсегда, после подтверждения."
    case nil: "QtClean их не трогает."
    }
  }

  private func header(_ group: SweepGroup, in groups: [SweepGroup], rows: [SweepRow])
    -> some View
  {
    HStack(spacing: Theme.Fathom.three) {
      if !wide {
        if sweep.pageTick(group, rows: rows) != nil {
          SweepTick(store: store, sweep: sweep, group: group, rows: rows)
        }
        Menu {
          ForEach(groups) { other in
            Button(other.title + " · " + Sweep.size(sweep.shown(other))) {
              sweep.focus = other.id
            }
          }
        } label: {
          Text(group.title)
        }
        .quietMenu().accessibilityLabel("Группа").accessibilityIdentifier("sweep-group-menu")
      } else {
        Text(Self.way(group)).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(3)
          .fixedSize(horizontal: false, vertical: true)
      }
      Spacer(minLength: Theme.Fathom.two)
      SearchInset(hint: "Найти в группе", text: $query).frame(maxWidth: 220)
    }
    .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
  }
  @ViewBuilder private func notes(_ group: SweepGroup) -> some View {
    let any =
      group.denied != nil || group.unasked || sweep.refusal != nil || sweep.notice != nil
      || sweep.failure != nil || sweep.done != nil
    if any {
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        SweepDenials(sweep: sweep, only: group)
        SweepUnasked(store: store, sweep: sweep, only: group)
        if let refusal = sweep.refusal { SweepWarning(text: refusal) }
        if let notice = sweep.notice { SweepWarning(text: notice) }
        if let failure = sweep.failure { SweepWarning(text: failure, retry: store.sweepNow) }
        if let done = sweep.done { SweepDoneView(sweep: sweep, done: done) }
      }
      .padding(.horizontal, Theme.Fathom.five).padding(.bottom, Theme.Fathom.three)
    }
  }
  @ViewBuilder private func list(_ group: SweepGroup) -> some View {
    let rows = shown(group, current: group)
      .sorted { ($0.bytes ?? 0, $1.id) > ($1.bytes ?? 0, $0.id) }
    if group.unasked {
      EmptyNote(
        title: "Не проверялось",
        text: "Без полного доступа к диску macOS спросит разрешение заглянуть сюда.",
        icon: "questionmark.folder")
    } else if group.rows.isEmpty {
      EmptyNote(
        title: group.denied == nil ? "Здесь пусто" : "Папку не прочитать",
        text: group.denied == nil
          ? "В этой группе сейчас ничего нет."
          : "Строки появятся, когда QtClean сможет прочитать это место.", icon: group.icon)
    } else if rows.isEmpty {
      EmptyNote(title: "Ничего не нашлось", text: "Попробуйте другое слово.", icon: "magnifyingglass")
    } else {
      ScrollView {
        LazyVStack(spacing: Theme.Fathom.half) {
          ForEach(rows) { row in
            SweepRowView(store: store, sweep: sweep, group: group, row: row, inspect: inspect)
          }
          if let more = group.more, let count = more.count, count > 0, query.isEmpty {
            Text(
              "и ещё \(count) на " + Sweep.size(more.bytes) + ": они меньше показанных"
            )
            .font(Theme.note).foregroundStyle(Theme.mist).frame(maxWidth: .infinity)
            .padding(.vertical, Theme.Fathom.two)
          }
        }
        .padding(Theme.Fathom.three)
      }
    }
  }
}
