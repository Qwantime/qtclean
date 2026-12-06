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

/// When the report was taken. During work it turns into the live state.
private struct FreshnessChip: View {
  @ObservedObject var store: Store
  @State private var dim = false

  private var text: String {
    if let busy = store.busy {
      return busy.hasPrefix(AgentClient.name)
        ? busy : busy.prefix(1).lowercased() + busy.dropFirst()
    }
    guard let report = store.report else { return "ещё не проверяли" }
    let today = Calendar.current.isDateInToday(report.date)
    let moment = report.date.formatted(
      (today ? Date.FormatStyle.dateTime.hour().minute() : .dateTime.day().month(.abbreviated))
        .locale(Locale(identifier: "ru_RU")))
    return "обновлено " + moment + (report.quick == true ? " · сводка" : "")
  }
  var body: some View {
    let live = store.busy != nil
    HStack(spacing: Theme.Fathom.two) {
      Circle().fill(live ? Theme.current : store.report == nil ? Theme.murk : Theme.kelp)
        .frame(width: 6, height: 6).opacity(live && dim ? 0.3 : 1)
      Text(text).font(Theme.note).foregroundStyle(live ? Theme.foam : Theme.spray).lineLimit(1)
    }
    .padding(.horizontal, Theme.Fathom.two).frame(height: 22)
    .background(Theme.trench, in: Capsule()).capsuleEdge(Theme.seam)
    // The live dot breathes by opacity only, so it stays under Reduce Motion.
    .task(id: live) {
      dim = false
      guard live else { return }
      withAnimation(Theme.Motion.breath) { dim = true }
    }
    .accessibilityElement(children: .combine)
  }
}
