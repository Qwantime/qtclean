import AppKit
import SwiftUI

/// What a snapshot of a project takes and what it leaves, read from the report.
extension Store {
  /// Dependency and build folders of the project the report lists. An install or a build
  /// brings them back, so a snapshot leaves them out.
  func archiveExcludes(_ project: Project) -> [Finding] {
    index.ids(in: project).compactMap { index.items[$0] }.filter { item in
      (item.group == .build || item.group == .packages) && !hasLeft(item)
        && (item.path?.hasPrefix(project.path + "/") ?? false)
    }
    .sorted { ($0.path ?? "") < ($1.path ?? "") }
  }
  /// Docker volumes the report links to the project. They are there when Docker ran.
  func archiveVolumes(_ project: Project) -> [Finding] {
    index.ids(in: project).compactMap { index.items[$0] }
      .filter { $0.rule == "docker-volume" && !hasLeft($0) }.sorted { $0.title < $1.title }
  }
}

/// The sheets of the archive hang on the window from one place.
struct ArchiveSheets: View {
  @ObservedObject var store: Store
  @ObservedObject var archive: Archive
  var body: some View {
    Color.clear.frame(width: 0, height: 0).accessibilityHidden(true)
      .sheet(item: $archive.sheet, onDismiss: handOff) { sheet in
        switch sheet {
        case .setup: ArchiveSetupSheet(archive: archive)
        case .backup(let project): BackupSheet(store: store, archive: archive, project: project)
        case .restore(let snapshot): RestoreSheet(archive: archive, snapshot: snapshot)
        case .export(let export): ExportSheet(store: store, export: export)
        case .unpack(let unpack): UnpackSheet(unpack: unpack, roots: store.report?.roots ?? [])
        }
      }
  }
  /// The sheet the closed one handed over to opens now.
  private func handOff() {
    let next = archive.handoff
    archive.handoff = nil
    next?()
  }
}

/// «В архив…»: what goes into the snapshot, what stays out, an optional label, then the run.
struct BackupSheet: View {
  @ObservedObject var store: Store
  @ObservedObject var archive: Archive
  let project: Project
  @State private var label = ""
  @State private var skipped: Set<String> = []
  @State private var started = false
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let volumes = store.archiveVolumes(project)
    let excludes = store.archiveExcludes(project)
    SheetFrame(
      title: "В архив: " + project.name,
      note: "Снимок папки проекта и его томов Docker. Из архива он разворачивается обратно целиком."
    ) {
      if let job = archive.job {
        ArchiveProgress(job: job, cancel: archive.cancel).padding(Theme.Fathom.five)
      } else if started, let outcome = archive.outcome {
        ArchiveOutcome(outcome: outcome).padding(Theme.Fathom.five)
      } else {
        ScrollView { form(volumes, excludes).padding(Theme.Fathom.five) }
      }
    } actions: {
      Spacer()
      if archive.job != nil {
        Button("Свернуть") { dismiss() }.buttonStyle(.quiet)
          .help("Снимок сохраняется дальше. Ход виден на странице «Архив».")
      } else if started, archive.outcome != nil {
        Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
      } else {
        Button("Отмена") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        Button("Сохранить снимок") {
          started = true
          archive.backup(
            project, excludes: excludes.compactMap(\.path),
            volumes: volumes.map(\.title).filter { !skipped.contains($0) }, label: label)
        }
        .buttonStyle(.pill).disabled(!archive.usable)
      }
    }
    .frame(width: 560, height: 520)
  }
  @ViewBuilder private func form(_ volumes: [Finding], _ excludes: [Finding]) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if !archive.usable {
        Label(
          archive.status?.problem ?? "Архив недоступен. Проверьте его настройки.",
          systemImage: "exclamationmark.triangle"
        )
        .font(Theme.note).foregroundStyle(Theme.amber).padding(.bottom, Theme.Fathom.three)
      }
      SectionLabel("Попадёт в снимок").padding(.bottom, Theme.Fathom.one)
      line(icon: Category.workspace.icon, tint: Category.workspace.tone) {
        Text(project.shortPath).font(Theme.path).lineLimit(1).truncationMode(.middle)
        Spacer(minLength: Theme.Fathom.two)
        Text("папка проекта").font(Theme.note).foregroundStyle(Theme.mist)
      }
      ForEach(volumes) { volume in
        Seam()
        HStack(spacing: Theme.Fathom.two) {
          InventoryControl(
            kind: .checkbox(!skipped.contains(volume.title)), title: "Том " + volume.title,
            identifier: "archive-volume-" + volume.title, enabled: true
          ) { skipped.formSymmetricDifference([volume.title]) }
          .fixedSize().frame(width: Theme.Size.tile)
          Text(volume.title).font(Theme.body).lineLimit(1).truncationMode(.middle)
          Spacer(minLength: Theme.Fathom.two)
          Text("том Docker · " + volume.size).font(Theme.note).monospacedDigit()
            .foregroundStyle(Theme.mist)
        }
        .frame(height: 36)
      }
      SectionLabel("Останется вне снимка").padding(.top, Theme.Fathom.five)
        .padding(.bottom, Theme.Fathom.one)
      if excludes.isEmpty {
        Text("Отчёт не нашёл в проекте папок зависимостей и сборок: папка сохранится целиком.")
          .font(Theme.note).foregroundStyle(Theme.spray).padding(.vertical, Theme.Fathom.two)
      } else {
        ForEach(Array(excludes.enumerated()), id: \.element.id) { index, item in
          if index > 0 { Seam() }
          line(icon: item.group.icon, tint: item.group.tone) {
            Text(String((item.path ?? "").dropFirst(project.path.count + 1))).font(Theme.path)
              .lineLimit(1).truncationMode(.middle)
            Spacer(minLength: Theme.Fathom.two)
            Text(item.size).font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
          }
          .help(item.title)
        }
        Text("Зависимости и сборки возвращает установка пакетов или сборка проекта.")
          .font(Theme.note).foregroundStyle(Theme.mist).padding(.top, Theme.Fathom.two)
      }
      SectionLabel("Подпись").padding(.top, Theme.Fathom.five).padding(.bottom, Theme.Fathom.two)
      TextField(
        "", text: $label,
        prompt: Text("Необязательно. Например: перед чисткой").foregroundStyle(Theme.mist)
      )
      .textFieldStyle(.plain).font(Theme.body).accessibilityLabel("Подпись снимка")
      .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
      .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
    }
  }
  private func line(icon: String, tint: Color, @ViewBuilder _ content: () -> some View)
    -> some View
  {
    HStack(spacing: Theme.Fathom.two) {
      Tile(icon: icon, tint: tint, size: 22).frame(width: Theme.Size.tile)
      content()
    }
    .frame(height: 36)
  }
}

