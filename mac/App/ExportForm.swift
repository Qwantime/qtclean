import AppKit
import SwiftUI

/// What goes into an export, where the file goes and the password, before the run. Each part
/// says why the button is off while it is.
struct ExportForm: View {
  @ObservedObject var export: Export

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let failure = export.failure {
        Label(failure, systemImage: "exclamationmark.triangle").font(Theme.body)
          .foregroundStyle(Theme.amber).textSelection(.enabled)
          .fixedSize(horizontal: false, vertical: true).padding(.top, Theme.Fathom.three)
      }
      label("Что войдёт")
      HStack(spacing: Theme.Fathom.two) {
        Tile(icon: Category.workspace.icon, tint: Category.workspace.tone, size: 22)
          .frame(width: Theme.Size.tile)
        Text(export.project.shortPath).font(Theme.path).lineLimit(1).truncationMode(.middle)
        Spacer(minLength: Theme.Fathom.two)
        Text("папка проекта · " + Board.text(export.bytes)).font(Theme.note).monospacedDigit()
          .foregroundStyle(Theme.mist).lineLimit(1)
      }
      .frame(minHeight: 36)
      Seam()
      lean
      ForEach(export.volumes) { volume in
        Seam()
        row(volume)
      }
      if let hot = export.hot { warning(hot) }
      if export.reading {
        HStack(spacing: Theme.Fathom.two) {
          ProgressView().controlSize(.small)
          Text("Движок читает проект: сборки и тома Docker…")
        }
        .font(Theme.note).foregroundStyle(Theme.spray).padding(.vertical, Theme.Fathom.two)
      } else if let said = export.said {
        warning("План движка не составлен: " + said)
      }
      label("Куда")
      destination
      label("Пароль")
      HStack(spacing: Theme.Fathom.two) {
        secret("Пароль", $export.password, id: "export-password")
        secret("Ещё раз", $export.again, id: "export-again")
      }
      Text(
        "Не короче \(Export.shortest) символов. Пароль нигде не сохраняется. Без него файл не открыть."
      )
      .font(Theme.note).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      .padding(.top, Theme.Fathom.two)
      if !export.password.isEmpty || !export.again.isEmpty, let lock = export.lock {
        Text(lock).font(Theme.note).monospacedDigit().foregroundStyle(Theme.amber)
          .padding(.top, Theme.Fathom.one)
      }
    }
  }
  private func label(_ text: String) -> some View {
    SectionLabel(text).padding(.top, Theme.Fathom.four).padding(.bottom, Theme.Fathom.one)
  }
  private func warning(_ text: String) -> some View {
    Label(text, systemImage: "exclamationmark.triangle").font(Theme.note)
      .foregroundStyle(Theme.amber).textSelection(.enabled)
      .fixedSize(horizontal: false, vertical: true).padding(.vertical, Theme.Fathom.two)
  }

  /// «Без сборок и зависимостей»: what it leaves out and how much.
  private var lean: some View {
    let out = export.left.compactMap(\.bytes).reduce(0, +)
    let names = export.left.map { BoardText.place($0.path, root: export.project.path) }
    return HStack(alignment: .top, spacing: Theme.Fathom.two) {
      InventoryControl(
        kind: .checkbox(export.lean && !names.isEmpty), title: "Без сборок и зависимостей",
        identifier: "export-lean", enabled: !names.isEmpty && !export.reading
      ) { export.lean.toggle() }
      .fixedSize().frame(width: Theme.Size.tile).padding(.top, 1)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text("Без сборок и зависимостей").font(Theme.body)
          Spacer(minLength: Theme.Fathom.two)
          if out > 0 {
            Text("−\u{00A0}" + Wording.size(out)).font(Theme.note).monospacedDigit()
              .foregroundStyle(export.lean ? Theme.mist : Theme.murk).lineLimit(1)
          }
        }
        Text(Self.leaving(export)).font(Theme.note)
          .foregroundStyle(export.said == nil ? Theme.spray : Theme.amber)
          .fixedSize(horizontal: false, vertical: true)
      }
    }
    .padding(.vertical, Theme.Fathom.two)
  }
  /// What «Без сборок и зависимостей» leaves out, or why it leaves out nothing.
  static func leaving(_ export: Export) -> String {
    if export.said != nil { return Export.blind }
    let names = export.left.map { BoardText.place($0.path, root: export.project.path) }
    return names.isEmpty
      ? "Сборок и зависимостей в проекте не найдено: папка войдёт целиком."
      : "Не войдут: " + names.joined(separator: ", ") + ". Их вернёт сборка или установка."
  }
  /// A volume with its tick, or with the reason it cannot be read now.
  private func row(_ volume: Export.Volume) -> some View {
    HStack(alignment: .top, spacing: Theme.Fathom.two) {
      if volume.reason == nil {
        InventoryControl(
          kind: .checkbox(!export.skipped.contains(volume.name)), title: "Том " + volume.name,
          identifier: "export-volume-" + volume.name, enabled: true
        ) { export.toggle(volume.name) }
        .fixedSize().frame(width: Theme.Size.tile).padding(.top, 1)
      } else {
        Image(systemName: "minus.circle").font(.system(size: 12)).foregroundStyle(Theme.murk)
          .frame(width: Theme.Size.tile, height: 18)
      }
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          Text(volume.name).font(Theme.body).lineLimit(1).truncationMode(.middle)
            .foregroundStyle(volume.reason == nil ? Theme.foam : Theme.spray)
          Spacer(minLength: Theme.Fathom.two)
          Text("том Docker · " + Board.text(volume.bytes)).font(Theme.note).monospacedDigit()
            .foregroundStyle(Theme.mist).lineLimit(1)
        }
        if let reason = volume.reason {
          Text(reason).font(Theme.note).foregroundStyle(Theme.amber)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
    }
    .padding(.vertical, Theme.Fathom.two)
  }

  /// The folder, how much room the export needs against what the disk has, or why not there.
  @ViewBuilder private var destination: some View {
    HStack(spacing: Theme.Fathom.three) {
      Text((export.folder as NSString).abbreviatingWithTildeInPath).font(Theme.path).lineLimit(1)
        .truncationMode(.middle).textSelection(.enabled).padding(.horizontal, Theme.Fathom.two)
        .frame(maxWidth: .infinity, minHeight: Theme.Size.control, alignment: .leading)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      Button("Выбрать папку…") {
        let message = "Папка вне проекта: в неё лягут файл выгрузки и заметка о нём."
        if let path = NSOpenPanel.folder("Выгрузить сюда", message: message) {
          export.choose(path)
        }
      }
      .buttonStyle(.quiet).accessibilityLabel("Выбрать папку выгрузки")
      .accessibilityIdentifier("export-folder")
    }
    if let place = export.place {
      warning(place)
    } else {
      Text(room).font(Theme.note).monospacedDigit().foregroundStyle(Theme.spray)
        .fixedSize(horizontal: false, vertical: true).padding(.vertical, Theme.Fathom.two)
    }
  }
  private var room: String {
    let free = export.free.map { " Свободно " + Wording.size($0) + "." } ?? ""
    guard let need = export.need else {
      return "Сколько места нужно, станет ясно, когда движок измерит проект." + free
    }
    return "Нужно около " + Wording.size(need) + ": вдвое больше, чем сохраняется." + free
  }
  private func secret(_ hint: String, _ text: Binding<String>, id: String) -> some View {
    SecureField("", text: text, prompt: Text(hint).foregroundStyle(Theme.mist))
      .textFieldStyle(.plain).font(Theme.body).accessibilityLabel(hint)
      .accessibilityIdentifier(id)
      .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
      .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
  }
}
