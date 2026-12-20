import SwiftUI

/// The archive: where it is, what it holds against what it takes, and its snapshots by
/// project, newest first.
struct ArchivePage: View {
  @ObservedObject var archive: Archive
  let wide: Bool
  @State private var doomed: VaultSnapshot?

  /// What goes with a snapshot, named before the owner confirms.
  static func loss(_ snapshot: VaultSnapshot) -> String {
    let size = snapshot.bytes.map { " (" + Wording.size($0) + ")" } ?? ""
    return "Снимок: " + snapshot.subject + " от " + (snapshot.date?.stamp ?? snapshot.time) + size
      + ". Он будет удалён из архива, вернуть его нельзя. Другие снимки останутся."
  }
  /// The question before a snapshot goes. A cut history is asked apart, in words of what is
  /// lost with it.
  static func confirmation(_ snapshot: VaultSnapshot)
    -> (title: String, message: String, button: String)
  {
    guard snapshot.isHistory else { return ("Удалить снимок?", loss(snapshot), "Удалить снимок") }
    return (
      "Удалить историю Git?",
      loss(snapshot) + " Без этого снимка обрезанную историю проекта не вернуть.",
      "Удалить историю"
    )
  }
  /// Snapshots under the project they belong to. The project saved last comes first.
  static func groups(_ snapshots: [VaultSnapshot]) -> [(name: String, rows: [VaultSnapshot])] {
    Dictionary(grouping: snapshots) { $0.project ?? "Без проекта" }
      .map { name, rows in
        (name, rows.sorted { ($0.date ?? .distantPast, $0.id) > ($1.date ?? .distantPast, $1.id) })
      }
      .sorted {
        ($0.rows[0].date ?? .distantPast, $1.name) > ($1.rows[0].date ?? .distantPast, $0.name)
      }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      header
      if let status = archive.status, status.configured {
        if let job = archive.job {
          ArchiveProgress(job: job, cancel: archive.cancel).padding(.horizontal, Theme.Fathom.six)
            .padding(.bottom, Theme.Fathom.three)
        } else if let outcome = archive.outcome {
          ArchiveOutcome(outcome: outcome) { archive.outcome = nil }
            .padding(.horizontal, Theme.Fathom.six).padding(.bottom, Theme.Fathom.three)
        }
        if status.reachable {
          holdings(status).padding(.horizontal, Theme.Fathom.six)
            .padding(.bottom, Theme.Fathom.three)
          Seam()
          list
        } else {
          EmptyNote(
            title: "Архив недоступен",
            text: status.problem ?? "Хранилище не открылось. Проверьте, подключён ли диск.",
            icon: "externaldrive.badge.exclamationmark")
        }
      } else if archive.status != nil {
        empty
      } else if let failure = archive.failure {
        EmptyNote(title: "Состояние архива не прочитано", text: failure, icon: "archivebox")
      } else {
        ProgressView().controlSize(.small).frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .task { await archive.load() }
    .alert(
      doomed.map { Self.confirmation($0).title } ?? "Удалить снимок?",
      isPresented: Binding(get: { doomed != nil }, set: { if !$0 { doomed = nil } }),
      presenting: doomed
    ) { snapshot in
      Button(Self.confirmation(snapshot).button, role: .destructive) { archive.forget(snapshot) }
      Button("Отмена", role: .cancel) {}
    } message: { snapshot in
      Text(Self.confirmation(snapshot).message)
    }
  }
  private var header: some View {
    let status = archive.status
    return HStack(alignment: .center, spacing: Theme.Fathom.three) {
      Tile(icon: "archivebox", tint: Theme.current, size: 36)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text("Архив").font(Theme.title).tracking(Theme.tightening).lineLimit(1)
        Group {
          if let repo = status?.repo {
            Text(
              (repo as NSString).abbreviatingWithTildeInPath + " · "
                + (status?.password == "keychain" ? "пароль в Связке ключей" : "без пароля"))
          } else {
            Text("Снимки проектов и их томов Docker")
          }
        }
        .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
      }
      Spacer(minLength: Theme.Fathom.two)
      UnpackButton(archive: archive, wide: wide)
      if status?.configured == true {
        Button {
          Task { await archive.load(again: true) }
        } label: {
          Image(systemName: "arrow.clockwise")
        }
        .buttonStyle(.icon).disabled(archive.loading).help("Перечитать архив")
        .accessibilityLabel("Перечитать архив")
        Button("Настройки…") { archive.sheet = .setup }.buttonStyle(.quiet)
          .disabled(archive.job != nil)
      }
    }
    .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
  }
  /// The compression story: two numbers and a thin level between them.
  private func holdings(_ status: VaultStatus) -> some View {
    let holds = status.logicalBytes ?? 0
    let takes = status.storedBytes ?? 0
    let share = holds > 0 ? min(1, Double(takes) / Double(holds)) : 0
    return VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      HStack(alignment: .top, spacing: 0) {
        figure("Снимков") {
          Text("\(status.snapshots ?? 0)").font(Theme.sounding(26)).tracking(Theme.tightening)
        }
        rule
        figure("Последний снимок") {
          Text(status.lastSnapshot.flatMap(Archive.moment)?.stamp ?? "ещё не было")
            .font(Theme.lead).lineLimit(1).frame(height: 31, alignment: .bottomLeading)
        }
        rule
        figure("В архиве") { Sounding(bytes: status.logicalBytes, size: 26) }
        rule
        figure("На диске") { Sounding(bytes: status.storedBytes, size: 26, tint: Theme.current) }
        Spacer(minLength: 0)
      }
      VStack(alignment: .leading, spacing: Theme.Fathom.one) {
        Capsule().fill(Theme.trench).frame(height: 4).overlay(alignment: .leading) {
          GeometryReader { box in
            Capsule().fill(Theme.current).frame(width: max(4, box.size.width * share))
          }
        }
        .capsuleEdge(Theme.seam).accessibilityHidden(true)
        Text(
          holds > 0 && takes > 0
            ? "Архив занимает \(Int((share * 100).rounded())) % того, что хранит: одинаковые данные лежат один раз и сжаты."
            : "Одинаковые данные лежат в архиве один раз и сжаты."
        )
        .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(2)
      }
      if let problem = status.problem {
        Label(problem, systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber)
      }
    }
  }
  private var rule: some View {
    Rectangle().fill(Theme.rim).frame(width: 1, height: 44)
      .padding(.horizontal, wide ? Theme.Fathom.five : Theme.Fathom.three)
  }
  private func figure(_ title: String, @ViewBuilder _ value: () -> some View) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.half) {
      SectionLabel(title)
      value()
    }
    .fixedSize()
  }
  @ViewBuilder private var list: some View {
    if archive.snapshots.isEmpty {
      EmptyNote(
        title: "Снимков пока нет",
        text: "Откройте проект и выберите в его действиях «В архив…».", icon: "archivebox")
    } else {
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(Self.groups(archive.snapshots), id: \.name) { group in
            HStack {
              SectionLabel(group.name)
              Spacer()
              Text(
                "\(group.rows.count) "
                  + numberWord(group.rows.count, "снимок", "снимка", "снимков")
              )
              .font(Theme.note).foregroundStyle(Theme.mist)
            }
            .padding(.horizontal, Theme.Fathom.three).padding(.top, Theme.Fathom.four)
            .padding(.bottom, Theme.Fathom.one)
            ForEach(group.rows) { snapshot in
              row(snapshot)
              Seam().padding(.leading, Theme.Fathom.three)
            }
          }
        }
        .padding(.horizontal, Theme.Fathom.three).padding(.bottom, Theme.Fathom.four)
      }
    }
  }
  private func row(_ snapshot: VaultSnapshot) -> some View {
    HStack(spacing: Theme.Fathom.three) {
      let tile = Self.tile(snapshot)
      Tile(icon: tile.icon, tint: tile.tint)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text(snapshot.date?.stamp ?? snapshot.time).font(Theme.strong).monospacedDigit()
          .lineLimit(1)
        Text(Self.kind(snapshot) + (snapshot.label.map { " · " + $0 } ?? ""))
        .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
      }
      Spacer(minLength: Theme.Fathom.two)
      if wide, let grew = snapshot.storedBytes {
        Text("+ " + Wording.size(grew) + " в архив").font(Theme.note).monospacedDigit()
          .foregroundStyle(Theme.mist).lineLimit(1)
          .help("На столько вырос архив, когда снимок сохранили")
      }
      Text(snapshot.bytes.map(Wording.size) ?? "—").font(Theme.sounding(13))
        .frame(minWidth: 76, alignment: .trailing)
      Button("Развернуть…") { archive.sheet = .restore(snapshot) }.buttonStyle(.inline)
        .font(Theme.strong)
      Menu {
        Button("Проверить") { archive.verify(snapshot) }
        Divider()
        Button("Удалить снимок…", role: .destructive) { doomed = snapshot }
      } label: {
        Image(systemName: "ellipsis")
      }
      .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().tint(Theme.spray)
      .help("Действия со снимком").accessibilityLabel("Действия со снимком")
    }
    .disabled(archive.job != nil)
    .padding(.horizontal, Theme.Fathom.three).frame(minHeight: Theme.Size.row + 4).rowGround()
    .help(snapshot.paths.first ?? "")
  }
  /// What a snapshot is of, under its date: a cut history names its project.
  static func kind(_ snapshot: VaultSnapshot) -> String {
    if snapshot.isHistory {
      return "История Git проекта "
        + (snapshot.project ?? snapshot.paths.first.map(Archive.name) ?? "")
    }
    return snapshot.isVolume ? "том Docker " + (snapshot.volume ?? "") : "проект"
  }
  private static func tile(_ snapshot: VaultSnapshot) -> (icon: String, tint: Color) {
    if snapshot.isHistory { return ("clock.arrow.circlepath", Category.worktrees.tone) }
    if snapshot.isVolume { return (Category.docker.icon, Category.docker.tone) }
    return (Category.workspace.icon, Category.workspace.tone)
  }
  /// What the archive is for, and the one way to start it.
  private var empty: some View {
    let restic = archive.status?.restic.found ?? true
    return VStack(spacing: Theme.Fathom.three) {
      Image(systemName: "archivebox").font(.system(size: 30, weight: .light))
        .foregroundStyle(Theme.murk)
      Text("Архив не настроен").font(Theme.lead)
      Text(
        "Архив хранит снимки проектов и их томов Docker: сжатые, без повторов и, если нужно, под паролем. Снимок перед чисткой возвращает проект целиком, с проверкой каждого файла."
      )
      .font(Theme.body).foregroundStyle(Theme.spray).multilineTextAlignment(.center)
      .frame(maxWidth: 420)
      if !restic {
        ResticHint(problem: archive.status?.problem)
      }
      Button("Настроить архив") { archive.sheet = .setup }.buttonStyle(.pill)
    }
    .padding(Theme.Fathom.six).frame(maxWidth: .infinity, maxHeight: .infinity)
  }
}

