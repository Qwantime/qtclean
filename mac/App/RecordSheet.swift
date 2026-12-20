import AppKit
import SwiftUI

extension Store {
  /// The records ask the store for the scope of the moment, and settle a project recorded.
  func wireRecords() {
    records.scope = { [weak self] in try? self?.scopeArgs($0) }
    records.inventory = { [weak self] in try? self?.savedScope() }
    records.reading = { [weak self] in self?.board.desks[$0.id]?.reading == true }
    records.survey = { [weak self] in self?.board.desks[$0.id]?.survey }
    records.written = { [weak self] project in
      guard let self else { return }
      self.settled.recorded(project.id, survey: self.board.desks[project.id]?.survey)
      self.refreshBoard(project)
    }
  }
  /// «Записка…» and «Только запись» on the board and in the project's menu. «Только запись»
  /// reads the survey anew and judges the record only on that answer: a survey read before the
  /// press knows nothing of edits made since, as the board keeps one per inventory.
  func openRecord(_ project: Project, outcome: Bool = false) {
    guard boardIdle else { return }
    records.open(project, survey: board.desks[project.id]?.survey, outcome: outcome)
    guard outcome, let id = records.sheet?.id else { return }
    let before = board.desks[project.id]?.revision ?? 0
    let read = board.refresh(project)
    let pass = board.desks[project.id]?.pass
    Task {
      await read?.value
      let desk = board.desks[project.id]
      let answered =
        read != nil && desk?.pass == pass && desk?.failure == nil && (desk?.revision ?? 0) > before
      records.checked(answered ? desk?.survey : nil, for: id)
    }
  }
  /// The whole-project sheet after a record. It shows only on the board: when it is not shown
  /// within three seconds, or cannot be opened at all, the board is unlocked again and the
  /// owner is told where to find it.
  func handOver(_ project: Project) {
    let said =
      "Лист удаления проекта не открылся. Откройте его кнопкой «Убрать целиком…» на разборе."
    reviewWhole(project)
    guard let id = board.sheet?.id, board.sheet?.project.id == project.id else {
      message = said
      return
    }
    Task {
      for _ in 0..<60 where board.shown != id { try? await Task.sleep(for: .milliseconds(50)) }
      guard board.shown != id, board.sheet?.id == id, board.running == nil else { return }
      board.close()
      message = said
    }
  }
}

/// «Записка о проекте …»: what QtArchitect will read, the model and where records go; then the
/// steps as they come and a stop; then the record, or what stood in the way.
struct RecordSheetView: View {
  @ObservedObject var store: Store
  @ObservedObject var records: Records

  var body: some View {
    if let sheet = records.sheet {
      SheetFrame(title: "Записка о проекте " + sheet.project.name, note: note(sheet)) {
        ScrollView {
          VStack(alignment: .leading, spacing: Theme.Fathom.two) { content(sheet) }
            .padding(Theme.Fathom.five).frame(maxWidth: .infinity, alignment: .leading)
        }
      } actions: {
        RecordActions(store: store, records: records, sheet: sheet)
      }
      .frame(minWidth: 560, idealWidth: 620, maxWidth: 900, minHeight: 520, idealHeight: 580)
      // A run is not left behind by Escape: it ends with its outcome in this sheet.
      .interactiveDismissDisabled(sheet.phase == .running)
    }
  }
  private var missing: Bool { records.probe?.found == false }
  private func note(_ sheet: Records.Sheet) -> String? {
    switch sheet.phase {
    case .form:
      missing
        ? nil
        : "QtArchitect прочтёт проект и напишет одну записку, в которой у каждого утверждения есть ссылка."
    case .running: "QtArchitect читает проект. Записка появится, когда он закончит."
    default: nil
    }
  }
  @ViewBuilder private func content(_ sheet: Records.Sheet) -> some View {
    switch sheet.phase {
    case .checking:
      HStack(spacing: Theme.Fathom.two) {
        ProgressView().controlSize(.small)
        Text("Проверяем, менялся ли проект после записки…").font(Theme.body)
          .foregroundStyle(Theme.spray)
      }
    case .form where missing: RecordMissing(records: records)
    case .form: RecordForm(store: store, records: records, sheet: sheet)
    case .running: RecordProgress(sheet: sheet)
    case .done(let result, let kept): RecordDone(result: result, kept: kept, sheet: sheet)
    case .failed(let words):
      Label(words, systemImage: "exclamationmark.triangle").font(Theme.body)
        .foregroundStyle(Theme.amber).textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
    case .stopped:
      Label("Записка остановлена, ничего не записано.", systemImage: "stop.circle")
        .font(Theme.body).foregroundStyle(Theme.spray)
    }
  }
}

