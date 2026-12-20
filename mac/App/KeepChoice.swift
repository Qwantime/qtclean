import AppKit
import SwiftUI

/// «Что сохранить перед удалением» at the top of the whole-project sheet: a snapshot into the
/// archive, a proven export, or nothing. A press asks the plan again. Until a plan has said
/// whether the archive is set up, nothing is selected and the sheet says what it waits for.
struct KeepChoice: View {
  @ObservedObject var board: Board
  let sheet: Board.Sheet

  static let nothing =
    "Папка уйдёт в Корзину и вернётся из неё, пока Корзина не очищена. Объекты Docker останутся на месте."

  /// While nobody knows whether the archive is set up: the plan that will tell is on its way,
  /// or it failed.
  static func status(_ sheet: Board.Sheet) -> String? {
    guard sheet.kind == .whole, sheet.configured == nil else { return nil }
    return sheet.asking ? "Проверяем архив…" : "Не удалось узнать, настроен ли архив."
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      SectionLabel("Что сохранить перед удалением").padding(.top, Theme.Fathom.four)
        .padding(.bottom, Theme.Fathom.one)
      if let status = Self.status(sheet) { waiting(status) }
      option(
        .archive, title: "Снимок в архив",
        note: archiveNote, enabled: sheet.configured != false, id: "keep-archive")
      Seam()
      HStack(alignment: .center, spacing: Theme.Fathom.three) {
        let file = sheet.file
        option(
          file.map { .export($0) },
          title: file.map { "Выгрузка: " + Archive.name($0) } ?? "Выгрузка",
          note: file.map { ($0 as NSString).deletingLastPathComponent }.map {
            ($0 as NSString).abbreviatingWithTildeInPath
              + " · до первого удаления файл читается целиком и сверяется с заметкой."
          } ?? "Проверенный файл выгрузки этого проекта заменяет снимок.",
          enabled: file != nil, id: "keep-export")
        Button("Выбрать файл выгрузки…") {
          let message =
            "Файл выгрузки этого проекта: имя кончается на .qtclean.tar, рядом лежит заметка."
          if let file = NSOpenPanel.exportFile(message) { board.setKeep(.export(file)) }
        }
        .buttonStyle(.quiet).fixedSize().accessibilityIdentifier("keep-export-file")
        .accessibilityLabel("Выбрать файл выгрузки")
      }
      Seam()
      option(
        .nothing, title: "Ничего", note: Self.nothing, warn: sheet.keep == .nothing,
        id: "keep-none")
    }
    .disabled(board.running != nil || sheet.receipt != nil)
  }
  private var archiveNote: String {
    switch sheet.configured {
    case true?: "Папка и тома Docker проекта сохраняются в архив и проверяются до первого удаления."
    case false?: "Архив не настроен: снимок некуда сохранить."
    case nil: "Сохраняется, если архив настроен."
    }
  }
  /// What the sheet waits for before anything is chosen, and «Повторить» once the plan failed.
  private func waiting(_ status: String) -> some View {
    HStack(spacing: Theme.Fathom.two) {
      if sheet.asking {
        ProgressView().controlSize(.small)
      } else {
        Image(systemName: "exclamationmark.triangle").foregroundStyle(Theme.amber)
      }
      Text(status).font(Theme.note).foregroundStyle(sheet.asking ? Theme.spray : Theme.amber)
        .fixedSize(horizontal: false, vertical: true)
      Spacer(minLength: Theme.Fathom.two)
      if !sheet.asking {
        Button("Повторить") { Task { await board.askAgain() } }.buttonStyle(.quiet).fixedSize()
          .accessibilityIdentifier("keep-again")
      }
    }
    .padding(.vertical, Theme.Fathom.two)
  }

  /// One choice: a round mark, its name and what it means. A choice without its object, an
  /// export not yet picked, cannot be pressed.
  private func option(
    _ keep: Board.Keep?, title: String, note: String, enabled: Bool = true, warn: Bool = false,
    id: String
  ) -> some View {
    let on = keep != nil && sheet.keep == keep
    let usable = enabled && keep != nil
    return Button {
      if let keep { board.setKeep(keep) }
    } label: {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
        Image(systemName: on ? "largecircle.fill.circle" : "circle").font(.system(size: 13))
          .foregroundStyle(usable ? (on ? Theme.current : Theme.mist) : Theme.murk)
          .frame(width: 16)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text(title).font(Theme.strong).foregroundStyle(usable ? Theme.foam : Theme.murk)
            .fixedSize(horizontal: false, vertical: true)
          Text(note).font(Theme.note).foregroundStyle(warn ? Theme.amber : Theme.spray)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
      .padding(.vertical, Theme.Fathom.two)
      .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
    }
    .buttonStyle(.plain).disabled(!usable)
    .accessibilityLabel(title).accessibilityIdentifier(id)
    .accessibilityAddTraits(on ? .isSelected : [])
  }
}
