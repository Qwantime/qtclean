import SwiftUI

/// A run of the engine in named stages, for an export and its way back: the stages in words
/// with the one at work lit, the bar with the percentage when the engine gives one, what is
/// being worked on, and what a stop leaves behind.
struct StageProgress: View {
  /// The engine's name of each stage and the owner's word for it, in order.
  let stages: [(key: String, word: String)]
  let step: VaultStep?
  /// One line under the bar: what a stop does, or that it was asked for.
  let said: String
  @Environment(\.accessibilityReduceMotion) private var reduce

  static let export: [(key: String, word: String)] = [
    ("init", "подготовка"), ("backup", "сохранение"), ("prove", "проверка"),
    ("pack", "упаковка"), ("check", "сверка файла"),
  ]
  static let unpack: [(key: String, word: String)] = [
    ("unpack", "распаковка"), ("restore", "разворот папки"), ("volume", "тома Docker"),
  ]

  /// The stage at work. A work folder left by a killed run goes before anything else.
  static func index(_ step: VaultStep?, in stages: [(key: String, word: String)]) -> Int {
    let key = step?.progress == "tidy" ? stages.first?.key : step?.progress
    return stages.firstIndex { $0.key == key } ?? 0
  }

  var body: some View {
    let at = Self.index(step, in: stages)
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      HStack(spacing: Theme.Fathom.two) {
        ForEach(Array(stages.enumerated()), id: \.offset) { index, stage in
          if index > 0 {
            Image(systemName: "chevron.right").font(.system(size: 8, weight: .semibold))
              .foregroundStyle(Theme.murk)
          }
          Label {
            Text(stage.word).lineLimit(1)
          } icon: {
            Image(systemName: index < at ? "checkmark" : "circle.fill")
              .font(.system(size: index < at ? 9 : 5, weight: .bold))
          }
          .font(index == at ? Theme.label : Theme.note)
          .foregroundStyle(index < at ? Theme.kelp : index == at ? Theme.foam : Theme.murk)
          .fixedSize()
        }
      }
      .accessibilityElement(children: .ignore)
      .accessibilityLabel("Этап: " + stages[at].word)
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text(stages[at].word.prefix(1).uppercased() + stages[at].word.dropFirst())
            .font(Theme.strong).lineLimit(1)
          if let step {
            Text(Self.subject(step) + (step.totalBytes == nil ? "" : " · " + step.amount))
              .font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist).lineLimit(1)
              .truncationMode(.middle)
          }
          Spacer(minLength: Theme.Fathom.two)
          if let percent = step?.percent {
            Text("\(Int((min(max(percent, 0), 1) * 100).rounded()))\u{00A0}%")
              .font(Theme.sounding(13)).foregroundStyle(Theme.spray)
          }
        }
        if let percent = step?.percent {
          ProgressView(value: min(max(percent, 0), 1)).progressViewStyle(.linear)
            .tint(Theme.current).animation(reduce ? nil : Theme.Motion.ebb, value: percent)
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
  }
  /// What the stage works on, in the owner's words.
  static func subject(_ step: VaultStep) -> String {
    switch step.progress {
    case "init": "новое хранилище restic"
    case "tidy": "рабочая папка прерванной выгрузки"
    case "prove": "снимки читаются обратно"
    case "pack": "хранилище в один файл"
    case "check": "файл читается обратно"
    case "unpack": "файл в рабочую папку"
    case "volume": "том " + step.item
    default: step.subject
    }
  }
}