/// The sheet's buttons, by where the record stands.
struct RecordActions: View {
  @ObservedObject var store: Store
  @ObservedObject var records: Records
  let sheet: Records.Sheet

  var body: some View {
    Spacer()
    switch sheet.phase {
    case .running:
      Button("Остановить") { records.stop() }.buttonStyle(.quiet)
        .accessibilityIdentifier("record-stop")
    case .done(let result, _):
      if let file = result.file {
        Button("Открыть") { records.open(file: file) }.buttonStyle(.quiet)
          .accessibilityIdentifier("record-open")
        Button("Показать в Finder") { reveal(file) }.buttonStyle(.quiet)
          .accessibilityIdentifier("record-reveal")
      }
      if sheet.offersRemoval {
        Button("Убрать проект с этого Mac…") { records.leave(store) }.buttonStyle(.pill)
          .accessibilityIdentifier("record-remove")
      }
      Button("Готово") { records.close() }.buttonStyle(.quiet)
        .keyboardShortcut(.defaultAction).accessibilityIdentifier("record-done")
    default:
      Button("Отмена") { records.close() }.buttonStyle(.quiet)
        .keyboardShortcut(.cancelAction).accessibilityIdentifier("record-cancel")
      if sheet.phase == .form && records.probe?.found == false {
        Button("Выбрать программу…") { RecordSettings.pickProgram(records) }.buttonStyle(.pill)
          .accessibilityIdentifier("record-program")
      } else {
        // While the survey is read anew, the run waits for it.
        let reading = store.board.desks[sheet.project.id]?.reading == true
        Button(sheet.retries ? "Повторить" : "Составить") { records.start() }
          .buttonStyle(.pill)
          .disabled(
            records.probe?.found != true || store.busy != nil || reading
              || sheet.phase == .checking
          )
          .accessibilityIdentifier("record-start")
      }
    }
  }
}

/// Where the record's sheet is shown from, beside the window's other sheets. What it hands
/// over to opens once it is gone.
struct RecordSheetHost: View {
  @ObservedObject var store: Store
  @ObservedObject var records: Records
  var body: some View {
    Color.clear.frame(width: 0, height: 0).accessibilityHidden(true)
      .sheet(item: $records.sheet, onDismiss: { records.dismissed() }) { _ in
        RecordSheetView(store: store, records: records)
      }
  }
}

/// «Только запись», the fourth outcome: the record first, then the project may leave the Mac.
struct RecordOutcomeChip: View {
  @ObservedObject var store: Store
  let project: Project
  let advised: Bool
  var body: some View {
    InventoryControl(
      kind: .proposal(false), title: "Только запись", identifier: "board-record-only",
      enabled: store.boardIdle
    ) { store.openRecord(project, outcome: true) }
    .fixedSize().advised(advised)
    .help("Сначала записка о проекте, затем проект можно убрать с этого Mac.")
  }
}

/// «Записка…»: QtArchitect writes the record of the project.
struct RecordChip: View {
  @ObservedObject var store: Store
  let project: Project
  var body: some View {
    Button("Записка…") { store.openRecord(project) }.buttonStyle(.quiet)
      .disabled(!store.boardIdle).accessibilityIdentifier("board-record")
      .help("QtArchitect напишет записку о проекте со ссылками на код и историю.")
  }
}
