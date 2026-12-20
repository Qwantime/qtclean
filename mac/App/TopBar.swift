import SwiftUI

/// Where the owner is, how fresh the report is and the one way to refresh it.
struct TopBar: View {
  @ObservedObject var store: Store
  let crumbs: [String]

  var body: some View {
    HStack(spacing: Theme.Fathom.three) {
      HStack(spacing: Theme.Fathom.two) {
        ForEach(Array(crumbs.enumerated()), id: \.offset) { step, crumb in
          if step > 0 {
            Image(systemName: "chevron.right").font(.system(size: 8, weight: .semibold))
              .foregroundStyle(Theme.murk)
          }
          Text(crumb).font(Theme.strong).lineLimit(1).truncationMode(.middle)
            .foregroundStyle(step == crumbs.count - 1 ? Theme.foam : Theme.mist)
            .layoutPriority(step == crumbs.count - 1 ? 1 : 0)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      if store.pendingCount > 0 {
        Button {
          store.staged()
        } label: {
          Label(String(store.pendingCount), systemImage: "text.bubble.fill")
            .foregroundStyle(Theme.current)
        }
        .buttonStyle(.quiet).help("Разобрать предложения агента")
        .accessibilityLabel("Предложения агента · " + String(store.pendingCount))
        .disabled(store.busy != nil)
      }
      FreshnessChip(store: store)
      if store.canCancel {
        Button("Остановить") { store.cancel() }.buttonStyle(.quiet)
      } else {
        Button {
          store.quick = false
          store.scan()
        } label: {
          Label("Проверить", systemImage: "arrow.clockwise")
        }
        .buttonStyle(.quiet).disabled(store.busy != nil)
        .help("Полная проверка · ⌘R. Быстрая сводка есть в меню «Проверка».")
      }
    }
    .padding(.horizontal, Theme.Fathom.five).frame(height: Theme.Size.bar)
    .overlay(alignment: .bottom) { Seam() }
  }
}

/// When the report was taken. During work it turns into the live state. A quiet refresh
/// shows here and nowhere else: a sonar tick on the dot. A changed report that waits for
/// the selection turns the chip into the button that applies it.
private struct FreshnessChip: View {
  @ObservedObject var store: Store
  @State private var dim = false
  @State private var ping = false
  @Environment(\.accessibilityReduceMotion) private var reduce

  private var text: String {
    if let busy = store.busy {
      return busy.hasPrefix(AgentClient.name)
        ? busy : busy.prefix(1).lowercased() + busy.dropFirst()
    }
    guard let report = store.report else { return "ещё не проверяли" }
    let today = Calendar.current.isDateInToday(report.date)
    let moment = report.date.formatted(
      (today ? Date.FormatStyle.dateTime.hour().minute() : .dateTime.day().month(.abbreviated))
        .locale(Wording.locale))
    return "обновлено " + moment + (report.quick == true ? " · сводка" : "")
  }
  var body: some View {
    let live = store.busy != nil
    let quiet = !live && store.freshness.running != nil
    let waiting = !live && store.holdsChanges
    let tint =
      waiting
      ? Theme.amber : live || quiet ? Theme.current : store.report == nil ? Theme.murk : Theme.kelp
    let chip = HStack(spacing: Theme.Fathom.two) {
      Circle().fill(tint).frame(width: 6, height: 6)
        .opacity((live || (quiet && reduce)) && dim ? 0.3 : 1)
        .overlay {
          if quiet && !reduce {
            Circle().stroke(Theme.current, lineWidth: 1).scaleEffect(ping ? 2.8 : 1)
              .opacity(ping ? 0 : 0.9)
          }
        }
      Text(waiting ? "есть изменения · обновить" : text).font(Theme.note)
        .foregroundStyle(live || waiting ? Theme.foam : Theme.spray).lineLimit(1)
    }
    .padding(.horizontal, Theme.Fathom.two).frame(height: 22)
    .background(Theme.trench, in: Capsule())
    .capsuleEdge(waiting ? Theme.amber.opacity(0.45) : Theme.seam)
    // The live dot breathes by opacity only, so it stays under Reduce Motion.
    .task(id: live || (quiet && reduce)) {
      dim = false
      guard live || (quiet && reduce) else { return }
      withAnimation(Theme.Motion.breath) { dim = true }
    }
    .task(id: quiet) {
      ping = false
      guard quiet, !reduce else { return }
      withAnimation(Theme.Motion.ping) { ping = true }
    }
    if waiting {
      Button {
        store.settle(force: true)
      } label: {
        chip.contentShape(Capsule())
      }
      .buttonStyle(.plain)
      .help("Состав отчёта изменился. Обновление покажет его и снимет текущий выбор.")
      .accessibilityLabel("Есть изменения. Обновить отчёт и снять выбор")
    } else {
      chip.help(
        quiet
          ? "Размеры обновляются в фоне"
          : store.freshness.failure.map { "Фоновое обновление не удалось. " + $0 } ?? ""
      )
      .accessibilityElement(children: .combine)
      .accessibilityValue(quiet ? "идёт обновление" : "")
    }
  }
}
