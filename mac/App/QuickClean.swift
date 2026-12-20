import SwiftUI

/// The first next step of the overview: the ordinary junk of the home folder by group, the
/// engine's smart selection ticked, and one button. Caches and logs go at once, the owner's
/// own files to the Trash, and emptying the Trash asks first. A group's tick here switches
/// between nothing and its safe set; anything more is ticked row by row on the page.
struct QuickClean: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  let wide: Bool
  let go: (Navigation) -> Void

  /// The quiet line under the subtitle when the owner's files go to the Trash too.
  static func trashLine(_ bytes: Int64) -> String { "и " + Finding.format(bytes) + " в Корзину" }
  /// Under the button when the owner ticked by hand more than the card would.
  static func beyondLine(_ bytes: Int64) -> String {
    "Отмечено вручную сверх безопасного: " + Finding.format(bytes)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      header
      if let refusal = sweep.refusal { SweepWarning(text: refusal) }
      if let notice = sweep.notice { SweepWarning(text: notice) }
      Seam()
      if let failure = sweep.failure {
        SweepWarning(text: failure, retry: store.sweepNow)
      }
      if sweep.groups != nil || sweep.sweeping { grid }
      SweepUnasked(store: store, sweep: sweep)
      SweepDenials(sweep: sweep)
      if let done = sweep.done { SweepDoneView(sweep: sweep, done: done) }
    }
    .padding(Theme.Fathom.three)
    .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
    .task(id: store.epoch) { store.sweepIfDue() }
  }
  private var header: some View {
    HStack(alignment: .top, spacing: Theme.Fathom.three) {
      Tile(icon: "sparkles", tint: Theme.shell, size: 36)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text("Быстрая очистка").font(Theme.lead)
        Text(
          "Кэши и журналы удаляются сразу: программы создадут их заново. Ваши файлы уходят в Корзину."
        )
        .font(Theme.note).foregroundStyle(Theme.spray).lineLimit(2)
        if sweep.now > 0, sweep.later > 0 {
          Text(Self.trashLine(sweep.later)).font(Theme.note).foregroundStyle(Theme.mist)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      VStack(alignment: .trailing, spacing: Theme.Fathom.one) {
        SweepButton(store: store, sweep: sweep, id: "quick-clean")
        HStack(spacing: Theme.Fathom.one) {
          if sweep.groups != nil, !sweep.sweeping {
            Text("Найдено " + Finding.format(sweep.found)).monospacedDigit()
              .foregroundStyle(Theme.mist)
            Text("·").foregroundStyle(Theme.murk)
          }
          Button("Подробнее") { open(nil) }.buttonStyle(.inline)
            .accessibilityIdentifier("sweep-details")
        }
        .font(Theme.note).lineLimit(1)
        if sweep.beyond > 0 {
          Text(Self.beyondLine(sweep.beyond)).font(Theme.note).monospacedDigit()
            .foregroundStyle(Theme.amber).lineLimit(1)
        }
      }
    }
  }
  /// The groups in the engine's order, a few to a row. The space macOS purges by itself
  /// takes what is left of the last row.
  private var grid: some View {
    let columns = wide ? 3 : 2
    let lines = sweep.lines
    let rows = stride(from: 0, to: lines.count, by: columns).map {
      Array(lines[$0..<min($0 + columns, lines.count)])
    }
    let spare = columns - (rows.last?.count ?? columns)
    let gap = wide ? Theme.Fathom.six : Theme.Fathom.four
    return Grid(alignment: .leading, horizontalSpacing: gap, verticalSpacing: 0) {
      ForEach(rows.indices, id: \.self) { index in
        GridRow {
          ForEach(rows[index]) { cell($0) }
          if index == rows.count - 1, spare > 0 { purgeable.gridCellColumns(spare) }
        }
      }
      if spare == 0 { GridRow { purgeable.gridCellColumns(columns) } }
    }
  }
  private func cell(_ line: Sweep.Line) -> some View {
    HStack(spacing: Theme.Fathom.two) {
      if let group = line.group, sweep.cardTick(group) != nil {
        SweepTick(store: store, sweep: sweep, group: group, rows: nil)
      } else {
        Color.clear.frame(width: 18, height: 18)
      }
      // The name and the size open the page on this group: a group without a tick is no
      // dead end.
      Button {
        open(line.id)
      } label: {
        HStack(spacing: Theme.Fathom.two) {
          Text(line.title).font(Theme.body).foregroundStyle(Theme.foam).lineLimit(1)
          Spacer(minLength: Theme.Fathom.two)
          size(line)
        }
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain).help("Открыть: " + line.title)
      .accessibilityElement(children: .combine)
      .accessibilityLabel("Открыть: " + line.title)
      .accessibilityHint("Откроет эту группу на странице быстрой очистки")
      .accessibilityIdentifier("sweep-open-" + line.id)
    }
    .frame(maxWidth: .infinity, minHeight: 32)
  }
  @ViewBuilder private func size(_ line: Sweep.Line) -> some View {
    if let group = line.group {
      if group.unasked {
        Text("не проверялось").font(Theme.note).foregroundStyle(Theme.mist)
      } else if let closed = group.closed, group.rows.isEmpty {
        Text(closed).font(Theme.note).foregroundStyle(Theme.amber)
      } else {
        let quiet = !group.rows.contains { sweep.ticked.contains($0.id) }
        Text(Sweep.size(sweep.shown(group))).font(Theme.sounding(13, .medium))
          .foregroundStyle(quiet ? Theme.spray : Theme.foam)
      }
    } else if let counted = line.counted {
      Text(Sweep.size(counted == 0 ? nil : counted)).font(Theme.sounding(13, .medium))
        .foregroundStyle(Theme.spray)
    } else {
      Text("считаем…").font(Theme.note).foregroundStyle(Theme.mist)
    }
  }
  @ViewBuilder private var purgeable: some View {
    if let bytes = sweep.purgeable, bytes > 0, !sweep.sweeping {
      Text("Очищаемое место macOS · " + Finding.format(bytes) + ". Система освободит его сама.")
        .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(2)
        .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
    }
  }
  private func open(_ group: String?) { go(Self.opening(group, sweep: sweep)) }
  /// Where a press on «Подробнее» or on a group's cell leads: the page, on that group.
  static func opening(_ group: String?, sweep: Sweep) -> Navigation {
    if let group { sweep.focus = group }
    return Navigation(route: .sweep)
  }
}
