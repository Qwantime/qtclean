import SwiftUI

/// The kinds of the owner's files the engine tells apart, as the pages name and mark them.
enum FileKind {
  static let order = [
    "video", "audio", "image", "archive", "disk", "package", "document", "database", "model",
    "other",
  ]
  static func title(_ kind: String) -> String {
    switch kind {
    case "video": "Видео"
    case "audio": "Аудио"
    case "image": "Изображения"
    case "archive": "Архивы"
    case "disk": "Образы дисков"
    case "package": "Установщики"
    case "document": "Документы"
    case "database": "Базы и дампы"
    case "model": "Модели ИИ"
    default: "Другое"
    }
  }
  static func icon(_ kind: String) -> String {
    switch kind {
    case "video": "film"
    case "audio": "music.note"
    case "image": "photo"
    case "archive": "doc.zipper"
    case "disk": "externaldrive"
    case "package": "shippingbox"
    case "document": "doc.text"
    case "database": "cylinder.split.1x2"
    case "model": "cpu"
    default: "doc"
    }
  }
  static func tint(_ kind: String) -> Color {
    switch kind {
    case "video": Theme.anemone
    case "audio": Theme.dusk
    case "image": Theme.algae
    case "archive": Theme.driftwood
    case "disk": Theme.surf
    case "database": Theme.amber
    case "model": Theme.shell
    default: Theme.slate
    }
  }
}

/// The head of a file page: what it finds, where it looks, from what size, and the search.
struct FileSearchBar: View {
  @ObservedObject var store: Store
  @ObservedObject var hunt: FileHunt
  let kind: FileHunt.Kind
  let wide: Bool
  @State private var diskAccess = DiskAccess.granted

  private var sizes: [(Int, String)] {
    kind == .large
      ? [(50, "50 МБ"), (200, "200 МБ"), (1000, "1 ГБ")]
      : [(1, "1 МБ"), (10, "10 МБ"), (100, "100 МБ")]
  }
  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      HStack(alignment: .center, spacing: Theme.Fathom.three) {
        Tile(
          icon: kind == .large ? "doc.badge.ellipsis" : "doc.on.doc", tint: Theme.current, size: 36)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text(kind == .large ? "Крупные файлы" : "Дубликаты").font(Theme.title)
            .tracking(Theme.tightening).lineLimit(1)
          Text(
            kind == .large
              ? "Ваши файлы, а не хвосты проектов: решаете, что из них лишнее, вы."
              : "Файлы с одинаковым содержимым: одна копия остаётся, лишние уходят в Корзину."
          )
          .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(2)
        }
        Spacer(minLength: Theme.Fathom.two)
      }
      HStack(spacing: Theme.Fathom.three) {
        Segments(
          label: "Где искать",
          options: [
            (.projects, wide ? "Папки проектов" : "Проекты"),
            (.home, wide ? "Вся домашняя папка" : "Дом"),
          ],
          selection: $hunt.scope)
        Segments(
          label: "Размер от",
          options: sizes,
          selection: Binding(
            get: { hunt.least[kind] ?? sizes[0].0 }, set: { hunt.least[kind] = $0 }))
        Spacer(minLength: 0)
        if hunt.searching == kind {
          ProgressView().controlSize(.small)
        }
        Button(hunt.searching == kind ? "Ищем…" : "Найти") {
          Task { await hunt.search(kind, roots: store.fileRoots) }
        }
        .buttonStyle(PillStyle()).disabled(hunt.searching != nil || store.busy != nil)
        .accessibilityIdentifier("search-" + (kind == .large ? "large" : "copies"))
      }
      if hunt.scope == .home && !diskAccess {
        Label(
          "Без полного доступа к диску macOS спросит о Загрузках, Документах и других папках.",
          systemImage: "lock.shield"
        )
        .font(Theme.note).foregroundStyle(Theme.amber).lineLimit(2)
      }
    }
    .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
  }
}

/// A file of the owner in a list: the checkbox, where it lies, when it changed, its size.
/// `mark` stands before the name, a kind's tile, or after it, notes about the copy.
struct FileRow<Mark: View>: View {
  @ObservedObject var hunt: FileHunt
  let path: String
  let bytes: Int64?
  let modified: Double?
  var choosable = true
  var markTrails = false
  @ViewBuilder let mark: Mark

  var body: some View {
    let reason = hunt.refused[path]
    let chosen = hunt.chosen[path] != nil
    HStack(spacing: Theme.Fathom.three) {
      if choosable {
        InventoryControl(
          kind: .checkbox(chosen), title: "Выбрать " + (path as NSString).lastPathComponent,
          identifier: "file-" + path, enabled: !hunt.checking.contains(path) && reason == nil
        ) { Task { await hunt.toggle(path) } }
        .fixedSize()
      } else {
        Image(systemName: "pin.fill").font(.system(size: 11)).foregroundStyle(Theme.kelp)
          .frame(width: 18)
      }
      if !markTrails { mark }
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text((path as NSString).lastPathComponent).font(Theme.body).lineLimit(1)
          .truncationMode(.middle).foregroundStyle(reason == nil ? Theme.foam : Theme.spray)
        if let reason {
          Label(reason, systemImage: "lock").font(Theme.note).foregroundStyle(Theme.amber)
            .lineLimit(1)
        } else {
          Text(
            ((path as NSString).deletingLastPathComponent as NSString).abbreviatingWithTildeInPath
              + (modified.map { " · " + Date(timeIntervalSince1970: $0).stamp } ?? "")
          )
          .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
        }
      }
      Spacer(minLength: Theme.Fathom.two)
      if markTrails { mark }
      if let bytes {
        Text(Wording.size(bytes)).font(Theme.sounding(13, .medium)).monospacedDigit()
          .foregroundStyle(chosen ? Theme.foam : Theme.spray)
      }
      Button {
        reveal(path)
      } label: {
        Image(systemName: "magnifyingglass")
      }
      .buttonStyle(.icon).help("Показать в Finder").accessibilityLabel("Показать в Finder")
    }
    .padding(.horizontal, Theme.Fathom.three).frame(minHeight: Theme.Size.row)
    .rowGround(chosen: chosen)
    .help(path)
  }
}
