import SwiftUI

/// Files with the same content. In every group one copy stays; the owner picks the others.
struct CopiesPage: View {
  @ObservedObject var store: Store
  @ObservedObject var hunt: FileHunt
  let wide: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      FileSearchBar(store: store, hunt: hunt, kind: .copies, wide: wide)
      Seam()
      if let found = hunt.copies {
        if found.groups.isEmpty {
          EmptyNote(
            title: "Одинаковых файлов не нашлось",
            text: "Попробуйте порог поменьше или всю домашнюю папку.", icon: "doc.on.doc")
        } else {
          result(found)
        }
      } else if let failure = hunt.failure[.copies] {
        EmptyNote(title: "Поиск не удался", text: failure, icon: "exclamationmark.triangle")
      } else if hunt.searching == .copies {
        EmptyNote(
          title: "Сравниваем файлы",
          text: "Сначала по размеру, потом по началу и концу, совпавшие — целиком по SHA-256.",
          icon: "hourglass")
      } else {
        EmptyNote(
          title: "Поиск ещё не запускали",
          text:
            "Одинаковыми считаются файлы с совпадающим содержимым. Жёсткие ссылки на один файл копиями не считаются.",
          icon: "doc.on.doc")
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
  private func result(_ found: FileHunt.Copies) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.three) {
        VStack(alignment: .leading, spacing: 1) {
          Sounding(bytes: found.wasted, size: 20, tint: Theme.shell)
          Text(
            "вернётся, если оставить по одной копии · \(found.groups.count) "
              + numberWord(found.groups.count, "группа", "группы", "групп")
          )
          .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
        }
        Spacer(minLength: Theme.Fathom.two)
        Button(wide ? "Выбрать лишние во всех группах" : "Выбрать лишние") {
          Task { await hunt.chooseExtras() }
        }
          .buttonStyle(.quiet).disabled(store.busy != nil || !hunt.checking.isEmpty)
          .accessibilityIdentifier("choose-extras")
      }
      .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
      if found.limited {
        Label(
          "Сравнение остановилось на пределе: часть файлов не прочитана до конца.",
          systemImage: "exclamationmark.triangle"
        )
        .font(Theme.note).foregroundStyle(Theme.amber).padding(.horizontal, Theme.Fathom.six)
        .padding(.bottom, Theme.Fathom.two)
      }
      Seam()
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(found.groups) { group in
            heading(group)
            ForEach(group.files) { file in
              copy(file, in: group).padding(.bottom, Theme.Fathom.half)
            }
          }
        }
        .padding(.horizontal, Theme.Fathom.three).padding(.bottom, Theme.Fathom.four)
      }
    }
  }
  private func heading(_ group: FileHunt.Group) -> some View {
    HStack(spacing: Theme.Fathom.two) {
      SectionLabel(
        "\(group.files.count) × " + Wording.size(group.bytes) + " · "
          + (group.files.first.map { ($0.path as NSString).lastPathComponent } ?? ""))
      Spacer()
      Text(group.wasted > 0 ? "вернётся " + Wording.size(group.wasted) : "место не занимают")
        .font(Theme.note).monospacedDigit().foregroundStyle(Theme.mist)
    }
    .padding(.horizontal, Theme.Fathom.three).padding(.top, Theme.Fathom.four)
    .padding(.bottom, Theme.Fathom.one)
  }
  @ViewBuilder private func copy(_ file: FileHunt.Copy, in group: FileHunt.Group) -> some View {
    let stays = hunt.kept[group.id] == file.path
    FileRow(
      hunt: hunt, path: file.path, bytes: nil, modified: file.modified, choosable: !stays,
      markTrails: true
    ) {
      if file.shared {
        Text(wide ? "общие блоки: не занимает места" : "общие блоки").font(Theme.label)
          .foregroundStyle(Theme.current)
          .lineLimit(1).help("Клон APFS: делит блоки с другой копией, удаление ничего не вернёт")
      }
      if stays {
        Text("остаётся").font(Theme.label).foregroundStyle(Theme.kelp)
          .padding(.horizontal, Theme.Fathom.two).frame(height: 20)
          .background(Theme.kelp.opacity(0.14), in: Capsule())
      } else {
        Button("Оставить эту") { hunt.keep(file.path, in: group) }.buttonStyle(.inline)
          .font(Theme.label).disabled(store.busy != nil)
          .help("Оставить эту копию, а остальные можно убрать")
      }
    }
  }
}
