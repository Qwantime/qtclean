import SwiftUI

/// The plan of what is ticked, or of the whole project, before one confirmation: the owner's
/// checks' cautions, what stands in the way, the steps in the order they run, what stays and
/// why. Then the run and its receipt. It takes a plan, not a board, so both read the same.
struct PlanSheet: View {
  @ObservedObject var store: Store
  @ObservedObject var board: Board

  var body: some View {
    if let sheet = board.sheet {
      let run = board.running.flatMap { $0.sheet == sheet.id ? $0 : nil }
      SheetFrame(title: title(sheet), note: note(sheet)) {
        if let run {
          RunProgress(run: run, root: sheet.project.path).padding(Theme.Fathom.five)
        } else if let receipt = sheet.receipt {
          ScrollView {
            PlanReceipt(receipt: receipt, plan: sheet.plan, root: sheet.project.path)
              .padding(Theme.Fathom.five)
          }
        } else {
          ScrollView {
            plan(sheet).padding(.horizontal, Theme.Fathom.five).padding(.bottom, Theme.Fathom.four)
          }
        }
      } actions: {
        actions(sheet, run)
      }
      .frame(
        minWidth: 560, idealWidth: 620, maxWidth: 900, minHeight: 460, idealHeight: 600,
        maxHeight: 1000
      )
      // A run is not left behind by Escape: it ends with its receipt in this sheet.
      .interactiveDismissDisabled(run != nil)
    }
  }
  private func title(_ sheet: Board.Sheet) -> String {
    sheet.kind == .trim
      ? "Разбор проекта " + sheet.project.name : "Убрать проект " + sheet.project.name + " целиком"
  }
  /// The totals: what goes to the Trash, or what leaves the disk when not all of it goes there.
  private func note(_ sheet: Board.Sheet) -> String? {
    guard sheet.receipt == nil, let plan = sheet.plan else {
      return sheet.receipt == nil
        ? "Движок составляет план по тому, что есть на диске сейчас." : nil
    }
    return Self.totals(plan.cuts, weight: plan.weight)
  }
  /// A plan in one line: what goes to the Trash, or what leaves the disk when not all of it
  /// goes there, and how many steps.
  static func totals(_ cuts: [TrimPlan.Step], weight: Board.Weight) -> String {
    guard !cuts.isEmpty else { return "В плане нечего убирать." }
    let trash = cuts.filter { $0.trash == true }.count
    let steps = " · \(cuts.count) " + numberWord(cuts.count, "шаг", "шага", "шагов")
    guard weight.bytes != nil || weight.partial else {
      return "Сколько освободит хранилище Git, станет известно после шага" + steps
    }
    var line =
      (trash == cuts.count ? "В Корзину уйдёт " : "Освободится ") + Board.text(weight) + steps
    if trash < cuts.count { line += ", в Корзину из них \(trash)" }
    return line
  }

  /// How far the whole-project plan searched other projects' manifests, in one quiet line.
  static func checked(_ checked: TrimPlan.Checked?) -> String? {
    guard let count = checked?.manifests else { return nil }
    let verb = numberWord(count, "просмотрен", "просмотрено", "просмотрено")
    let noun = numberWord(count, "манифест", "манифеста", "манифестов")
    var line = "Зависимости: \(verb) \(count) \(noun) других проектов"
    if checked?.partial == true { line += "; опись охватила не все папки" }
    if let unread = checked?.unread, unread > 0 { line += "; не прочитано: \(unread)" }
    return line + "."
  }