/// «Развернуть…»: a project goes back to its place when that is free, otherwise to a folder
/// the owner picks. A volume snapshot goes into a named Docker volume.
struct RestoreSheet: View {
  @ObservedObject var archive: Archive
  let snapshot: VaultSnapshot
  @State private var elsewhere: Bool
  @State private var folder: String?
  @State private var volume: String
  @State private var replace = false
  @State private var started = false
  @Environment(\.dismiss) private var dismiss

  init(archive: Archive, snapshot: VaultSnapshot) {
    self.archive = archive
    self.snapshot = snapshot
    _elsewhere = State(initialValue: !Self.free(snapshot.paths.first))
    _volume = State(initialValue: snapshot.volume ?? "")
  }
  /// A folder that is gone or empty can take the snapshot back.
  static func free(_ path: String?) -> Bool {
    guard let path else { return false }
    guard FileManager.default.fileExists(atPath: path) else { return true }
    return (try? FileManager.default.contentsOfDirectory(atPath: path))?.isEmpty == true
  }
  /// Where the engine is asked to unfold, once the owner has said enough.
  var place: VaultPlace? {
    if snapshot.isVolume {
      let name = volume.trimmingCharacters(in: .whitespaces)
      return name.isEmpty ? nil : .volume(name, replace: replace)
    }
    return elsewhere ? folder.map(VaultPlace.folder) : .original
  }
  var body: some View {
    SheetFrame(
      title: "Развернуть снимок",
      note: snapshot.subject + " · " + (snapshot.date?.stamp ?? snapshot.time)
        + (snapshot.bytes.map { " · " + Wording.size($0) } ?? "")
    ) {
      if let job = archive.job {
        ArchiveProgress(job: job, cancel: archive.cancel).padding(Theme.Fathom.five)
      } else if started, let outcome = archive.outcome {
        ArchiveOutcome(outcome: outcome).padding(Theme.Fathom.five)
      } else {
        VStack(alignment: .leading, spacing: 0) {
          if snapshot.isVolume { intoVolume } else { intoFolder }
        }
        .padding(.horizontal, Theme.Fathom.five)
      }
    } actions: {
      Spacer()
      if archive.job != nil {
        Button("Свернуть") { dismiss() }.buttonStyle(.quiet)
      } else if started, archive.outcome != nil {
        Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
      } else {
        Button("Отмена") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        Button("Развернуть") {
          guard let place else { return }
          started = true
          archive.restore(snapshot, to: place)
        }
        .buttonStyle(.pill).disabled(place == nil)
      }
    }
    .frame(width: 560, height: 380)
  }
  @ViewBuilder private var intoFolder: some View {
    let original = snapshot.paths.first
    let free = Self.free(original)
    let home = original.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? ""
    SettingRow(
      title: "Куда",
      note: free
        ? "Прежнего места сейчас нет или оно пусто: снимок может вернуться туда."
        : "Папка \(home) существует и не пуста. Снимок разворачивается только в новую или пустую папку.",
      stacked: true
    ) {
      if free {
        Segments(
          label: "Куда развернуть",
          options: [(false, "На прежнее место"), (true, "В другую папку")],
          selection: $elsewhere, stretch: true)
      }
    }
    Seam()
    if elsewhere {
      SettingRow(
        title: folder.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? "Папка не выбрана",
        note: "Новая или пустая папка. Файлы лягут прямо в неё."
      ) {
        Button("Выбрать папку…") { choose() }.buttonStyle(.quiet)
      }
    } else {
      SettingRow(title: home, note: "Папка проекта появится на прежнем месте.") { EmptyView() }
    }
  }
  @ViewBuilder private var intoVolume: some View {
    SettingRow(
      title: "Том Docker",
      note: "Том с таким именем будет создан, если его нет. Docker должен быть запущен.",
      stacked: true
    ) {
      TextField("", text: $volume, prompt: Text("Имя тома").foregroundStyle(Theme.mist))
        .textFieldStyle(.plain).font(Theme.path).accessibilityLabel("Имя тома Docker")
        .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
    }
    Seam()
    SettingRow(
      title: "Заменить содержимое тома",
      note:
        "Если в томе уже есть данные, они будут удалены перед разворотом. Без этого непустой том останется нетронутым."
    ) {
      Toggle("Заменить содержимое тома", isOn: $replace).labelsHidden().toggleStyle(.switch)
        .tint(Theme.coral).controlSize(.small)
    }
  }
  private func choose() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.canCreateDirectories = true
    panel.prompt = "Развернуть сюда"
    if panel.runModal() == .OK, let url = panel.url { folder = url.path }
  }
}
