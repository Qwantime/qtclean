import SwiftUI

/// The one action of the quick clean, on the card and in the deck: it names what goes at
/// once, and shows that the engine is at work while it takes the rows.
struct SweepButton: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  let id: String

  var body: some View {
    if sweep.taking {
      HStack(spacing: Theme.Fathom.two) {
        ProgressView().controlSize(.small)
        Text("Освобождаем…").font(Theme.action).foregroundStyle(Theme.spray)
      }
      .frame(height: Theme.Size.pill).accessibilityElement(children: .combine)
    } else {
      InventoryControl(
        kind: .confirmation(destructive: sweep.emptying != nil), title: title, identifier: id,
        enabled: store.busy == nil && !sweep.sweeping && !sweep.taking && !sweep.take.isEmpty
      ) { store.freeSweep() }
      .fixedSize()
    }
  }
  private var title: String {
    if sweep.now > 0 { return "Освободить " + Finding.format(sweep.now) }
    if sweep.later > 0 { return "В Корзину " + Finding.format(sweep.later) }
    return "Освободить"
  }
}

/// A group's tick. On the card (`rows` nil) it switches between nothing and the safe set; on
/// the page it stands for the rows the search shows, less what runs.
struct SweepTick: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  let group: SweepGroup
  let rows: [SweepRow]?

  var body: some View {
    let tick = rows.map { sweep.pageTick(group, rows: $0) } ?? sweep.cardTick(group)
    InventoryControl(
      kind: .checkbox(tick == .full), title: "Отметить: " + group.title,
      identifier: "sweep-group-" + group.id,
      enabled: store.busy == nil && !sweep.sweeping && !sweep.taking && tick != nil,
      mixed: tick == .part
    ) {
      if let rows { sweep.pageToggle(group, rows: rows) } else { sweep.cardToggle(group) }
    }
    .fixedSize()
  }
}

/// One object of a group: its tick, what it is, where it lies, its date and its size.
struct SweepRowView: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  let group: SweepGroup
  let row: SweepRow
  let inspect: (Finding) -> Void

  var body: some View {
    let title = store.sweepTitle(row, in: group)
    let finding = store.sweepFinding(row, in: group)
    let note = sweep.note(row, in: group)
    HStack(spacing: Theme.Fathom.three) {
      if sweep.can(row, in: group) {
        InventoryControl(
          kind: .checkbox(sweep.ticked.contains(row.id)),
          title: "Отметить: " + title + (note.map { ", " + $0 } ?? ""),
          identifier: "sweep-row-" + row.id,
          enabled: store.busy == nil && !sweep.sweeping && !sweep.taking
        ) { sweep.toggle(row) }
        .fixedSize()
      } else {
        Image(systemName: row.unasked ? "questionmark.folder" : "lock").font(.system(size: 11))
          .foregroundStyle(Theme.murk).frame(width: 18)
          .accessibilityLabel(row.unasked ? "Не проверялось" : "Остаётся на месте")
      }
      mark(finding)
      VStack(alignment: .leading, spacing: 1) {
        Text(title).font(Theme.body).lineLimit(1)
          .foregroundStyle(row.free ? Theme.foam : Theme.spray)
        if row.free, row.path.isEmpty {
          // An object without a place on disk has no path line.
          if let note { Text(note).font(Theme.note).foregroundStyle(Theme.spray).lineLimit(1) }
        } else if row.free {
          // The note keeps its words: the path is what gets cut.
          HStack(spacing: 0) {
            if let note {
              Text(note + " · ").foregroundStyle(
                note == "приложение запущено" ? Theme.amber : Theme.spray
              )
              .lineLimit(1).fixedSize().layoutPriority(1)
            }
            Text((row.path as NSString).abbreviatingWithTildeInPath).foregroundStyle(Theme.mist)
              .lineLimit(1).truncationMode(.middle)
          }
          .font(Theme.note)
        } else {
          Text(note ?? "").font(Theme.note).foregroundStyle(Theme.spray).lineLimit(2)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      if let at = row.changedAt {
        Text(Self.day(at)).font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
          .lineLimit(1)
      }
      Text(Sweep.size(row.bytes)).font(Theme.sounding(13, .medium))
        .foregroundStyle(row.free ? Theme.foam : Theme.spray).lineLimit(1)
        .frame(minWidth: 66, alignment: .trailing)
      if let finding {
        Button {
          inspect(finding)
        } label: {
          Image(systemName: "info.circle")
        }
        .buttonStyle(.icon).help("Основания и связи")
        .accessibilityLabel("Сведения о " + finding.title)
        .accessibilityIdentifier("sweep-info-" + row.id)
      }
    }
    .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row).rowGround()
    .help(row.path.isEmpty ? row.name : row.path)
  }
  /// The application's own icon when the system knows it, else the mark of the group.
  @ViewBuilder private func mark(_ finding: Finding?) -> some View {
    if let icon = group.ofApps ? sweep.owner(row)?.app.icon : nil {
      Image(nsImage: icon).resizable().interpolation(.high)
        .frame(width: Theme.Size.tile, height: Theme.Size.tile)
    } else if let finding {
      Tile(icon: finding.group.icon, tint: finding.group.tone)
    } else {
      Tile(icon: group.icon, tint: group.tint)
    }
  }
  /// "12 дек.", with the year when it is not this one.
  static func day(_ at: Double) -> String {
    let date = Date(timeIntervalSince1970: at)
    let thisYear = Calendar.current.isDate(date, equalTo: Date(), toGranularity: .year)
    let style = Date.FormatStyle.dateTime.day().month(.abbreviated)
    return date.formatted((thisYear ? style : style.year()).locale(Wording.locale))
  }
}

