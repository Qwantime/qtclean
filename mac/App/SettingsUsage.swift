import SwiftUI

/// What the agent spent: today, this week and in all, then who and which model spent it.
struct UsageSettings: View {
  let ledger: URL
  @State private var usage: UsageLedger?
  @State private var limits: String?

  var body: some View {
    Group {
      if let limits {
        Label(limits, systemImage: "gauge.with.needle").font(Theme.body).monospacedDigit()
          .foregroundStyle(Theme.spray).frame(maxWidth: .infinity, alignment: .leading)
          .padding(.bottom, Theme.Fathom.five)
          .help("Окна подписки по последнему ответу Claude Code в терминале проекта.")
      }
      if let usage {
        if usage.entries.isEmpty {
          EmptyNote(
            title: "Расхода пока нет",
            text: "Здесь появятся токены и стоимость диалогов с агентом и его разборов.",
            icon: "chart.bar"
          )
          .frame(height: 320)
        } else {
          totals(usage)
          breakdown("По проектам", usage.byProject)
          breakdown("По моделям", usage.byModel)
          Text(
            "Стоимость посчитана по прайс-листу API. Это эквивалент, а не счёт: с подпиской Claude или ChatGPT эти суммы не списываются."
          )
          .font(Theme.note).foregroundStyle(Theme.mist).fixedSize(horizontal: false, vertical: true)
        }
      } else {
        ProgressView().controlSize(.small).frame(maxWidth: .infinity, minHeight: 200)
      }
    }
    // The ledger is a file that grows, so it is read off the main thread.
    .task {
      let ledger = ledger
      usage = await Task.detached(priority: .utility) { UsageLedger(ledger) }.value
      limits = UsageLimits(ledger.deletingLastPathComponent().appendingPathComponent("limits.json"))?
        .line()
    }
  }
  private func totals(_ usage: UsageLedger) -> some View {
    HStack(alignment: .top, spacing: 0) {
      total("Сегодня", usage.today, lead: true)
      Rectangle().fill(Theme.rim).frame(width: 1, height: 54).padding(
        .horizontal, Theme.Fathom.five)
      total("7 дней", usage.week, lead: false)
      Rectangle().fill(Theme.rim).frame(width: 1, height: 54).padding(
        .horizontal, Theme.Fathom.five)
      total("Всё время", usage.total(), lead: false)
      Spacer(minLength: 0)
    }
    .padding(.bottom, Theme.Fathom.six)
  }
  private func total(_ title: String, _ sum: UsageLedger.Total, lead: Bool) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.half) {
      SectionLabel(title)
      Text(UsageLedger.money(sum.cost)).font(Theme.sounding(lead ? 34 : 26))
        .tracking(Theme.tightening).foregroundStyle(lead ? Theme.foam : Theme.spray)
      Text(
        Self.tokens(sum.tokens) + " · " + "\(sum.turns) "
          + numberWord(sum.turns, "ход", "хода", "ходов")
      )
      .font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
    }
  }
  private func breakdown(_ title: String, _ shares: [UsageLedger.Share]) -> some View {
    let largest = max(shares.map(\.total.cost).max() ?? 0, 0.000001)
    return SettingGroup(title: title) {
      ForEach(Array(shares.enumerated()), id: \.element.id) { index, share in
        if index > 0 { Seam() }
        VStack(alignment: .leading, spacing: Theme.Fathom.two) {
          HStack(spacing: Theme.Fathom.two) {
            Text(share.id).font(Theme.strong).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(Self.tokens(share.total.tokens)).font(Theme.note).monospacedDigit()
              .foregroundStyle(Theme.spray)
            Text(UsageLedger.money(share.total.cost)).font(Theme.sounding(13))
              .frame(minWidth: 64, alignment: .trailing)
          }
          Capsule().fill(Theme.trench).frame(height: 3).overlay(alignment: .leading) {
            Capsule().fill(Theme.current).frame(height: 3)
              .scaleEffect(x: max(0.01, share.total.cost / largest), y: 1, anchor: .leading)
          }
        }
        .padding(.vertical, Theme.Fathom.three)
      }
    }
  }
  /// Tokens in thousands and millions: the exact count matters less than its scale.
  private static func tokens(_ count: Int) -> String {
    let style = IntegerFormatStyle<Int>.number.notation(.compactName)
      .locale(Wording.locale)
    return count.formatted(style) + " ток."
  }
}
