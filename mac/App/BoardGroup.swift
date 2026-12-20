import SwiftUI

/// The line of one group: its tick, what it is, how much of it goes and its size. A press
/// unfolds its rows. Under it, why the model proposes what it does; under the history, the
/// note of an earlier cut and the way back.
struct BoardGroup: View {
  @ObservedObject var store: Store
  @ObservedObject var board: Board
  let project: Project
  let group: Survey.Group
  var proposal: Proposal? = nil
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let desk = board.desks[project.id] ?? Board.Desk()
    let open = desk.open.contains(group.id)
    let title = BoardText.title(group.id)
    let size = Board.text(Board.Weight(bytes: group.bytes, partial: group.bytesAtLeast == true))
    let tile = BoardText.tile(group.id)
    // A locked or held row under a ticked folder does not go: it keeps the folder in place.
    let going = group.rows.filter { row in
      desk.cut.contains(row.id) || (desk.taken(row.id) && row.state == .free)
    }.count
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        tick(title).frame(width: Theme.Size.control)
        Button {
          withAnimation(reduce ? nil : Theme.Motion.ebb) { board.fold(group.id, in: project.id) }
        } label: {
          HStack(spacing: Theme.Fathom.three) {
            Tile(icon: tile.icon, tint: tile.tint)
            VStack(alignment: .leading, spacing: Theme.Fathom.half) {
              Text(title).font(Theme.strong).lineLimit(1)
              if let line = BoardText.line(group.id) {
                Text(line).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
              }
            }
            Spacer(minLength: Theme.Fathom.two)
            if BoardText.counted(group.id) {
              Text("\(going) из \(group.rows.count)").font(Theme.note).monospacedDigit()
                .foregroundStyle(going > 0 ? Theme.spray : Theme.mist).lineLimit(1).fixedSize()
            }
            // Where the space lies, not what the tick takes; the store's size is the store.
            VStack(alignment: .trailing, spacing: Theme.Fathom.half) {
              Text(size).font(Theme.sounding(13)).lineLimit(1).fixedSize()
              if group.id == "history" {
                Text("хранилище").font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
              }
            }
            .frame(minWidth: 76, alignment: .trailing)
            .help(
              "Сколько занимает группа. То, что лежит внутри строки другой группы, считается там, где лежит."
            )
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .foregroundStyle(Theme.murk).rotationEffect(.degrees(open ? 90 : 0))
              .frame(width: Theme.Size.control)
          }
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title + ", " + size)
        .accessibilityHint(open ? "Свернуть строки" : "Показать строки")
        .accessibilityIdentifier("board-fold-" + group.id)
      }
      .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.one)
      .frame(minHeight: Theme.Size.row).rowGround()
      if let why = proposal?.why[group.id] {
        Judged(text: why)
          .padding(
            .leading,
            Theme.Fathom.two * 2 + Theme.Size.control + Theme.Size.tile + Theme.Fathom.three
          )
          .padding(.trailing, Theme.Fathom.two).padding(.bottom, Theme.Fathom.two)
      }
      if BoardText.cut(group) != nil || (group.id == "history" && desk.history != nil) {
        history(desk)
          .padding(
            .leading,
            Theme.Fathom.two * 2 + Theme.Size.control + Theme.Size.tile + Theme.Fathom.three
          )
          .padding(.bottom, Theme.Fathom.two)
      }
    }
  }
  /// The group's tick takes its free rows. A group of held rows has none, and one without a
  /// free row shows what of it was opened by hand.
  @ViewBuilder private func tick(_ title: String) -> some View {
    if let state = board.groupTick(group.id, in: project.id) {
      InventoryControl(
        kind: .checkbox(state == .all),
        title: "Отметить группу «\(title)»", identifier: "board-group-" + group.id,
        enabled: store.boardIdle && group.rows.contains { $0.state == .free },
        mixed: state == .some
      ) { board.toggleGroup(group.id, in: project.id) }
      .fixedSize()
    } else {
      Color.clear.frame(height: 1)
    }
  }
  /// The cut history and its way back, with the run's progress and the engine's answer.
  private func history(_ desk: Board.Desk) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.one) {
      if let cut = BoardText.cut(group) {
        HStack(spacing: Theme.Fathom.three) {
          Label(cut, systemImage: "scissors").font(Theme.note).foregroundStyle(Theme.spray)
            .lineLimit(2)
          Spacer(minLength: Theme.Fathom.two)
          if desk.history?.running == true {
            ProgressView().controlSize(.small)
          } else {
            Button("Вернуть историю") { store.restoreHistory(project) }.buttonStyle(.quiet)
              .disabled(!store.boardIdle).accessibilityIdentifier("board-history-restore")
          }
        }
      }
      if let back = desk.history {
        if back.running, let step = back.step {
          Text("Возвращаем историю · " + step.amount).font(Theme.note).monospacedDigit()
            .foregroundStyle(Theme.mist)
        } else if let said = back.said {
          Text(said).font(Theme.note).foregroundStyle(back.failed ? Theme.amber : Theme.kelp)
            .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
        }
      }
    }
  }
}

/// One row of a group: a control by the engine's state, the name and where it is, the
/// engine's reason and cautions, the size and date, and the finding behind it.
struct BoardRow: View {
  @ObservedObject var store: Store
  @ObservedObject var board: Board
  let project: Project
  let row: Survey.Row
  let group: String
  let depth: Int
  let inspect: (Finding) -> Void
  var proposal: Proposal? = nil

