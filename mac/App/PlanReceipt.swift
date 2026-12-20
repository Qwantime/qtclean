import SwiftUI

/// What a run did: the snapshot, the Git store, what went to the Trash, what Git or Docker
/// removed, what stayed and why, and what never ran. A run that did not finish says so in its
/// headline, in the engine's words when it gave them.
struct PlanReceipt: View {
  let receipt: TrimReceipt
  /// The plan the run carried out: the steps the receipt does not name never ran.
  let plan: TrimPlan?
  let root: String

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      ArchiveOutcome(outcome: PlanReceipt.outcome(receipt))
      if let warning = PlanReceipt.unchecked(receipt) {
        ArchiveOutcome(outcome: warning).padding(.top, Theme.Fathom.two)
      }
      if !receipt.moved.isEmpty {
        label("В Корзине")
        ForEach(Array(receipt.moved.enumerated()), id: \.offset) { index, move in
          if index > 0 { Seam() }
          PlanLine(icon: "trash", tint: Theme.mist, place: PlanLine.place(move.source, root: root))
        }
      }
      if !receipt.removed.isEmpty {
        label("Убрано без Корзины")
        ForEach(Array(receipt.removed.enumerated()), id: \.offset) { index, gone in
          if index > 0 { Seam() }
          PlanLine(
            icon: "minus.circle", tint: Theme.mist, kind: gone.kind,
            place: PlanLine.place(gone.path ?? gone.name, root: root),
            note: gone.kind == "worktree" ? "Git убрал рабочую копию" : "Docker удалил объект")
        }
      }
      if !receipt.kept.isEmpty {
        label("Осталось")
        ForEach(Array(receipt.kept.enumerated()), id: \.offset) { index, stay in
          if index > 0 { Seam() }
          PlanLine(
            icon: "pin", tint: Theme.mist, kind: stay.kind,
            place: PlanLine.place(stay.name, root: root), note: stay.reason)
        }
      }
      let undone = PlanReceipt.undone(plan, receipt)
      if !undone.isEmpty {
        label("Не выполнено")
        ForEach(Array(undone.enumerated()), id: \.offset) { index, step in
          if index > 0 { Seam() }
          PlanLine.step(step, root: root)
        }
      }
    }
  }
  private func label(_ text: String) -> some View {
    SectionLabel(text).padding(.top, Theme.Fathom.four).padding(.bottom, Theme.Fathom.one)
  }
  /// The headline: done, or not all done, with the engine's sentence when it stopped; then
  /// the snapshot, the Git store and what a run that did not finish freed all the same.
  static func outcome(_ receipt: TrimReceipt) -> Archive.Outcome {
    var lines: [String] = []
    if !receipt.snapshots.isEmpty {
      let ids = receipt.snapshots.map { String($0.prefix(8)) }.joined(separator: ", ")
      let proven =
        receipt.verified.count == receipt.snapshots.count
        && receipt.verified.allSatisfy { $0.errors == 0 }
      lines.append(
        "Снимок \(ids) в архиве" + (proven ? ", все его данные прочитаны и сверены." : "."))
    }
    if let file = receipt.export?.file, receipt.export?.sha256 != nil {
      lines.append(
        "Выгрузка " + Archive.name(file)
          + " прочитана целиком и совпала с SHA-256 из заметки рядом с ней.")
    }
    lines += history(receipt)
    let freed = receipt.freed.map { "Освобождено " + Wording.size($0) + "." }
    if !receipt.finished, receipt.stopped != nil, let freed { lines.append(freed) }
    let title =
      receipt.finished
      ? "Готово." + (freed.map { " " + $0 } ?? "")
      : receipt.stopped ?? ("Выполнено не всё." + (freed.map { " " + $0 } ?? ""))
    return Archive.Outcome(failed: !receipt.finished, title: title, lines: lines)
  }

  /// What became of the Git store, when the history was cut and checked.
  static func history(_ receipt: TrimReceipt) -> [String] {
    var lines: [String] = []
    if let packed = receipt.history?.compact {
      lines.append("История упакована: " + sizes(packed.before, packed.after) + ".")
    }
    if let cut = receipt.history?.shallow, cut.checked != false {
      lines.append(
        "История обрезана до последнего снимка: " + sizes(cut.before, cut.after) + ". "
          + kept(cut) + " Их вернёт кнопка «Вернуть историю» в группе «История Git».")
    }
    return lines
  }
  /// A cut whose check after the boundary failed: a warning, not a success.
  static func unchecked(_ receipt: TrimReceipt) -> Archive.Outcome? {
    guard let cut = receipt.history?.shallow, cut.checked == false else { return nil }
    return Archive.Outcome(
      failed: true, title: "Граница истории проведена, но проверка после неё не прошла.",
      lines: [
        kept(cut),
        "Кнопка «Вернуть историю» в группе «История Git» возвращает историю целиком.",
      ])
  }
  private static func sizes(_ before: Int64?, _ after: Int64?) -> String {
    Board.text(before) + " → " + Board.text(after)
  }
  /// Where the earlier commits are.
  private static func kept(_ cut: TrimReceipt.Shallow) -> String {
    let commits = cut.commitsBefore.map { n in
      "Прежние " + n.formatted(.number.locale(Wording.locale)) + " "
        + numberWord(n, "коммит", "коммита", "коммитов")
    }
    let who = commits ?? "Прежние коммиты"
    guard cut.way == "bundle" else { return who + " остались на сервере." }
    let snapshot = cut.snapshots.first.map { ", снимок " + String($0.prefix(8)) } ?? ""
    return who + " сохранены в архиве" + snapshot + "."
  }
  /// The steps of the plan the receipt does not name: a run that stopped never reached them.
  static func undone(_ plan: TrimPlan?, _ receipt: TrimReceipt) -> [TrimPlan.Step] {
    guard let plan, !receipt.finished else { return [] }
    let named = Set(
      receipt.moved.map(\.source) + receipt.removed.compactMap { $0.path ?? $0.name }
        + receipt.kept.compactMap(\.name))
    let store = receipt.history?.compact != nil || receipt.history?.shallow != nil
    return plan.cuts.filter { step in
      if step.store && store { return false }
      return !named.contains(step.path ?? step.name ?? "")
    }
  }
}

