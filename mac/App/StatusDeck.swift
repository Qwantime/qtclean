import SwiftUI

/// The bottom of every page: the waterline, the figures of the moment and the one primary
/// action. During a cleanup it shows the progress instead.
struct StatusDeck: View {
  @ObservedObject var store: Store
  @ObservedObject var soundings: Soundings
  @ObservedObject var asks: AgentAsks
  /// The project whose terminal is on screen and shows its own request.
  let onScreen: String?
  let open: (String) -> Void
  /// On a page of the owner's own files the deck speaks of what is chosen there.
  var files: FileHunt.Kind? = nil
  /// On the quick clean's page the deck speaks of what is ticked there.
  var sweep = false
  /// On a project's board the deck speaks of what is ticked there.
  var board: Project? = nil
  @State private var showWarnings = false
  @State private var showHistory = false
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let asking = store.index.projects.filter { asks.waiting[$0.id] != nil && $0.id != onScreen }
    VStack(spacing: 0) {
      if !asking.isEmpty {
        // An agent in a terminal that is not on screen waits for an answer.
        Seam()
        HStack(spacing: Theme.Fathom.two) {
          Image(systemName: "exclamationmark.bubble.fill").font(.system(size: 11))
            .foregroundStyle(Theme.amber)
          Text("Агент ждёт ответа:").font(Theme.note).foregroundStyle(Theme.foam)
          ForEach(asking) { project in
            Button(project.name) { open(project.id) }.buttonStyle(.inline).font(Theme.label)
              .help("Открыть проект и ответить")
          }
          Spacer()
        }
        .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two).background(
          Theme.amber.opacity(0.10)
        )
        .transition(.opacity)
      }
      if let message = store.message, store.progress == nil {
        Seam()
        HStack(spacing: Theme.Fathom.two) {
          Text(message).font(Theme.note).foregroundStyle(Theme.spray).lineLimit(2)
          Spacer()
          Button {
            store.message = nil
          } label: {
            Image(systemName: "xmark").font(.system(size: 10, weight: .semibold))
          }
          .buttonStyle(.plain).foregroundStyle(Theme.mist).accessibilityLabel("Скрыть сообщение")
        }
        .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two).background(
          Theme.trench
        )
        .transition(.opacity)
      }
      Seam()
      Group {
        if let progress = store.progress {
          running(progress).transition(.opacity)
        } else if let files {
          fileFigures(files).transition(.opacity)
        } else if sweep {
          SweepDeck(store: store, sweep: store.sweep) { waterline(store.depths, words: $0) }
            .transition(.opacity)
        } else if let board {
          boardFigures(board).transition(.opacity)
        } else {
          figures.transition(.opacity)
        }
      }
      .padding(.horizontal, Theme.Fathom.four).frame(height: Theme.Size.deck)
    }
    .background(Theme.abyss)
    .animation(reduce ? nil : Theme.Motion.ebb, value: store.progress != nil)
    .animation(reduce ? nil : Theme.Motion.ebb, value: store.message)
    .animation(reduce ? nil : Theme.Motion.ebb, value: asking.map(\.id))
    .sheet(isPresented: $showHistory) { HistorySheet(store: store) }
  }

  /// The deck gives up its quieter parts one by one as the window narrows. The selection
  /// and its confirmation stay to the last.
  private var figures: some View {
    let chosen = !store.picks.isEmpty
    return HStack(spacing: Theme.Fathom.three) {
      ViewThatFits(in: .horizontal) {
        ForEach([5, 4, 3, 2, 1, 0], id: \.self) { detail in cluster(detail) }
      }
      InventoryControl(
        kind: .confirmation(destructive: store.picks.values.contains { $0.method != .trash }),
        title: chosen ? store.confirmationTitle : "Очистить выбранное",
        identifier: "confirm-selection", enabled: store.busy == nil && chosen,
        action: store.confirmSelection
      )
      .fixedSize()
    }
    .animation(reduce ? nil : Theme.Motion.ebb, value: chosen)
  }
  private func cluster(_ detail: Int) -> some View {
    let depths = store.depths
    let chosen = !store.picks.isEmpty
    return HStack(spacing: Theme.Fathom.three) {
      if detail >= 1 {
        waterline(depths, words: detail >= 2).frame(
          width: detail >= 3 ? 196 : detail == 2 ? 148 : 64)
        Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
      }
      if chosen {
        let known = store.picks.values.compactMap(\.bytes)
        figure(caption: store.selectionEffects, rigid: detail > 0) {
          Text("\(store.picks.count)").font(Theme.sounding(26)).contentTransition(.numericText())
          Text("·").font(Theme.sounding(26)).foregroundStyle(Theme.murk)
          if known.isEmpty {
            Text("размер не определён").font(Theme.strong).foregroundStyle(Theme.spray)
          } else {
            Sounding(bytes: known.reduce(0, +), size: 26)
            Text(known.count < store.picks.count ? "+ выбрано" : "выбрано").font(Theme.note)
              .foregroundStyle(Theme.spray)
          }
        }
      } else {
        figure(caption: store.report == nil ? "хвосты покажет проверка" : "найдено", rigid: true) {
          Sounding(bytes: store.report == nil ? nil : depths.found, size: 26, tint: Theme.sand)
        }
      }
      if store.report != nil, detail >= (chosen ? 4 : 2) {
        Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
        figure(caption: chosen ? "можно вернуть" : "можно вернуть сейчас", rigid: true) {
          Sounding(bytes: depths.ready, size: 26, tint: Theme.shell)
        }
      }
      Spacer(minLength: 0)
      if detail >= 5, soundings.spentToday > 0 {
        // The agent's mark stands for the word: the figure has to fit beside the numerals.
        Label("сегодня " + UsageLedger.money(soundings.spentToday), systemImage: "text.bubble")
          .font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist).lineLimit(1)
          .help("Расход агента за сегодня по прайс-листу API. Подробности в настройках.")
          .accessibilityLabel(
            "Расход агента за сегодня: " + UsageLedger.money(soundings.spentToday))
      }
      HStack(spacing: Theme.Fathom.one) {
        if detail >= 2 { quietButtons }
        if chosen {
          Button {
            store.reviewing = true
          } label: {
            Image(systemName: "list.bullet.rectangle")
          }
          .buttonStyle(.icon).help("Посмотреть выбранные объекты")
          .accessibilityLabel("Посмотреть выбор")
        }
      }
      if chosen {
        Button {
          store.prepareAgent()
        } label: {
          if detail >= 3 {
            Label("Очистить с \(AgentClient.name)…", systemImage: "text.bubble")
          } else {
            Image(systemName: "text.bubble")
          }
        }
        .buttonStyle(.quiet).disabled(store.busy != nil).help("Очистить с \(AgentClient.name)…")
        .accessibilityLabel("Очистить с \(AgentClient.name)…")
      }
    }
  }
  /// The files chosen on a page of the owner's own files, and the one action for them.
  private func fileFigures(_ kind: FileHunt.Kind) -> some View {
    let moves = store.files.moves(kind)
    let total = kind == .large ? store.files.large?.total : store.files.copies?.wasted
    return HStack(spacing: Theme.Fathom.three) {
      ViewThatFits(in: .horizontal) {
        ForEach([2, 1, 0], id: \.self) { detail in
          HStack(spacing: Theme.Fathom.three) {
            if detail >= 1 {
              waterline(store.depths, words: detail >= 2).frame(width: detail >= 2 ? 196 : 64)
              Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
            }
            figure(caption: moves.isEmpty ? "ничего не выбрано" : "выбрано", rigid: true) {
              Text("\(moves.count)").font(Theme.sounding(26)).contentTransition(.numericText())
              if !moves.isEmpty {
                Text("·").font(Theme.sounding(26)).foregroundStyle(Theme.murk)
                Sounding(bytes: moves.map(\.bytes).reduce(0, +), size: 26)
              }
            }
            if let total, detail >= 1 {
              Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
              figure(caption: kind == .large ? "найдено" : "лишние копии", rigid: true) {
                Sounding(bytes: total, size: 26, tint: Theme.shell)
              }
            }
            Spacer(minLength: 0)
          }
        }
      }
      InventoryControl(
        kind: .confirmation(destructive: false), title: "В Корзину",
        identifier: "confirm-files", enabled: store.busy == nil && !moves.isEmpty
      ) { store.recycleFiles(kind) }
      .fixedSize()
    }
  }
  /// The disk in one line: how much is free, and the waterline under the words.
  func waterline(_ depths: Depths, words: Bool) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      if !words {
        EmptyView()
      } else if let disk = depths.disk {
        (Text("Свободно ").foregroundStyle(Theme.mist)
          + Text(Finding.format(disk.free)).foregroundStyle(
            depths.nearlyFull ? Theme.coral : Theme.foam
          ).fontWeight(.medium)
          + Text(" из " + Finding.format(disk.total)).foregroundStyle(Theme.mist))
          .font(Theme.note).monospacedDigit().lineLimit(1)
      } else {
        Text("Диск не измерен").font(Theme.note).foregroundStyle(Theme.mist)
      }
      Strand(level: depths.level, scanning: store.busy == "Идёт проверка")
        .animation(reduce ? nil : Theme.Motion.settle, value: depths.level)
    }
    .help(
      depths.disk.map {
        "Свободно \(Finding.format($0.free)) из \(Finding.format($0.total)). Песок: найденные хвосты."
      } ?? "")
  }
  /// The journal of the last cleanup and the limits of the check.
  @ViewBuilder private var quietButtons: some View {
    if !store.history.isEmpty {
      Button {
        showHistory = true
      } label: {
        Image(systemName: "clock.arrow.circlepath")
      }
      .buttonStyle(.icon).help("Журнал последней очистки")
      .accessibilityLabel("Журнал последней очистки")
    }
    if let warnings = store.report?.warnings, !warnings.isEmpty {
      Button {
        showWarnings.toggle()
      } label: {
        Image(systemName: "info.circle")
      }
      .buttonStyle(.icon).help("Область и ограничения проверки")
      .accessibilityLabel("Область и ограничения проверки")
      .popover(isPresented: $showWarnings) {
        VStack(alignment: .leading, spacing: Theme.Fathom.two) {
          ForEach(warnings, id: \.self) { Text($0).font(Theme.body) }
        }
        .padding(Theme.Fathom.four).frame(width: 320).popoverGround()
      }
    }
  }
  /// A large figure over one quiet line that says what it measures.
  func figure(caption: String, rigid: Bool, @ViewBuilder _ value: () -> some View)
    -> some View
  {
    VStack(alignment: .leading, spacing: 1) {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) { value() }
      Text(caption).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
    }
    .fixedSize(horizontal: rigid, vertical: false)
  }
  private func running(_ progress: (done: Int, total: Int, name: String)) -> some View {
    HStack(spacing: Theme.Fathom.four) {
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text("Очистка · \(progress.done) из \(progress.total)").font(Theme.sounding(13))
          Text(progress.name).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
            .truncationMode(.middle)
        }
        ProgressView(value: Double(progress.done), total: Double(progress.total))
          .progressViewStyle(.linear).tint(Theme.current)
          .animation(reduce ? nil : Theme.Motion.ebb, value: progress.done)
      }
      Button(store.stopping ? "Останавливаем…" : "Остановить после объекта") {
        store.stopping = true
      }
      .buttonStyle(.quiet).disabled(store.stopping)
    }
  }
}
