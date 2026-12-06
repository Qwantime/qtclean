import AppKit
import SwiftUI

/// The overview: how full the disk is, then what to do about it, most useful first.
struct Home: View {
  @ObservedObject var store: Store
  @ObservedObject var soundings: Soundings
  @ObservedObject var archive: Archive
  let wide: Bool
  let go: (Navigation) -> Void
  @State private var diskAccess = DiskAccess.granted

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 0) {
        Hero(store: store, depths: store.depths, wide: wide)
        if store.report != nil {
          SectionLabel("Что сделать сейчас").padding(.top, Theme.Fathom.six)
            .padding(.bottom, Theme.Fathom.two)
          QuickClean(store: store, wide: wide).padding(.bottom, Theme.Fathom.two)
          steps
          vault
          if !store.history.isEmpty {
            SectionLabel("Недавние действия").padding(.top, Theme.Fathom.six)
              .padding(.bottom, Theme.Fathom.one)
            ForEach(store.history.suffix(4).reversed(), id: \.id) { record in
              HistoryRow(store: store, record: record).padding(.horizontal, Theme.Fathom.three)
              Seam()
            }
            Text("Место на диске вернётся, когда Корзина будет очищена.")
              .font(Theme.note).foregroundStyle(Theme.mist).padding(.top, Theme.Fathom.two)
              .padding(.horizontal, Theme.Fathom.three)
          }
        } else if !diskAccess {
          access.padding(.top, Theme.Fathom.six)
        }
      }
      .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.five)
      .frame(maxWidth: 1040, alignment: .leading).frame(maxWidth: .infinity, alignment: .leading)
    }
    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification))
    { _ in diskAccess = DiskAccess.granted }
  }

  @ViewBuilder private var steps: some View {
    ForEach(store.index.projects.prefix(3).filter { store.weight($0) > 0 }) { project in
      let links = store.index.ids(in: project).count
      StepRow(
        icon: "folder", tint: Category.workspace.tone, title: project.name,
        reason: project.shortPath + " · \(links) "
          + numberWord(links, "находка", "находки", "находок"),
        bytes: store.weight(project)
      ) { go(Navigation(route: .project(project.id))) }
    }
    if let docker = store.dockerDisk {
      StepRow(
        icon: Category.docker.icon, tint: Category.docker.tone, title: "Docker",
        reason: "Диск виртуальной машины."
          + (docker.buildCache.map { " Сборочный кэш в нём: " + Finding.format($0) + "." } ?? ""),
        bytes: docker.image
      ) { go(Navigation(route: .docker)) }
    }
    let stale = store.staleLeftovers
    if stale.projects > 0 {
      StepRow(
        icon: "clock.arrow.circlepath", tint: Category.build.tone, title: "Давно не трогали",
        reason: "Сборки и зависимости без изменений больше 30 дней · \(stale.projects) "
          + numberWord(stale.projects, "проект", "проекта", "проектов"),
        bytes: stale.bytes
      ) { go(Navigation(route: .all, staleOnly: true)) }
    }
    let logs = store.sessionLogs
    if logs.count > 0 {
      StepRow(
        icon: Category.agents.icon, tint: Category.agents.tone, title: "Журналы сессий агентов",
        reason: "\(logs.count) "
          + numberWord(logs.count, "журнал", "журнала", "журналов") + " Codex и Claude Code",
        bytes: logs.bytes
      ) { go(Navigation(route: .all, facet: .agents)) }
    }
    owned
    if !diskAccess { access }
  }
  /// The owner's own files: what the last search found, or what a search would look for.
  @ViewBuilder private var owned: some View {
    let large = store.files.large
    StepRow(
      icon: "doc.badge.ellipsis", tint: Theme.slate, title: "Крупные файлы",
      reason: large.map {
        "\($0.count) " + numberWord($0.count, "файл", "файла", "файлов")
          + " от \(store.files.least[.large] ?? 50) МБ: видео, архивы, образы дисков"
      } ?? "Ваши самые большие файлы по видам: видео, архивы, образы дисков.",
      bytes: large?.total
    ) { go(Navigation(route: .large)) }
    let copies = store.files.copies
    StepRow(
      icon: "doc.on.doc", tint: Theme.slate, title: "Дубликаты",
      reason: copies.map {
        "\($0.groups.count) " + numberWord($0.groups.count, "группа", "группы", "групп")
          + " одинаковых файлов: одна копия остаётся"
      } ?? "Одинаковые файлы по содержимому: одна копия остаётся, лишние в Корзину.",
      bytes: copies?.wasted
    ) { go(Navigation(route: .copies)) }
  }
  /// The archive: a step while it is not set up, afterwards one quiet line.
  @ViewBuilder private var vault: some View {
    if let status = archive.status {
      if !status.configured {
        StepRow(
          icon: "archivebox", tint: Theme.current, title: "Архив не настроен",
          reason: "Снимок проекта перед чисткой: сжатый, без повторов, разворачивается целиком.",
          bytes: nil, link: "Настроить"
        ) { go(Navigation(route: .archive)) }
      } else {
        Button {
          go(Navigation(route: .archive))
        } label: {
          Label(Self.archiveLine(status), systemImage: "archivebox").font(Theme.note)
            .foregroundStyle(Theme.mist).lineLimit(1)
            .padding(.horizontal, Theme.Fathom.three).padding(.top, Theme.Fathom.three)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).help("Открыть архив")
      }
    }
  }
  static func archiveLine(_ status: VaultStatus) -> String {
    guard status.reachable else { return "Архив сейчас недоступен" }
    guard let last = status.lastSnapshot.flatMap(Archive.moment), let count = status.snapshots
    else { return "Архив настроен, снимков пока нет" }
    return "Архив: последний снимок \(last.stamp) · \(count) "
      + numberWord(count, "снимок", "снимка", "снимков")
  }
  private var access: some View {
    StepRow(
      icon: "lock.shield", tint: Theme.amber, title: "Полный доступ к диску не выдан",
      reason: "Без него macOS спрашивает о каждой папке, а часть данных остаётся не видна.",
      bytes: nil, link: "Открыть настройки"
    ) { DiskAccess.openSettings() }
  }
}

