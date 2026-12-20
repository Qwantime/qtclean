import SwiftUI

/// «Выгрузка проекта harbor»: the form, then the run by its stages, then the file with its
/// SHA-256 and the way on: to Finder, or off this Mac with the file standing in for a snapshot.
struct ExportSheet: View {
  @ObservedObject var store: Store
  @ObservedObject var export: Export
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    SheetFrame(title: "Выгрузка проекта " + export.project.name, note: note) {
      switch export.phase {
      case .form:
        ScrollView {
          ExportForm(export: export).padding(.horizontal, Theme.Fathom.five)
            .padding(.bottom, Theme.Fathom.four)
        }
      case .running:
        StageProgress(
          stages: StageProgress.export, step: export.step,
          said: export.stopping
            ? "Остановка запрошена: движок убирает всё, что успел записать."
            : "Если остановить, движок уберёт всё, что успел записать: в папке ничего не останется."
        )
        .padding(Theme.Fathom.five)
      case .done:
        ScrollView { ExportDone(export: export).padding(Theme.Fathom.five) }
      case .stopped:
        ArchiveOutcome(outcome: .init(failed: true, title: Export.stopped))
          .padding(Theme.Fathom.five)
      }
    } actions: {
      actions
    }
    .frame(
      minWidth: 560, idealWidth: 620, maxWidth: 900, minHeight: 520, idealHeight: 660,
      maxHeight: 1000
    )
    // A run is not left behind by Escape: it ends with its file or its stop in this sheet.
    .interactiveDismissDisabled(export.phase == .running)
  }
  private var note: String? {
    export.phase == .done
      ? nil
      : "Проект станет одним файлом под паролем, рядом ляжет заметка о нём. Их можно унести в облако."
  }
  @ViewBuilder private var actions: some View {
    switch export.phase {
    case .form:
      Spacer()
      Button("Отмена") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        .accessibilityIdentifier("export-cancel")
      Button("Выгрузить") { export.start() }.buttonStyle(.pill).disabled(!export.ready)
        .accessibilityIdentifier("export-start")
    case .running:
      Spacer()
      Button(export.stopping ? "Останавливаем…" : "Остановить") { export.stop() }
        .buttonStyle(.quiet).disabled(export.stopping).accessibilityIdentifier("export-stop")
    case .done:
      Button("Показать в Finder") { export.show() }.buttonStyle(.quiet)
        .accessibilityIdentifier("export-reveal")
      Spacer()
      Button("Убрать проект с этого Mac…") { export.leave() }.buttonStyle(.quiet)
        .disabled(!store.boardIdle).accessibilityIdentifier("export-leave")
        .help("План удаления проекта, где этот файл заменяет снимок в архив.")
      Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
        .accessibilityIdentifier("export-done")
    case .stopped:
      Spacer()
      Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
        .accessibilityIdentifier("export-done")
    }
  }
}

/// The finished export: its figures, the file and the note beside it, and the SHA-256 that a
/// press copies.
struct ExportDone: View {
  @ObservedObject var export: Export

  var body: some View {
    if let receipt = export.receipt, let outcome = export.outcome {
      VStack(alignment: .leading, spacing: 0) {
        ArchiveOutcome(outcome: outcome)
        label("Файл")
        HStack(spacing: Theme.Fathom.three) {
          Tile(icon: "shippingbox", tint: Theme.current)
          VStack(alignment: .leading, spacing: Theme.Fathom.half) {
            Text(Archive.name(receipt.file)).font(Theme.strong).lineLimit(1)
              .truncationMode(.middle).textSelection(.enabled)
            Text(((receipt.file as NSString).deletingLastPathComponent as NSString)
              .abbreviatingWithTildeInPath)
              .font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
          }
        }
        Text(
          "Рядом лежит заметка " + Archive.name(receipt.note)
            + ": что в файле и как вернуть проект. Уносите их вместе."
        )
        .font(Theme.note).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
        .padding(.top, Theme.Fathom.two)
        label("SHA-256")
        Button {
          export.copySHA()
        } label: {
          HStack(spacing: Theme.Fathom.two) {
            Text(receipt.sha256).font(Theme.path).lineLimit(1).truncationMode(.middle)
            Spacer(minLength: Theme.Fathom.two)
            Image(systemName: export.copied ? "checkmark" : "doc.on.doc")
              .font(.system(size: 11, weight: .medium))
              .foregroundStyle(export.copied ? Theme.kelp : Theme.spray)
          }
          .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.control)
          .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain).help("Скопировать SHA-256")
        .accessibilityLabel("Скопировать SHA-256").accessibilityIdentifier("export-sha")
        Text(
          export.copied
            ? "SHA-256 скопирован."
            : "Нажмите, чтобы скопировать. По этой строке видно, что файл дошёл целым."
        )
        .font(Theme.note).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.two)
      }
    }
  }
  private func label(_ text: String) -> some View {
    SectionLabel(text).padding(.top, Theme.Fathom.four).padding(.bottom, Theme.Fathom.two)
  }
}

extension Export {
  /// «Готово. Файл 1,84 ГБ, проект занимал 6,2 ГБ.», what the file holds, and the engine's
  /// warnings.
  var outcome: Archive.Outcome? {
    guard let receipt else { return nil }
    let volumes = receipt.snapshots.filter { $0.kind == "volume" }.compactMap(\.name)
    var holds = "Сохранено " + Wording.size(receipt.saved) + ": папка проекта"
    if lean && !left.isEmpty { holds += " без сборок и зависимостей" }
    if !volumes.isEmpty {
      holds += (volumes.count == 1 ? " и том " : " и тома ") + volumes.joined(separator: ", ")
    }
    return Archive.Outcome(
      failed: false,
      title: "Готово. Файл " + Wording.size(receipt.bytes) + ", проект занимал "
        + Wording.size(bytes ?? receipt.saved) + ".",
      lines: [holds + "."] + receipt.warnings)
  }
}