/// restic is a separate program. Without it the engine says how to install it.
struct ResticHint: View {
  let problem: String?
  var body: some View {
    VStack(spacing: Theme.Fathom.one) {
      Text(problem ?? "Установите restic: brew install restic").font(Theme.note)
        .foregroundStyle(Theme.amber)
      Text("brew install restic").font(Theme.path).textSelection(.enabled)
        .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.one)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.pebble))
    }
  }
}

/// A running archive operation: what it does, how far it is, and the way to stop it.
struct ArchiveProgress: View {
  let job: Archive.Job
  let cancel: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    HStack(spacing: Theme.Fathom.four) {
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text(job.title).font(Theme.strong).lineLimit(1)
          if let step = job.step {
            Text(step.subject + " · " + step.amount).font(Theme.note).monospacedDigit()
              .foregroundStyle(Theme.mist).lineLimit(1)
          }
        }
        if let percent = job.step?.percent {
          ProgressView(value: min(max(percent, 0), 1)).progressViewStyle(.linear)
            .tint(Theme.current).animation(reduce ? nil : Theme.Motion.ebb, value: percent)
        } else {
          // A stream from a Docker volume has no known length.
          ProgressView().progressViewStyle(.linear).tint(Theme.current)
        }
      }
      Button("Остановить", action: cancel).buttonStyle(.quiet)
    }
    .padding(Theme.Fathom.three)
    .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
  }
}

