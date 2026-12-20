import AppKit
import SwiftUI

/// The records' settings: the folder of records and exports, and QtArchitect as the engine
/// finds it. Both are saved through the engine, which refuses a path it cannot use.
struct RecordSettings: View {
  @ObservedObject var records: Records

  var body: some View {
    SettingGroup(title: "Записки и выгрузки") {
      SettingRow(
        title: "Папка записок и выгрузок",
        note: records.probe?.folder.map { ($0 as NSString).abbreviatingWithTildeInPath }
          ?? "~/Documents/QtClean"
      ) {
        Button("Выбрать…") { Self.pickFolder(records) }.buttonStyle(.quiet)
          .accessibilityLabel("Выбрать папку записок и выгрузок")
          .accessibilityIdentifier("settings-records-folder")
      }
      Seam()
      SettingRow(title: "QtArchitect", note: Self.found(records)) {
        Button("Выбрать программу…") { Self.pickProgram(records) }.buttonStyle(.quiet)
          .accessibilityIdentifier("settings-records-program")
      }
    }
    .task { await records.look() }
  }
  /// «найден: 0.3.0, ~/.cargo/bin/qt-architect» only when the probe says so, or «не найден»;
  /// then the engine's sentence on a choice it refused, and on settings it could not take.
  static func found(_ records: Records) -> String {
    guard let probe = records.probe else { return records.probeFailure ?? "Проверяем…" }
    var said = "не найден: записки составлять нечем"
    if probe.found {
      let version = probe.version.map { $0.split(separator: " ").last.map(String.init) ?? $0 }
      let place = probe.path.map { ($0 as NSString).abbreviatingWithTildeInPath }
      let named = [version, place].compactMap { RecordWords.line($0) }
      said = "найден: " + named.joined(separator: ", ")
    }
    let more = [records.probeFailure, RecordWords.line(probe.warning)].compactMap { $0 }
    return ([said] + more).joined(separator: ". ")
  }
  /// The panel offers only a file named `qt-architect`, and folders to reach it.
  static func accepts(_ url: URL) -> Bool {
    url.hasDirectoryPath || url.lastPathComponent == "qt-architect"
  }
  /// The panel's filter, kept alive while the panel runs.
  private final class Filter: NSObject, NSOpenSavePanelDelegate {
    func panel(_ sender: Any, shouldEnable url: URL) -> Bool { RecordSettings.accepts(url) }
  }
  static func pickFolder(_ records: Records) {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.canCreateDirectories = true
    panel.prompt = "Выбрать"
    guard panel.runModal() == .OK, let url = panel.url else { return }
    Task { await records.choose(folder: url.path) }
  }
  static func pickProgram(_ records: Records) {
    let panel = NSOpenPanel()
    let filter = Filter()
    panel.delegate = filter
    panel.canChooseDirectories = false
    panel.canChooseFiles = true
    panel.treatsFilePackagesAsDirectories = true
    panel.message = "Программа QtArchitect: файл qt-architect."
    panel.prompt = "Выбрать"
    let chosen = panel.runModal() == .OK ? panel.url : nil
    withExtendedLifetime(filter) {}
    guard let url = chosen else { return }
    Task { await records.choose(program: url.path) }
  }
}

/// «Записки»: the records kept, newest first, with a search, and the folder they lie in.
struct RecordsPage: View {
  @ObservedObject var records: Records
  let wide: Bool
  @State private var query = ""