/// One line of a plan or a receipt: a glyph, where, what in the engine's words, and the size.
/// The snapshot and the Git store have no place of their own: they are named.
struct PlanLine: View {
  let icon: String
  let tint: Color
  var kind: String? = nil
  let place: String
  var note: String? = nil
  var size: String? = nil

  private var named: String? {
    switch kind {
    case "snapshot": "Снимок в архив"
    case "export": "Выгрузка"
    case "history": BoardText.title("history")
    default: nil
    }
  }
  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
      Image(systemName: icon).font(.system(size: 11)).foregroundStyle(tint).frame(width: 16)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text(named ?? place).font(named == nil ? Theme.path : Theme.body).lineLimit(1)
          .truncationMode(.middle).textSelection(.enabled)
        if let note, !note.isEmpty {
          Text(note).font(Theme.note).foregroundStyle(Theme.spray)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      if let size { Text(size).font(Theme.sounding(13)).lineLimit(1).fixedSize() }
    }
    .padding(.vertical, Theme.Fathom.two).help(place)
  }
  /// One step: what it does in the engine's words, on what, and how much. A step that lifts a
  /// lock wears an open lock, so they can be counted at a glance; the Git store's steps have no
  /// size of their own, and a size measured only in part is a size at least that large.
  static func step(_ step: TrimPlan.Step, root: String) -> some View {
    let snapshot = step.kind == "snapshot"
    let export = step.kind == "export"
    let lifts = step.lifts == true
    return PlanLine(
      icon: lifts
        ? "lock.open.fill"
        : snapshot
          ? "archivebox"
          : export ? "shippingbox" : step.trash == true ? "trash" : "minus.circle",
      tint: lifts ? Theme.amber : Theme.mist, kind: step.kind,
      place: place(step.path ?? step.name, root: root), note: step.effect,
      size: snapshot || export || step.store
        ? nil : Board.text(Board.Weight(bytes: step.bytes, partial: step.partial == true))
    )
    .accessibilityHint(lifts ? "Шаг снимает замок" : "")
  }
  /// A path inside the project from its folder, the folder itself and the rest from home.
  static func place(_ path: String?, root: String) -> String {
    guard let path else { return "" }
    return path == root
      ? (root as NSString).abbreviatingWithTildeInPath : BoardText.place(path, root: root)
  }
}
