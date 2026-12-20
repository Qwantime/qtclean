import SwiftUI

/// «Разбор»: the project as a handful of groups with a tick each, the facts of Git, ready
/// outcomes and what stays, under the model's or the agent's proposal. The deck carries out
/// what is ticked after one confirmation of an exact plan.
struct BoardPage: View {
  @ObservedObject var store: Store
  @ObservedObject var board: Board
  @ObservedObject var asks: AgentAsks
  let project: Project
  let inspect: (Finding) -> Void
  /// Opens the project's terminal with a draft.
  var discuss: (TerminalDraft) -> Void = { _ in }
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let desk = board.desks[project.id]
    Group {
      if let desk, let survey = desk.survey {
        if survey.groups.allSatisfy(\.rows.isEmpty) {
          VStack(alignment: .leading, spacing: 0) {
            facts(survey, desk)
            settledLine
            nested(survey)
            EmptyNote(
              title: "Здесь только код и записи",
              text: "Движок не нашёл в проекте ничего, что можно убрать без вас.",
              icon: "checkmark.seal")
            keep(nil).padding(.bottom, Theme.Fathom.three)
            stays(survey)
          }
          .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
        } else {
          content(survey, desk)
        }
      } else if let failure = desk?.failure {
        VStack(spacing: Theme.Fathom.two) {
          EmptyNote(title: "Разбор недоступен", text: failure, icon: "exclamationmark.triangle")
          again.padding(.bottom, Theme.Fathom.six)
        }
      } else {
        EmptyNote(
          title: "Разбираем проект", text: "Движок читает папку проекта, Git и архив.",
          icon: "hourglass")
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .task(id: "\(project.id)/\(store.epoch)") { store.openBoard(project) }
    // Each new survey, and another model, looks at the quick look again.
    .task(id: "\(project.id)/\(desk?.revision ?? 0)/\(AgentClient.provider)/\(AgentClient.model)") {
      store.glance.open(project)
    }
    .onAppear { store.glance.enter(project.id) }
    .onDisappear { store.glance.leave(project.id) }
    .sheet(item: $board.sheet) { shown in
      PlanSheet(store: store, board: board).onAppear { board.shown = shown.id }
    }
  }

  private func content(_ survey: Survey, _ desk: Board.Desk) -> some View {
    let judgement = store.judgement(project)
    let proposal = judgement?.proposal
    return ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if let judgement {
          BoardJudgement(
            store: store, board: board, project: project, judgement: judgement, discuss: discuss
          )
          .padding(.bottom, Theme.Fathom.three)
        }
        facts(survey, desk)
        settledLine
        nested(survey)
        chips(survey, advised: proposal?.chip)
        if let note = board.lockNote(project.id) {
          Label(note, systemImage: "lock").font(Theme.note).foregroundStyle(Theme.amber)
            .padding(.top, Theme.Fathom.two)
        }
        if desk.dropped > 0 {
          Label(
            "Снято отметок: \(desk.dropped) — строки изменились", systemImage: "arrow.uturn.left"
          )
          .font(Theme.note).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.two)
        }
        // A reread that failed leaves the earlier survey on screen, and says so.
        if let failure = desk.failure {
          HStack(spacing: Theme.Fathom.three) {
            Label(failure, systemImage: "exclamationmark.triangle").font(Theme.note)
              .foregroundStyle(Theme.amber).textSelection(.enabled)
            again
          }
          .padding(.top, Theme.Fathom.two)
        }
        Color.clear.frame(height: Theme.Fathom.three)
        ForEach(BoardLine.lines(survey, desk)) { line in
          switch line {
          case .group(let group, let first):
            if !first { Seam() }
            BoardGroup(
              store: store, board: board, project: project, group: group, proposal: proposal)
          case .row(let row, let group, let depth):
            BoardRow(
              store: store, board: board, project: project, row: row, group: group, depth: depth,
              inspect: inspect, proposal: proposal)
          case .more(_, let text, let depth):
            Text(text).font(Theme.note).foregroundStyle(Theme.mist)
              .padding(
                .leading, Theme.Fathom.two * 4 + Theme.Size.control * 2 + 14 + CGFloat(depth) * 22
              )
              .padding(.vertical, Theme.Fathom.two)
          }
        }
        Seam().padding(.bottom, Theme.Fathom.three)
        stays(survey)
      }
      .padding(.horizontal, Theme.Fathom.six).padding(.top, Theme.Fathom.three)
      .padding(.bottom, Theme.Fathom.five).frame(maxWidth: 1040, alignment: .leading)
      .animation(reduce ? nil : Theme.Motion.ebb, value: desk.open)
    }
  }
  /// The facts of Git, and the board read again on a press.
  private func facts(_ survey: Survey, _ desk: Board.Desk) -> some View {
    HStack(spacing: Theme.Fathom.two) {
      Text(BoardText.facts(survey.git)).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
      Spacer(minLength: Theme.Fathom.two)
      if desk.reading {
        ProgressView().controlSize(.small)
      }
      Button {
        store.refreshBoard(project)
      } label: {
        Image(systemName: "arrow.clockwise")
      }
      .buttonStyle(.icon).disabled(desk.reading || !store.boardIdle)
      .help("Обновить разбор").accessibilityLabel("Обновить разбор")
      .accessibilityIdentifier("board-refresh")
    }
    .padding(.bottom, Theme.Fathom.two)
  }
  /// «Повторить» after a read of the board that failed.
  private var again: some View {
    Button("Повторить") { store.refreshBoard(project) }.buttonStyle(.quiet)
      .disabled(board.desks[project.id]?.reading == true)
      .accessibilityIdentifier("board-again")
  }
  private func stays(_ survey: Survey) -> some View {
    Text(BoardText.stays(survey.stays, git: survey.git)).font(Theme.note)
      .foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      .textSelection(.enabled)
  }
  /// The ready outcomes: «Сжать» and «Только код» tick their presets, «Убрать целиком…» asks
  /// the plan of the whole project, «Оставить как есть» settles it without a run. Each says
  /// what it would take; the one the model named is outlined.
  private func chips(_ survey: Survey, advised: String?) -> some View {
    let lit = board.active(project.id)
    let export = Button("Выгрузить…") { store.exportProject(project) }.buttonStyle(.quiet)
      .disabled(!store.boardIdle).accessibilityIdentifier("board-export")
      .help("Проект одним файлом под паролем, с заметкой рядом: его можно унести в облако.")
    let whole = Button("Убрать целиком…") { store.reviewWhole(project) }.buttonStyle(.quiet)
      .disabled(!store.boardIdle).accessibilityIdentifier("board-whole")
      .help("План удаления проекта целиком: что сохранить перед ним, затем папка, Docker и хвосты.")
      .advised(advised == "board-whole")
    let only = RecordOutcomeChip(
      store: store, project: project, advised: advised == "board-record-only")
    let record = RecordChip(store: store, project: project)
    return ViewThatFits(in: .horizontal) {
      HStack(spacing: Theme.Fathom.two) {
        chip(.squeeze, survey, lit).advised(advised == "board-preset-squeeze")
        chip(.code, survey, lit).advised(advised == "board-preset-code")
        only
        record
        export
        whole
        keep(advised)
      }
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        HStack(spacing: Theme.Fathom.two) {
          chip(.squeeze, survey, lit).advised(advised == "board-preset-squeeze")
          chip(.code, survey, lit).advised(advised == "board-preset-code")
          only
        }
        HStack(spacing: Theme.Fathom.two) {
          record
          export
          whole
          keep(advised)
        }
      }
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        HStack(spacing: Theme.Fathom.two) {
          chip(.squeeze, survey, lit).advised(advised == "board-preset-squeeze")
          chip(.code, survey, lit).advised(advised == "board-preset-code")
        }
        HStack(spacing: Theme.Fathom.two) {
          only
          record
        }
        HStack(spacing: Theme.Fathom.two) {
          export
          whole
          keep(advised)
        }
      }
    }
  }
  /// «Оставить как есть»: the project is settled without a run.
  private func keep(_ advised: String?) -> some View {
    Button("Оставить как есть") { store.keepProject(project) }.buttonStyle(.quiet)
      .disabled(!store.boardIdle).accessibilityIdentifier("board-keep")
      .help("Отметить проект разобранным, ничего не убирая.")
      .advised(advised == "board-keep")
  }
  /// «Разобран 19 дек.: сжат, освобождено 52,5 ГБ», and the way on.
  @ViewBuilder private var settledLine: some View {
    if let line = store.settled.line(project.id) {
      HStack(spacing: Theme.Fathom.three) {
        Label(line, systemImage: "checkmark.circle").font(Theme.note)
          .foregroundStyle(Theme.kelp).lineLimit(1)
        Button("Следующий проект") { store.walk() }.buttonStyle(.inline).font(Theme.label)
          .accessibilityIdentifier("board-next")
      }
      .padding(.bottom, Theme.Fathom.two)
    }
  }
  /// «Внутри ещё 3 проекта: они не посчитаны.»: the folder holds projects of its own.
  @ViewBuilder private func nested(_ survey: Survey) -> some View {
    if let line = BoardText.nested(survey.nested) {
      Label(line, systemImage: "folder").font(Theme.note).foregroundStyle(Theme.mist)
        .lineLimit(1).padding(.bottom, Theme.Fathom.two)
    }
  }
  private func chip(_ preset: Board.Preset, _ survey: Survey, _ lit: Board.Preset?) -> some View {
    let ids = survey.presets?.ids(preset) ?? []
    let name = preset == .squeeze ? "Сжать" : "Только код"
    return InventoryControl(
      kind: .proposal(lit == preset),
      title: ids.isEmpty ? name : name + " · " + Board.text(board.weigh(ids, in: project.id)),
      identifier: "board-preset-" + preset.rawValue, enabled: !ids.isEmpty && store.boardIdle
    ) {
      withAnimation(reduce ? nil : Theme.Motion.ebb) { board.choose(preset, in: project.id) }
    }
    .fixedSize()
    .help(
      preset == .squeeze
        ? "Отметить то, что вернёт сборка, установка или Git."
        : "Отметить всё, что движок отпускает, кроме кода и записей под Git.")
  }
}