  /// The records whose title or project holds the query.
  static func found(_ listed: [RecordListing.Listed], _ query: String) -> [RecordListing.Listed] {
    let query = query.trimmingCharacters(in: .whitespaces)
    guard !query.isEmpty else { return listed }
    return listed.filter {
      $0.title.localizedCaseInsensitiveContains(query)
        || $0.name.localizedCaseInsensitiveContains(query)
    }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      header
      if let listing = records.listing, !listing.records.isEmpty {
        SearchInset(hint: "Найти по названию или проекту", text: $query)
          .padding(.horizontal, Theme.Fathom.six).padding(.bottom, Theme.Fathom.two)
        Seam()
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Self.found(listing.records, query)) { record in
              RecordRow(record: record, wide: wide) { records.open(file: record.file) }
              Seam().padding(.leading, Theme.Fathom.three)
            }
          }
          .padding(.horizontal, Theme.Fathom.three).padding(.vertical, Theme.Fathom.two)
        }
      } else if let failure = records.listFailure {
        EmptyNote(title: "Записки не прочитаны", text: failure, icon: "doc.text")
      } else if records.listing != nil {
        EmptyNote(
          title: "Записок пока нет",
          text:
            "Записка — описание проекта со ссылками на его код и историю; её пишет QtArchitect по кнопке «Записка…» на разборе проекта.",
          icon: "doc.text")
      } else {
        ProgressView().controlSize(.small).frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .task { await records.list() }
  }
  private var header: some View {
    HStack(alignment: .center, spacing: Theme.Fathom.three) {
      Tile(icon: "doc.text", tint: Theme.current, size: 36)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text("Записки").font(Theme.title).tracking(Theme.tightening).lineLimit(1)
        Text(records.listing.map { ($0.folder as NSString).abbreviatingWithTildeInPath } ?? " ")
          .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
        if let warning = RecordWords.line(records.listing?.warning) {
          Text(warning).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(2)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      if let folder = records.listing?.folder {
        Button("Открыть папку") { NSWorkspace.shared.open(URL(fileURLWithPath: folder)) }
          .buttonStyle(.quiet).accessibilityIdentifier("records-folder")
      }
    }
    .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
  }
}

/// One record: its title, project, date, state and cards; a mark when it is partial and a
/// quiet one when its project is no longer on this Mac.
struct RecordRow: View {
  let record: RecordListing.Listed
  let wide: Bool
  /// «Открыть»: the record opens when it is one, or is shown in Finder.
  let open: () -> Void

  var body: some View {
    let title = RecordWords.line(record.title) ?? "Записка"
    HStack(spacing: Theme.Fathom.three) {
      Tile(icon: "doc.text", tint: record.partial ? Theme.amber : Theme.current)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        HStack(spacing: Theme.Fathom.two) {
          Text(title).font(Theme.strong).lineLimit(1).truncationMode(.tail)
          if record.partial {
            Text("неполная").font(Theme.label).foregroundStyle(Theme.amber)
          }
          if record.unknown == true {
            Text("диск не отвечает").font(Theme.label).foregroundStyle(Theme.mist)
          }
        }
        Text(Self.line(record)).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
      }
      Spacer(minLength: Theme.Fathom.two)
      Button("Открыть", action: open)
        .buttonStyle(.inline).font(Theme.strong)
        .accessibilityLabel("Открыть записку " + title)
        .accessibilityIdentifier("records-open-" + record.file)
      Button {
        reveal(record.file)
      } label: {
        Image(systemName: "folder")
      }
      .buttonStyle(.icon).help("Показать в Finder")
      .accessibilityLabel("Показать записку в Finder")
      .accessibilityIdentifier("records-reveal-" + record.file)
    }
    .padding(.horizontal, Theme.Fathom.three).frame(minHeight: Theme.Size.row + 4).rowGround()
    .help(record.file)
  }
  /// «lantern · проекта нет на этом Mac · 20 нояб. 2026 г. · заброшен · 3 карточки».
  static func line(_ record: RecordListing.Listed) -> String {
    var parts = [RecordWords.line(record.name) ?? "—"]
    if record.inInventory == false { parts.append("проекта нет на этом Mac") }
    parts.append(Assessment.date(record.at))
    if let state = RecordWords.state(record.state) { parts.append(state) }
    if let cards = RecordWords.cards(record.cards) { parts.append(cards) }
    return parts.joined(separator: " · ")
  }
}
