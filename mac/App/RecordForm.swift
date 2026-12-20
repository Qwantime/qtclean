import SwiftUI

/// What QtArchitect will read, the session logs the survey says a record would get, the
/// model and effort the owner picks for records, and where records go.
struct RecordForm: View {
  @ObservedObject var store: Store
  @ObservedObject var records: Records
  let sheet: Records.Sheet

  var body: some View {
    let survey = store.board.desks[sheet.project.id]?.survey
    // A survey read anew hides the logs line: until it answers, the tick counts as off.
    let reading = store.board.desks[sheet.project.id]?.reading == true
    let logs = reading ? nil : survey?.logs
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      if let note = sheet.note {
        Label(note, systemImage: "info.circle").font(Theme.note).foregroundStyle(Theme.amber)
          .fixedSize(horizontal: false, vertical: true)
      }
      SectionLabel("Что прочтёт QtArchitect")
      ForEach(Array(Self.lines(survey).enumerated()), id: \.offset) { _, line in
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text(line.title).font(Theme.body)
          Spacer(minLength: Theme.Fathom.two)
          Text(line.detail).font(Theme.note).foregroundStyle(Theme.mist).monospacedDigit()
        }
        Seam()
      }
      if reading {
        Label("Разбор проекта читается заново…", systemImage: "hourglass").font(Theme.note)
          .foregroundStyle(Theme.mist).padding(.vertical, Theme.Fathom.two)
      } else if let line = Self.sessions(logs) {
        SettingRow(
          title: line,
          note: "Из журналов читаются только ваши реплики и итоговые ответы агента. Секреты вырезаются."
        ) {
          Toggle(
            "Журналы сессий агентов",
            isOn: Binding(get: { sheet.sessions }, set: { records.setSessions($0) })
          )
          .labelsHidden().toggleStyle(.switch).tint(Theme.kelp).controlSize(.small)
          .accessibilityIdentifier("record-sessions")
        }
      } else {
        Text("Журналов сессий, которые можно дать записке, у проекта нет.").font(Theme.note)
          .foregroundStyle(Theme.mist).padding(.vertical, Theme.Fathom.two)
      }
      Seam()
      pickers.padding(.top, Theme.Fathom.two)
      if let shelf = records.shelf {
        Text("Записка ляжет в " + (shelf as NSString).abbreviatingWithTildeInPath)
          .font(Theme.note).foregroundStyle(Theme.spray).textSelection(.enabled)
          .fixedSize(horizontal: false, vertical: true)
      }
      if let warning = RecordWords.line(records.probe?.warning) {
        Text(warning).font(Theme.note).foregroundStyle(Theme.mist)
          .fixedSize(horizontal: false, vertical: true)
      }
    }
  }
  /// The model and effort of records, kept apart from the agent's; what they show is sent.
  private var pickers: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack(spacing: Theme.Fathom.three) {
        Text("Модель").font(Theme.strong).frame(width: 64, alignment: .leading)
        Segments(
          label: "Модель записки", options: Records.models(sheet.provider).map { ($0, $0) },
          selection: Binding(get: { sheet.model }, set: { records.pick(model: $0) }))
        Spacer(minLength: 0)
      }
      .accessibilityIdentifier("record-model")
      HStack(spacing: Theme.Fathom.three) {
        Text("Усилие").font(Theme.strong).frame(width: 64, alignment: .leading)
        Segments(
          label: "Усилие записки", options: ["low", "medium", "high", "xhigh"].map { ($0, $0) },
          selection: Binding(get: { sheet.effort }, set: { records.pick(effort: $0) }))
        Spacer(minLength: 0)
      }
      .accessibilityIdentifier("record-effort")
      Text(
        "Sonnet на среднем усилии: около минуты и $0,3–0,4 на проект с журналами. Модель сильнее читает внимательнее и стоит дороже."
      )
      .font(Theme.note).foregroundStyle(Theme.mist).fixedSize(horizontal: false, vertical: true)
    }
  }
  /// The code under Git, the documents and notes, and the Git history, with what the survey
  /// knows of their size or count.
  static func lines(_ survey: Survey?) -> [(title: String, detail: String)] {
    let git = survey?.git?.repository == true
    let history = survey?.groups.first { $0.id == "history" }?.bytes
    let new = survey?.stays?.untracked?.count
    return [
      (git ? "Код под Git" : "Файлы проекта", survey?.stays?.bytes.map(Wording.size) ?? "—"),
      (
        "Документы и заметки, также игнорируемые и скрытые",
        new.map { "новых файлов: \($0)" } ?? "по папке проекта"
      ),
      ("История Git", git ? history.map(Wording.size) ?? "—" : "Git нет"),
    ]
  }
  /// The logs line as the survey counts what a record would get; `nil` when it gets none.
  static func sessions(_ logs: Survey.Logs?) -> String? {
    guard let count = logs?.count, count > 0 else { return nil }
    return "Журналы сессий агентов: \(count) " + numberWord(count, "журнал", "журнала", "журналов")
      + (logs?.bytes.map { ", " + Wording.size($0) } ?? "")
  }
}