/// One line of the board: a group, a row of it at its depth under its parent, or what a list
/// holds beyond the rows it shows. The lines are flat so that a long group stays lazy.
enum BoardLine: Identifiable {
  case group(Survey.Group, first: Bool)
  case row(Survey.Row, group: String, depth: Int)
  case more(String, text: String, depth: Int)
  var id: String {
    switch self {
    case .group(let group, _): "group/" + group.id
    case .row(let row, _, _): "row/" + row.id
    case .more(let id, _, _): "more/" + id
    }
  }
  /// The largest first, rows without a size last.
  static func ranked(_ rows: [Survey.Row]) -> [Survey.Row] {
    rows.sorted { ($0.bytes ?? -1, $1.title) > ($1.bytes ?? -1, $0.title) }
  }
  static func lines(_ survey: Survey, _ desk: Board.Desk) -> [BoardLine] {
    var lines: [BoardLine] = []
    var seen: Set<String> = []
    for (index, group) in survey.groups.enumerated() {
      lines.append(.group(group, first: index == 0))
      guard desk.open.contains(group.id) else { continue }
      let ids = Set(group.rows.map(\.id))
      func walk(_ rows: [Survey.Row], depth: Int) {
        for row in ranked(rows) where seen.insert(row.id).inserted {
          lines.append(.row(row, group: group.id, depth: depth))
          var children = group.rows.filter { $0.parent == row.id }
          let listing = desk.open.contains(row.id) ? desk.listings[row.id] : nil
          children += (listing?.rows ?? []).filter { !ids.contains($0.id) }
          walk(children, depth: depth + 1)
          if let more = listing?.more, let text = BoardText.more(more) {
            lines.append(.more(row.id, text: text, depth: depth + 1))
          }
        }
      }
      walk(group.rows.filter { $0.parent.map { !ids.contains($0) } ?? true }, depth: 0)
      if let more = group.more, let text = BoardText.more(more) {
        lines.append(.more(group.id, text: text, depth: 0))
      }
    }
    return lines
  }
}