  var body: some View {
    let desk = board.desks[project.id] ?? Board.Desk()
    let tick = board.tick(row.id, in: project.id)
    let mark = proposal?.mark(row, opened: desk.unlock.contains(row.id))
    let place = row.path.map { BoardText.place($0, root: project.path) }
    HStack(alignment: .center, spacing: Theme.Fathom.two) {
      Color.clear.frame(width: Theme.Size.control + CGFloat(depth) * 22, height: 1)
      disclosure(desk)
      control(desk, tick).frame(width: Theme.Size.control)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        HStack(spacing: Theme.Fathom.one) {
          Text(row.title).font(Theme.body).lineLimit(1).truncationMode(.middle)
          if desk.unlock.contains(row.id) {
            Image(systemName: "lock.open.fill").font(.system(size: 10)).foregroundStyle(Theme.amber)
              .accessibilityLabel("Замок открыт вами")
          }
          if mark?.proposed == true {
            Image(systemName: "sparkles").font(.system(size: 10)).foregroundStyle(Theme.current)
              .help("В предложении").accessibilityLabel("В предложении")
          }
        }
        if let place, place != row.title {
          Text(place).font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
            .truncationMode(.middle)
        }
        if row.state != .free || desk.unlock.contains(row.id), let reason = row.reason {
          Text(reason).font(Theme.note).lineLimit(2)
            .foregroundStyle(row.state == .locked ? Theme.amber : Theme.spray)
        }
        ForEach(row.cautions, id: \.self) { caution in
          Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
            .foregroundStyle(Theme.amber).lineLimit(1)
        }
        if tick == .taken {
          Text(BoardText.under(row)).font(Theme.note)
            .foregroundStyle(row.state == .free ? Theme.mist : Theme.amber)
        }
        if let line = mark?.line { Judged(text: line) }
        if let refusal = desk.refusals[row.id] {
          Text(refusal).font(Theme.note).foregroundStyle(Theme.amber).textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      // A row of the Git store has no size of its own: the store's is on the group's line.
      Measure(size: group == "history" ? "" : Board.text(row.bytes), date: row.changedAt)
        .frame(minWidth: 76, alignment: .trailing)
      info
    }
    .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.one)
    .frame(minHeight: Theme.Size.row).rowGround(
      chosen: tick == .all || (tick == .taken && row.state == .free))
  }
  @ViewBuilder private func disclosure(_ desk: Board.Desk) -> some View {
    if board.unfolds(row, in: desk, group: group) {
      let open = desk.open.contains(row.id)
      Button {
        Task { await store.unfoldBoard(project, row: row.id) }
      } label: {
        Group {
          if desk.unfolding.contains(row.id) {
            ProgressView().controlSize(.mini)
          } else {
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .foregroundStyle(Theme.mist).rotationEffect(.degrees(open ? 90 : 0))
          }
        }
        .frame(width: 14, height: Theme.Size.control).contentShape(Rectangle())
      }
      .buttonStyle(.plain)
      .accessibilityLabel((open ? "Свернуть " : "Раскрыть ") + row.title)
      .accessibilityIdentifier("board-unfold-" + row.id)
    } else {
      Color.clear.frame(width: 14, height: 1)
    }
  }
  /// A free row has a checkbox; a locked one, a lock that opens on a press and ticks the row;
  /// a held one, nothing.
  @ViewBuilder private func control(_ desk: Board.Desk, _ tick: Board.Tick) -> some View {
    switch row.state {
    case .held:
      Color.clear.frame(height: 1)
    case .locked where !desk.unlock.contains(row.id):
      Button {
        board.unlock(row.id, in: project.id)
      } label: {
        Image(systemName: "lock.fill").foregroundStyle(Theme.amber)
      }
      .buttonStyle(.icon).disabled(!store.boardIdle)
      .help("Открыть замок: строка уйдёт по вашему решению")
      .accessibilityLabel("Открыть замок: " + row.title)
      .accessibilityIdentifier("board-unlock-" + row.id)
    default:
      InventoryControl(
        kind: .checkbox(tick == .all || tick == .taken),
        title: "Отметить " + row.title, identifier: "board-row-" + row.id,
        enabled: tick != .taken && store.boardIdle, mixed: tick == .some
      ) { board.toggle(row.id, in: project.id) }
      .fixedSize()
    }
  }
  @ViewBuilder private var info: some View {
    if let id = row.finding, let item = store.index.items[id] {
      Button {
        inspect(item)
      } label: {
        Image(systemName: "info.circle")
      }
      .buttonStyle(.icon).help("Основания и связи")
      .accessibilityLabel("Сведения о " + row.title).accessibilityIdentifier("board-info-" + row.id)
    } else {
      Color.clear.frame(width: Theme.Size.control, height: 1)
    }
  }
}

/// A line the model or the agent wrote, visibly theirs: a small sparkle before it.
struct Judged: View {
  let text: String
  var body: some View {
    Label {
      Text(text.glued).fixedSize(horizontal: false, vertical: true)
    } icon: {
      Image(systemName: "sparkles").foregroundStyle(Theme.current)
    }
    .font(Theme.note).foregroundStyle(Theme.spray)
  }
}