/// How the last archive operation ended. A refusal is the engine's text, word for word.
struct ArchiveOutcome: View {
  let outcome: Archive.Outcome
  var dismiss: (() -> Void)? = nil

  var body: some View {
    HStack(alignment: .top, spacing: Theme.Fathom.three) {
      Image(systemName: outcome.failed ? "exclamationmark.triangle" : "checkmark.circle")
        .foregroundStyle(outcome.failed ? Theme.amber : Theme.kelp)
      VStack(alignment: .leading, spacing: Theme.Fathom.one) {
        Text(outcome.title).font(Theme.strong).textSelection(.enabled)
          .fixedSize(horizontal: false, vertical: true)
        ForEach(outcome.lines, id: \.self) { line in
          Text(line).font(Theme.note).foregroundStyle(Theme.spray).textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
        }
        if let place = outcome.place {
          Button("Показать в Finder") { reveal(place) }.buttonStyle(.inline).font(Theme.note)
        }
      }
      Spacer(minLength: 0)
      if let dismiss {
        Button(action: dismiss) {
          Image(systemName: "xmark").font(.system(size: 10, weight: .semibold))
        }
        .buttonStyle(.plain).foregroundStyle(Theme.mist).accessibilityLabel("Скрыть сообщение")
      }
    }
    .padding(Theme.Fathom.three).frame(maxWidth: .infinity, alignment: .leading)
    .background(
      (outcome.failed ? Theme.amber : Theme.kelp).opacity(0.10),
      in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
  }
}

extension VaultStep {
  var subject: String {
    if item == "project" { return "папка проекта" }
    if item.hasPrefix("volume:") { return "том " + item.dropFirst(7) }
    return "файлы"
  }
  var amount: String {
    totalBytes.map { Wording.size(bytesDone) + " из " + Wording.size($0) }
      ?? Wording.size(bytesDone)
  }
}
