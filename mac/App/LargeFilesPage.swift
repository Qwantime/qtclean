import SwiftUI

/// The owner's largest files by kind: the kinds with their totals beside the list.
struct LargeFilesPage: View {
  @ObservedObject var store: Store
  @ObservedObject var hunt: FileHunt
  let wide: Bool
  /// The kind the list is narrowed to; none shows every file.
  @State private var only: String?
  @State private var byDate = false

  /// The kinds found, in the engine's order, each with its count and size.
  static func kinds(_ files: [FileHunt.Big]) -> [(kind: String, count: Int, bytes: Int64)] {
    let grouped = Dictionary(grouping: files, by: \.kind)
    return FileKind.order.compactMap { kind in
      grouped[kind].map { (kind, $0.count, $0.map(\.bytes).reduce(0, +)) }
    }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      FileSearchBar(store: store, hunt: hunt, kind: .large, wide: wide)
      Seam()
      if let found = hunt.large {
        if found.files.isEmpty {
          EmptyNote(
            title: "Крупных файлов не нашлось",
            text: "Попробуйте порог поменьше или всю домашнюю папку.", icon: "doc.badge.ellipsis")
        } else {
          result(found)
        }
      } else if let failure = hunt.failure[.large] {
        EmptyNote(title: "Поиск не удался", text: failure, icon: "exclamationmark.triangle")
      } else if hunt.searching == .large {
        EmptyNote(
          title: "Ищем крупные файлы",
          text: "Папки проектов читаются за десяток секунд, вся домашняя папка дольше.",
          icon: "hourglass")
      } else {
        EmptyNote(
          title: "Поиск ещё не запускали",
          text:
            "Выберите, где искать и от какого размера, и нажмите «Найти». Приложения, их данные в Library и служебные папки Git не просматриваются.",
          icon: "doc.badge.ellipsis")
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
  private func result(_ found: FileHunt.Large) -> some View {
    let kinds = Self.kinds(found.files)
    let shown = found.files.filter { only == nil || $0.kind == only }.sorted {
      byDate
        ? ($0.modified ?? 0, $0.path) < ($1.modified ?? 0, $1.path)
        : ($0.bytes, $1.path) > ($1.bytes, $0.path)
    }
    return HStack(alignment: .top, spacing: 0) {
      if wide {
        ScrollView {
          VStack(alignment: .leading, spacing: Theme.Fathom.half) {
            kindRow(nil, count: found.count, bytes: found.total)
            ForEach(kinds, id: \.kind) { kindRow($0.kind, count: $0.count, bytes: $0.bytes) }
          }
          .padding(Theme.Fathom.three)
        }
        .frame(width: 236)
        Rectangle().fill(Theme.seam).frame(width: 1)
      }
      VStack(alignment: .leading, spacing: 0) {
        HStack(spacing: Theme.Fathom.three) {
          if !wide {
            Menu {
              Button("Все файлы") { only = nil }
              ForEach(kinds, id: \.kind) { entry in
                Button(FileKind.title(entry.kind)) { only = entry.kind }
              }
            } label: {
              Text(only.map(FileKind.title) ?? "Все файлы")
            }
            .quietMenu()
          }
          Text(
            "\(shown.count) " + numberWord(shown.count, "файл", "файла", "файлов") + " от "
              + "\(hunt.least[.large] ?? 50) МБ"
          )
          .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
          Spacer(minLength: 0)
          Segments(
            label: "Порядок", options: [(false, "По размеру"), (true, "По дате")],
            selection: $byDate)
        }
        .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
        if found.limited {
          Label(
            "Поиск остановился на пределе: показано найденное до этого места.",
            systemImage: "exclamationmark.triangle"
          )
          .font(Theme.note).foregroundStyle(Theme.amber).padding(.horizontal, Theme.Fathom.five)
          .padding(.bottom, Theme.Fathom.two)
        }
        Seam()
        ScrollView {
          LazyVStack(spacing: Theme.Fathom.half) {
            ForEach(shown) { file in
              FileRow(hunt: hunt, path: file.path, bytes: file.bytes, modified: file.modified) {
                Tile(icon: FileKind.icon(file.kind), tint: FileKind.tint(file.kind))
              }
            }
          }
          .padding(Theme.Fathom.three)
        }
      }
    }
  }
  private func kindRow(_ kind: String?, count: Int, bytes: Int64) -> some View {
    let active = only == kind
    return Button {
      only = kind
    } label: {
      HStack(spacing: Theme.Fathom.two) {
        Tile(
          icon: kind.map(FileKind.icon) ?? "square.stack.3d.up",
          tint: kind.map(FileKind.tint) ?? Theme.current)
        VStack(alignment: .leading, spacing: 0) {
          Text(kind.map(FileKind.title) ?? "Все файлы").font(Theme.strong).lineLimit(1)
          Text("\(count) " + numberWord(count, "файл", "файла", "файлов")).font(Theme.note)
            .foregroundStyle(Theme.mist)
        }
        Spacer(minLength: Theme.Fathom.one)
        Text(Wording.size(bytes)).font(Theme.sounding(13, .medium)).monospacedDigit()
          .foregroundStyle(Theme.spray).lineLimit(1)
      }
      .padding(.horizontal, Theme.Fathom.two).frame(height: 44).contentShape(Rectangle())
      .rowGround(chosen: active)
    }
    .buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
  }
}
