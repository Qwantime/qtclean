import AppKit
import SwiftUI

/// «Развернуть из файла…» in the archive's header: an export comes back without the archive.
/// In a narrow window it is a mark with the same words as its help.
struct UnpackButton: View {
  @ObservedObject var archive: Archive
  let wide: Bool
  var body: some View {
    Button {
      archive.unpackFile()
    } label: {
      if wide { Text("Развернуть из файла…") } else { Image(systemName: "tray.and.arrow.down") }
    }
    .buttonStyle(.quiet).disabled(archive.sheet != nil).help("Развернуть из файла…")
    .accessibilityLabel("Развернуть из файла").accessibilityIdentifier("archive-unpack")
  }
}

/// «Развернуть из файла»: what the file says about itself, as plain lines, where the project
/// goes and the password; then the run by its stages and, at the end, the folder in Finder.
struct UnpackSheet: View {
  @ObservedObject var unpack: Unpack
  /// The folders the inventory scanned: the file's old place is offered back only inside them.
  let roots: [String]
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    SheetFrame(title: "Развернуть из файла", note: Archive.name(unpack.file)) {
      switch unpack.phase {
      case .form:
        ScrollView {
          form.padding(.horizontal, Theme.Fathom.five).padding(.bottom, Theme.Fathom.four)
        }
      case .running:
        StageProgress(
          stages: StageProgress.unpack, step: unpack.step,
          said: unpack.stopping
            ? "Остановка запрошена: движок убирает то, что успел распаковать."
            : "Пока проект не встал на место, папка назначения не тронута. Тома Docker заполняются после."
        )
        .padding(Theme.Fathom.five)
      case .done, .stopped:
        if let outcome = unpack.outcome {
          ArchiveOutcome(outcome: outcome).padding(Theme.Fathom.five)
        }
      }
    } actions: {
      actions
    }
    .frame(
      minWidth: 560, idealWidth: 600, maxWidth: 900, minHeight: 480, idealHeight: 600,
      maxHeight: 1000
    )
    .interactiveDismissDisabled(unpack.phase == .running)
  }
  @ViewBuilder private var actions: some View {
    switch unpack.phase {
    case .form:
      Spacer()
      Button("Отмена") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        .accessibilityIdentifier("unpack-cancel")
      Button("Развернуть") { unpack.start() }.buttonStyle(.pill).disabled(!unpack.ready)
        .accessibilityIdentifier("unpack-start")
    case .running:
      Spacer()
      Button(unpack.stopping ? "Останавливаем…" : "Остановить") { unpack.stop() }
        .buttonStyle(.quiet).disabled(unpack.stopping).accessibilityIdentifier("unpack-stop")
    case .done, .stopped:
      if unpack.phase == .done {
        Button("Показать в Finder") { unpack.show() }.buttonStyle(.quiet)
          .accessibilityIdentifier("unpack-reveal")
      }
      Spacer()
      Button("Готово") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
        .accessibilityIdentifier("unpack-done")
    }
  }

  @ViewBuilder private var form: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let failure = unpack.failure { warning(failure, font: Theme.body) }
      if unpack.reading {
        HStack(spacing: Theme.Fathom.two) {
          ProgressView().controlSize(.small)
          Text("Читаем описание файла…")
        }
        .font(Theme.note).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.four)
      } else if let said = unpack.said {
        warning(said, font: Theme.body)
      }
      if let manifest = unpack.manifest {
        label("В файле")
        facts(manifest)
        label("Куда")
        destination
        label("Пароль")
        SecureField(
          "", text: $unpack.password, prompt: Text("Пароль выгрузки").foregroundStyle(Theme.mist)
        )
        .textFieldStyle(.plain).font(Theme.body).accessibilityLabel("Пароль выгрузки")
        .accessibilityIdentifier("unpack-password")
        .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
        Text("Пароль задан при выгрузке и нигде не хранится. Без него файл не открыть.")
          .font(Theme.note).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.two)
      }
    }
  }
  /// The manifest: the project, when it was exported, what it holds and lacks. Each fact the
  /// file states is one plain line.
  private func facts(_ manifest: ExportManifest) -> some View {
    Grid(
      alignment: .leadingFirstTextBaseline, horizontalSpacing: Theme.Fathom.three,
      verticalSpacing: Theme.Fathom.two
    ) {
      fact("Проект", manifest.name)
      fact("Выгружен", manifest.takenAt.map { Date(timeIntervalSince1970: $0).stamp } ?? "—")
      fact("Сохранено", Board.text(manifest.bytes))
      GridRow {
        Text("Не вошли").font(Theme.note).foregroundStyle(Theme.mist)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          if manifest.paths.isEmpty {
            Text("ничего: папка сохранена целиком").font(Theme.body)
          } else {
            ForEach(Array(manifest.paths.enumerated()), id: \.offset) { _, path in
              Text(path).font(Theme.path).lineLimit(1).truncationMode(.middle)
            }
            if let more = manifest.more { Text(more).font(Theme.body) }
            Text("Их вернёт сборка или установка.").font(Theme.note).foregroundStyle(Theme.spray)
          }
        }
      }
      GridRow {
        Text("Тома Docker").font(Theme.note).foregroundStyle(Theme.mist)
        if manifest.volumes.isEmpty {
          Text("нет").font(Theme.body)
        } else {
          VStack(alignment: .leading, spacing: Theme.Fathom.one) {
            ForEach(manifest.volumes, id: \.self) { volume in
              HStack(spacing: Theme.Fathom.two) {
                InventoryControl(
                  kind: .checkbox(unpack.volumes.contains(volume)),
                  title: "Развернуть том " + volume, identifier: "unpack-volume-" + volume,
                  enabled: true
                ) { unpack.toggle(volume) }
                .fixedSize()
                Text(volume.plain(ExportManifest.longest)).font(Theme.body).lineLimit(1)
                  .truncationMode(.middle)
              }
            }
            Text(
              "Отмеченный том развернётся в том Docker с тем же именем: новый или пустой. Docker должен быть запущен."
            )
            .font(Theme.note).foregroundStyle(Theme.spray)
            .fixedSize(horizontal: false, vertical: true)
          }
        }
      }
    }
  }
  private func fact(_ title: String, _ value: String) -> some View {
    GridRow {
      Text(title).font(Theme.note).foregroundStyle(Theme.mist)
      Text(value).font(Theme.body).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
    }
  }
  /// Where the project goes: a folder the owner chooses. The place the file names is told, and
  /// offered back with a press only inside the inventory's roots.
  @ViewBuilder private var destination: some View {
    if let manifest = unpack.manifest {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.three) {
        Text("Проект лежал в " + manifest.place).font(Theme.note).foregroundStyle(Theme.spray)
          .lineLimit(1).truncationMode(.middle)
        Spacer(minLength: Theme.Fathom.two)
        if let back = Unpack.returnable(manifest.root, roots: roots) {
          Button("Вернуть на прежнее место") { unpack.choose(back) }.buttonStyle(.inline)
            .font(Theme.note).fixedSize().accessibilityLabel("Вернуть на прежнее место")
            .accessibilityIdentifier("unpack-back")
        }
      }
      .padding(.bottom, Theme.Fathom.two)
    }
    HStack(spacing: Theme.Fathom.three) {
      Text(unpack.target.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? "Папка не выбрана")
        .font(Theme.path).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
        .foregroundStyle(unpack.target == nil ? Theme.mist : Theme.foam)
        .padding(.horizontal, Theme.Fathom.two)
        .frame(maxWidth: .infinity, minHeight: Theme.Size.control, alignment: .leading)
        .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      Button("Выбрать папку…") {
        let message = "Новая или пустая папка: проект ляжет прямо в неё."
        if let path = NSOpenPanel.folder("Развернуть сюда", message: message) {
          unpack.choose(path)
        }
      }
      .buttonStyle(.quiet).accessibilityLabel("Выбрать папку для проекта")
      .accessibilityIdentifier("unpack-folder")
    }
    if let place = unpack.place, unpack.target != nil {
      warning(place, font: Theme.note)
    } else {
      Text("Новая или пустая папка. Проект ляжет прямо в неё.").font(Theme.note)
        .foregroundStyle(Theme.spray).padding(.vertical, Theme.Fathom.two)
    }
  }
  private func label(_ text: String) -> some View {
    SectionLabel(text).padding(.top, Theme.Fathom.four).padding(.bottom, Theme.Fathom.two)
  }
  private func warning(_ text: String, font: Font) -> some View {
    Label(text, systemImage: "exclamationmark.triangle").font(font)
      .foregroundStyle(Theme.amber).textSelection(.enabled)
      .fixedSize(horizontal: false, vertical: true).padding(.vertical, Theme.Fathom.two)
  }
}
