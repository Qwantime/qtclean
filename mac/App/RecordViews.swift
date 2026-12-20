import SwiftUI

/// The run of a record: the steps as they come, the model's calls, and the time.
struct RecordProgress: View {
  let sheet: Records.Sheet

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      TimelineView(.periodic(from: sheet.began ?? Date(), by: 1)) { context in
        let began = sheet.began ?? context.date
        Text("Идёт " + RecordWords.time(context.date.timeIntervalSince(began)))
          .font(Theme.strong).monospacedDigit()
      }
      ProgressView().progressViewStyle(.linear).tint(Theme.current)
      ForEach(Array(sheet.steps.enumerated()), id: \.offset) { index, step in
        let current = index == sheet.steps.count - 1
        HStack(spacing: Theme.Fathom.two) {
          if current {
            ProgressView().controlSize(.small).frame(width: 16)
          } else {
            Image(systemName: "checkmark").font(.system(size: 10, weight: .semibold))
              .foregroundStyle(Theme.kelp).frame(width: 16)
          }
          Text(Self.word(step, sheet)).font(Theme.body)
            .foregroundStyle(current ? Theme.foam : Theme.spray)
        }
      }
      if sheet.steps.isEmpty {
        Text("Движок готовит то, что QtArchitect прочтёт.").font(Theme.note)
          .foregroundStyle(Theme.mist)
      }
    }
  }
  /// «Модель читает: 12 обращений», and how long it has waited for an answer.
  static func word(_ step: String, _ sheet: Records.Sheet) -> String {
    guard step == "Модель читает" else { return step }
    var word = step
    if sheet.tools > 0 {
      word += ": \(sheet.tools) " + numberWord(sheet.tools, "обращение", "обращения", "обращений")
    }
    if let waited = sheet.waited, let seconds = Double(waited) {
      word += ", ждёт ответа " + RecordWords.time(seconds)
    }
    return word
  }
}

/// The record: its title, the state in words, its statements, cards, time and cost; a partial
/// one says so in amber.
struct RecordDone: View {
  let result: RecordResult
  /// A record the project had, shown by «Только запись» rather than made again.
  let kept: Bool
  let sheet: Records.Sheet

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Label(
        kept ? "Записка уже есть, она новее последних изменений" : "Записка составлена",
        systemImage: "checkmark.circle"
      )
      .font(Theme.strong).foregroundStyle(Theme.kelp)
      Text(RecordWords.line(result.title) ?? "Записка").font(Theme.heading)
        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
      ForEach(Self.figures(result, sheet), id: \.self) { line in
        Text(line).font(Theme.body).foregroundStyle(Theme.spray)
      }
      if result.partial == true {
        Label(Self.partial(result), systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
      }
      if let file = result.file {
        Text((file as NSString).abbreviatingWithTildeInPath).font(Theme.path)
          .foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
      }
      if let warning = RecordWords.line(result.warning) {
        Text(warning).font(Theme.note).foregroundStyle(Theme.mist)
          .fixedSize(horizontal: false, vertical: true)
      }
    }
  }
  /// The state, the statements, the cards, the time and the cost, each when it is known.
  static func figures(_ result: RecordResult, _ sheet: Records.Sheet) -> [String] {
    var lines: [String] = []
    if let state = RecordWords.state(result.state) { lines.append("Проект: " + state) }
    if let said = RecordWords.statements(
      kept: result.kept, dropped: result.dropped, assumed: result.assumed)
    {
      lines.append(said)
    }
    var tail: [String] = []
    if let cards = RecordWords.cards(result.cards) { tail.append(cards) }
    let seconds =
      result.usage?.seconds ?? sheet.began.flatMap { began in
        sheet.ended.map { $0.timeIntervalSince(began) }
      }
    if let seconds { tail.append(RecordWords.time(seconds)) }
    if let cost = result.usage?.costUsd { tail.append(UsageLedger.money(cost)) }
    if !tail.isEmpty { lines.append(tail.joined(separator: " · ")) }
    return lines
  }
  /// What a partial record lacks, and what to do before the project goes.
  static func partial(_ result: RecordResult) -> String {
    let dropped = result.dropped ?? 0
    let lost =
      dropped > 0
      ? "отброшено \(dropped) " + numberWord(dropped, "утверждение", "утверждения", "утверждений")
        + " без подтверждённой ссылки" : "часть материалов осталась непрочитанной"
    return "Записка неполная: " + lost
      + ". Прочтите её, прежде чем убирать проект; убрать его можно кнопкой «Убрать целиком…» на разборе."
  }
}

/// QtArchitect is not found: what is missing, how to build it, and where to point the app.
struct RecordMissing: View {
  @ObservedObject var records: Records

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Label("QtArchitect не найден", systemImage: "questionmark.app").font(Theme.strong)
        .foregroundStyle(Theme.amber)
      Text(
        "Записку пишет отдельная программа QtArchitect. Соберите её в папке её исходников и укажите, где она лежит, если она не в ~/.cargo/bin:"
      )
      .font(Theme.body).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      Text("cargo install --path <папка QtArchitect>").font(Theme.path).textSelection(.enabled)
        .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.one)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.pebble))
      if let failure = records.probeFailure {
        Label(failure, systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
      }
    }
  }
}