/// One next step: what it is, one line of why, how much it weighs.
private struct StepRow: View {
  let icon: String
  let tint: Color
  let title, reason: String
  let bytes: Int64?
  var link: String? = nil
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack(spacing: Theme.Fathom.three) {
        Tile(icon: icon, tint: tint, size: 32)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text(title).font(Theme.strong).lineLimit(1)
          Text(reason).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
            .truncationMode(.middle)
        }
        Spacer(minLength: Theme.Fathom.two)
        if let bytes { Sounding(bytes: bytes, size: 16) }
        if let link {
          Text(link).font(Theme.strong).foregroundStyle(Theme.current)
        } else {
          Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold))
            .foregroundStyle(Theme.murk)
        }
      }
      .padding(.horizontal, Theme.Fathom.three).frame(height: 52).contentShape(Rectangle())
    }
    .buttonStyle(.plain).rowGround()
  }
}

/// The waterline with the three figures that matter beside it.
private struct Hero: View {
  @ObservedObject var store: Store
  let depths: Depths
  let wide: Bool
  @Environment(\.accessibilityReduceMotion) private var reduce
  private var scanning: Bool { store.busy == "Идёт проверка" }

  var body: some View {
    let tank = Tank(level: depths.level, scanning: scanning, nearlyFull: depths.nearlyFull)
      .overlay { TankLabels(depths: depths, known: store.report != nil) }
      .animation(reduce ? nil : Theme.Motion.settle, value: depths.level)
    if wide {
      HStack(alignment: .center, spacing: Theme.Fathom.six) {
        tank.frame(height: 208)
        figures.frame(width: 250, alignment: .leading)
      }
    } else {
      VStack(alignment: .leading, spacing: Theme.Fathom.four) {
        tank.frame(height: 120)
        figures
      }
    }
  }
  private var figures: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      VStack(alignment: .leading, spacing: 1) {
        SectionLabel("Свободно")
        Sounding(
          bytes: depths.disk?.free, size: 34, tint: depths.nearlyFull ? Theme.coral : Theme.foam)
        if let disk = depths.disk {
          Text(
            "из " + Finding.format(disk.total)
              + " · занято \(Int((depths.level.water * 100).rounded())) %"
          )
          .font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
        }
      }
      Seam()
      if store.report != nil {
        HStack(alignment: .top, spacing: Theme.Fathom.six) {
          VStack(alignment: .leading, spacing: 1) {
            SectionLabel("Занято")
            Sounding(bytes: depths.disk?.used, size: 20)
          }
          VStack(alignment: .leading, spacing: 1) {
            SectionLabel("Хвосты найдены")
            Sounding(bytes: depths.found, size: 20, tint: Theme.sand)
          }
        }
        HStack(spacing: Theme.Fathom.two) {
          Circle().fill(Theme.shell).frame(width: 6, height: 6)
          if let ready = depths.ready {
            Text(
              ready > 0
                ? Finding.format(ready) + " можно убрать сейчас" : "Быстрых кэшей сейчас нет"
            )
          } else {
            Text("Проверяем, что можно убрать сейчас…")
          }
        }
        .font(Theme.note).foregroundStyle(Theme.shell).lineLimit(1)
      } else if scanning {
        Text(
          "Идёт первая проверка: папки проектов, сборки и Docker. Цифры появятся, когда она закончится."
        )
        .font(Theme.body).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      } else {
        Text(
          "Проверьте Mac: QtClean найдёт сборки, кэши, рабочие копии и объекты Docker и покажет, что лежит на дне."
        )
        .font(Theme.body).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
        Button("Начать проверку") { store.scan() }.buttonStyle(.pill).disabled(store.busy != nil)
      }
    }
  }
}

/// What the layers of the cross-section are.
private struct TankLabels: View {
  let depths: Depths
  let known: Bool

  var body: some View {
    GeometryReader { box in
      let level = depths.level
      let surface = box.size.height * (1 - level.water)
      let bed = box.size.height * (1 - level.sediment)
      if depths.disk != nil {
        tag("занято \(Int((level.water * 100).rounded())) %", Theme.current)
          .frame(maxWidth: .infinity, alignment: .trailing)
          .offset(y: level.water > 0.14 ? surface + 9 : max(4, surface - 22))
      }
      if known, level.sediment > 0 {
        HStack(spacing: Theme.Fathom.three) {
          tag("хвосты \(Int((level.sediment * 100).rounded())) % диска", Theme.sand)
          if level.ready > 0 { tag("верхний слой можно убрать сейчас", Theme.shell) }
        }
        .offset(y: max(surface + 30, bed - 24))
      }
    }
    .padding(.horizontal, Theme.Fathom.three)
  }
  private func tag(_ text: String, _ tint: Color) -> some View {
    HStack(spacing: Theme.Fathom.one) {
      Circle().fill(tint).frame(width: 6, height: 6)
      Text(text).font(Theme.label).foregroundStyle(Theme.foam).lineLimit(1)
    }
  }
}