/// A sentence the engine said about a run or a look, in the place the owner pressed.
struct SweepWarning: View {
  let text: String
  var retry: (() -> Void)? = nil

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
      Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Theme.amber)
      Text(text).foregroundStyle(Theme.foam).fixedSize(horizontal: false, vertical: true)
        .textSelection(.enabled)
      if let retry {
        Button("Повторить", action: retry).buttonStyle(.inline)
          .accessibilityIdentifier("sweep-retry")
      }
    }
    .font(Theme.note)
  }
}

/// Places the engine could not read, each sentence once with the groups it concerns. The way
/// to the access settings is offered only when macOS refused: it opens nothing else.
struct SweepDenials: View {
  @ObservedObject var sweep: Sweep
  var only: SweepGroup? = nil

  var body: some View {
    let denials = sweep.denials.filter { only == nil || $0.groups.contains(only!.title) }
    ForEach(denials, id: \.sentence) { denial in
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
        Image(systemName: denial.privacy ? "lock.shield" : "exclamationmark.triangle")
          .foregroundStyle(Theme.amber)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text((only == nil ? denial.groups.joined(separator: ", ") + ": " : "") + denial.sentence)
            .foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
          if denial.privacy {
            Button("Открыть настройки доступа") { DiskAccess.openSettings() }.buttonStyle(.inline)
              .accessibilityIdentifier("sweep-access")
          }
        }
      }
      .font(Theme.note)
    }
  }
}

/// Groups a quiet look left unread, and the owner's way to have them looked at: macOS may ask
/// once for each folder.
struct SweepUnasked: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  var only: SweepGroup? = nil

  var body: some View {
    let titles = only.map { $0.unasked ? [$0.title] : [] } ?? sweep.unasked
    if !titles.isEmpty, !sweep.sweeping {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
        Image(systemName: "questionmark.folder").foregroundStyle(Theme.mist)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text(
            titles.joined(separator: ", ")
              + (titles.count > 1 ? ": не проверялись." : ": не проверялось.")
              + " macOS спросит разрешение заглянуть в эти папки."
          )
          .foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
          Button("Проверить", action: store.sweepAsk).buttonStyle(.inline)
            .disabled(store.busy != nil || sweep.taking).accessibilityIdentifier("sweep-ask")
        }
      }
      .font(Theme.note)
    }
  }
}
