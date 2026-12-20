import SwiftUI

/// The agent's request to carry out a plan of the board, as the owner confirms a plan himself:
/// the totals, the steps in order with those that lift a lock first, and what stays and why.
/// What each step does is read from its flags, never from its text.
struct ApprovalPlan: View {
  let ask: AgentAsk
  /// The project's folder: places inside it are named from it.
  let root: String

  var body: some View {
    let steps = Self.steps(ask.items ?? [])
    let cuts = steps.filter { $0.kind != "snapshot" }
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      Text(PlanSheet.totals(cuts, weight: TrimPlan.weigh(cuts))).font(Theme.label)
        .monospacedDigit()
      // The whole plan in the order it will happen. Nothing of it is cut: it scrolls.
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
            if index > 0 { Seam() }
            PlanLine.step(step, root: root)
          }
        }
        .padding(.horizontal, Theme.Fathom.two)
      }
      .frame(maxHeight: 196)
      .background(
        Theme.abyss.opacity(0.45), in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      // What stays is part of the decision: it is never scrolled away.
      let stays = ask.stays ?? []
      if !stays.isEmpty {
        SectionLabel("Останется").padding(.top, Theme.Fathom.one)
        ForEach(Array(stays.enumerated()), id: \.offset) { _, stay in
          Label {
            Text(PlanLine.place(stay.name, root: root)).font(Theme.path)
              + Text(stay.reason.map { " — " + $0 } ?? "").font(Theme.note)
              .foregroundStyle(Theme.spray)
          } icon: {
            Image(systemName: "pin").foregroundStyle(Theme.mist)
          }
          .font(Theme.note).lineLimit(2).help(stay.name ?? "")
        }
      }
    }
  }
  /// The items as a plan's steps: those that lift a lock first, the engine's order otherwise.
  /// A step lifts a lock when either flag says so.
  static func steps(_ items: [AgentAsk.Item]) -> [TrimPlan.Step] {
    let steps = items.map {
      TrimPlan.Step(
        kind: $0.kind, name: $0.name, path: $0.path, bytes: $0.bytes, effect: $0.effect,
        trash: $0.trash, lifts: $0.lifts == true || $0.locked == true)
    }
    return steps.filter { $0.lifts == true } + steps.filter { $0.lifts != true }
  }
}