  @ViewBuilder private func plan(_ sheet: Board.Sheet) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if sheet.kind == .trim {
        snapshot(sheet)
      } else {
        KeepChoice(board: board, sheet: sheet)
      }
      Seam()
      if let failure = sheet.failure {
        Label(failure, systemImage: "exclamationmark.triangle").font(Theme.body)
          .foregroundStyle(Theme.amber).textSelection(.enabled)
          .fixedSize(horizontal: false, vertical: true).padding(.top, Theme.Fathom.three)
      }
      if sheet.asking {
        HStack(spacing: Theme.Fathom.two) {
          ProgressView().controlSize(.small)
          Text("Движок составляет план…")
        }
        .font(Theme.body).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.four)
      } else if let plan = sheet.plan {
        if !plan.cautions.isEmpty {
          label("Обратите внимание")
          ForEach(plan.cautions, id: \.self) { caution in
            Label(caution, systemImage: "exclamationmark.triangle").font(Theme.note)
              .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
              .padding(.vertical, Theme.Fathom.half)
          }
        }
        if let line = Self.checked(plan.checked) {
          Text(line).font(Theme.note).foregroundStyle(Theme.spray)
            .fixedSize(horizontal: false, vertical: true).padding(.top, Theme.Fathom.three)
        }
        if !plan.blockers.isEmpty {
          label("Мешает")
          ForEach(Array(plan.blockers.enumerated()), id: \.offset) { _, blocker in
            Label {
              VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                Text(blocker.reason ?? "").font(Theme.body)
                Text(blocker.lift ?? "").font(Theme.note).foregroundStyle(Theme.spray)
              }
              .fixedSize(horizontal: false, vertical: true)
            } icon: {
              Image(systemName: "exclamationmark.triangle").foregroundStyle(Theme.amber)
            }
            .padding(.vertical, Theme.Fathom.one)
          }
        }
        label("Шаги по порядку")
        ForEach(Array(plan.steps.enumerated()), id: \.offset) { index, step in
          if index > 0 { Seam() }
          PlanLine.step(step, root: sheet.project.path)
        }
        if !plan.stays.isEmpty {
          label("Останется")
          ForEach(Array(plan.stays.enumerated()), id: \.offset) { index, stay in
            if index > 0 { Seam() }
            PlanLine(
              icon: "pin", tint: Theme.mist, kind: stay.kind,
              place: PlanLine.place(stay.name, root: sheet.project.path), note: stay.reason)
          }
        }
      }
    }
  }
  private func label(_ text: String) -> some View {
    SectionLabel(text).padding(.top, Theme.Fathom.four).padding(.bottom, Theme.Fathom.one)
  }
  /// «Сначала сохранить проект в архив». Changing it asks for the plan again.
  private func snapshot(_ sheet: Board.Sheet) -> some View {
    let ready = board.desks[sheet.project.id]?.survey?.archive?.configured == true
    return SettingRow(
      title: "Сначала сохранить проект в архив",
      note: ready
        ? "Снимок папки сохраняется и проверяется до первого шага. Сборки и зависимости в него не входят."
        : "Архив не настроен."
    ) {
      Toggle(
        "Сначала сохранить проект в архив",
        isOn: Binding(get: { sheet.snapshot }, set: { board.setSnapshot($0) })
      )
      .labelsHidden().toggleStyle(.switch).tint(Theme.kelp).controlSize(.small)
      .disabled(!ready || sheet.asking).accessibilityIdentifier("plan-snapshot")
    }
  }
  @ViewBuilder private func actions(_ sheet: Board.Sheet, _ run: Board.Run?) -> some View {
    Spacer()
    if let run, run.overdue {
      // The engine stayed silent past the grace after the stop: it may be ended outright.
      Button("Прервать сейчас") { board.abandon() }.buttonStyle(PillStyle(destructive: true))
        .accessibilityIdentifier("plan-abandon")
    } else if let run {
      // Offered through the whole run: during the snapshot nothing is removed, after it the
      // step in hand is finished first.
      Button(
        run.stopping
          ? "Останавливаем…" : run.inSnapshot ? "Остановить снимок" : "Остановить после этого шага"
      ) { board.stop() }
      .buttonStyle(.quiet).disabled(run.stopping).accessibilityIdentifier("plan-stop")
    } else if sheet.receipt != nil {
      // The walk through the projects goes on from the receipt.
      Button("Следующий проект") {
        board.close()
        store.walk()
      }
      .buttonStyle(.quiet).accessibilityIdentifier("plan-next")
      Button("Готово") { board.close() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
        .accessibilityIdentifier("plan-done")
    } else {
      Button("Отмена") { board.close() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        .accessibilityIdentifier("plan-cancel")
      // After a refusal, and once what stands in the way may have been lifted. While nobody
      // knows whether the archive is set up, the choice above offers «Повторить» itself.
      if (sheet.failure != nil || sheet.plan?.blockers.isEmpty == false) && !sheet.asking
        && KeepChoice.status(sheet) == nil
      {
        Button("Запросить план заново") { Task { await board.askAgain() } }.buttonStyle(.quiet)
          .disabled(store.busy != nil).accessibilityIdentifier("plan-again")
      }
      let cuts = sheet.plan?.cuts ?? []
      Button(Self.confirmation(sheet)) { store.confirmBoard() }
        .buttonStyle(
          PillStyle(destructive: sheet.keep == .nothing || !cuts.allSatisfy { $0.trash == true })
        )
        .disabled(!board.canConfirm(sheet) || store.busy != nil)
        .accessibilityIdentifier("plan-confirm")
    }
  }
  /// What the confirmation says: what the ticked rows free, or the whole project's choice.
  static func confirmation(_ sheet: Board.Sheet) -> String {
    if sheet.kind == .whole, let keep = sheet.keep { return keep.confirmation }
    return "Убрать" + (sheet.plan.map { Board.suffix($0.weight) } ?? "")
  }
}

/// The run while it goes: the snapshot's progress, then the step the engine is on.
struct RunProgress: View {
  let run: Board.Run
  let root: String
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
        Text(headline).font(Theme.strong).lineLimit(1).truncationMode(.middle)
        if run.inSnapshot, let step = run.saving {
          Text(step.subject + " · " + step.amount).font(Theme.note).monospacedDigit()
            .foregroundStyle(Theme.mist).lineLimit(1)
        }
      }
      if let fraction {
        ProgressView(value: fraction).progressViewStyle(.linear).tint(Theme.current)
          .animation(reduce ? nil : Theme.Motion.ebb, value: fraction)
      } else {
        ProgressView().progressViewStyle(.linear).tint(Theme.current)
      }
      Text(said).font(Theme.note).foregroundStyle(Theme.spray)
        .fixedSize(horizontal: false, vertical: true)
    }
    .padding(Theme.Fathom.three)
    .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
  }
  private var headline: String {
    if run.inSnapshot { return "Сохраняем снимок проекта" }
    guard let at = run.at, let index = at.index, let of = at.of else { return "Выполняем план" }
    let place =
      at.kind == "export"
      ? "выгрузка сверяется с заметкой" : PlanLine.place(at.path ?? at.name, root: root)
    return "Шаг \(index) из \(of)" + (place.isEmpty ? "" : " · " + place)
  }
  private var fraction: Double? {
    if run.inSnapshot { return run.saving?.percent.map { min(max($0, 0), 1) } }
    guard let index = run.at?.index, let of = run.at?.of, of > 0 else { return nil }
    return Double(index - 1) / Double(of)
  }
  private var said: String {
    if run.overdue {
      return "Движок будет остановлен посреди шага. Что успело уйти, покажет обновлённый разбор."
    }
    if run.stopping {
      return "Остановка запрошена: движок закончит шаг и пришлёт квитанцию."
    }
    return run.inSnapshot
      ? "До конца снимка ничего не удаляется." : "Шаги идут по порядку, каждый до конца."
  }
}