extension StatusDeck {
  /// What is ticked on a project's board and the one action for it: the plan of exactly that.
  func boardFigures(_ project: Project) -> some View {
    let going = store.board.going(project.id)
    // The figure and the button say the same, «≥» included.
    let weight = going.weight
    return HStack(spacing: Theme.Fathom.three) {
      ViewThatFits(in: .horizontal) {
        ForEach([2, 1, 0], id: \.self) { detail in
          HStack(spacing: Theme.Fathom.three) {
            if detail >= 1 {
              waterline(store.depths, words: detail >= 2).frame(width: detail >= 2 ? 196 : 64)
              Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
            }
            figure(caption: going.count == 0 ? "ничего не отмечено" : "отмечено", rigid: true) {
              Text("\(going.count)").font(Theme.sounding(26)).contentTransition(.numericText())
              if going.count > 0, weight.bytes != nil || weight.partial {
                Text("·").font(Theme.sounding(26)).foregroundStyle(Theme.murk)
                if weight.partial { Text("≥").font(Theme.sounding(26)) }
                Sounding(bytes: weight.bytes, size: 26)
              }
            }
            Spacer(minLength: 0)
          }
        }
      }
      InventoryControl(
        kind: .confirmation(destructive: false),
        title: "Убрать выбранное" + (going.count == 0 ? "" : Board.suffix(weight)),
        identifier: "board-confirm", enabled: going.count > 0 && store.boardIdle
      ) { store.reviewBoard(project) }
      .fixedSize()
    }
  }
}

extension View {
  /// The outcome the model named: an outline in the accent around the control.
  func advised(_ on: Bool) -> some View {
    overlay {
      if on {
        RoundedRectangle(cornerRadius: Theme.Radius.stone + 3)
          .strokeBorder(Theme.current, lineWidth: 1.5).padding(-3).accessibilityHidden(true)
      }
    }
    .accessibilityHint(on ? "Советует модель" : "")
  }
}
