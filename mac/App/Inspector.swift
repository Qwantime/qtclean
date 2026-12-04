import SwiftUI

struct ResourceRow: View {
  @ObservedObject var store: Store
  let item: Finding
  let selected: Bool
  let relation: String?
  let inspect: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  var body: some View {
    HStack(spacing: 8) {
      if let pick = Pick(item) {
        Toggle(
          "Выбрать \(item.title)",
          isOn: Binding(get: { store.picks[pick.id] != nil }, set: { _ in store.toggle(pick) })
        ).labelsHidden().toggleStyle(.checkbox)
          .disabled(store.busy != nil || !store.canSelect(pick)).frame(width: 21)
      } else if item.cleanup != nil {
        Image(systemName: "rectangle.stack").font(.caption).foregroundStyle(Surface.teal).frame(
          width: 21)
      } else {
        Image(
          systemName: item.isDockerSummary || item.rule == "docker-vm"
            ? "rectangle.3.group" : item.verdict == .protected ? "lock" : "info.circle"
        )
        .font(.caption).foregroundStyle(.secondary).frame(width: 21)
      }
      Button(action: inspect) {
        HStack(spacing: 8) {
          Image(systemName: item.group.icon).foregroundStyle(Surface.tone(item.group)).frame(
            width: 24, height: 26
          )
          .background(Surface.tone(item.group).opacity(0.10), in: RoundedRectangle(cornerRadius: 6))
          VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
              Text(item.title).font(.body.weight(.medium)).lineLimit(1).truncationMode(.middle)
              if store.notes[item.id] != nil {
                Image(systemName: "text.bubble.fill").font(.caption2).foregroundStyle(.teal)
              }
              if let mark = store.notebook.entries[item.id]?.mark {
                Label(mark.label, systemImage: mark.icon).font(.caption).foregroundStyle(mark.tint)
              }
            }
            Text(relation ?? item.shortPath ?? item.evidence.first ?? item.group.label).font(
              .caption
            ).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            if let assessment = store.assessment(item) {
              HStack(spacing: 7) {
                if item.group == .build || item.rule == "docker-cache" {
                  StatusLabel(assessment: assessment)
                }
                Text(Assessment.date(assessment.at)).font(.caption.monospacedDigit())
                  .foregroundStyle(.secondary)
              }
            }
          }
          Spacer(minLength: 4)
          Text(store.finished.contains(item.id) ? "Готово" : item.size).font(
            .callout.monospacedDigit().weight(.medium)
          ).lineLimit(1)
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .medium))
            .foregroundStyle(.tertiary)
        }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
      }.buttonStyle(.plain)
    }.padding(.horizontal, 7).padding(.vertical, 7)
      .animation(reduceMotion ? nil : .easeOut(duration: 0.14), value: selected)
      .background(
        selected ? Surface.teal.opacity(0.13) : .clear, in: RoundedRectangle(cornerRadius: 6)
      )
      .contextMenu {
        Button("Сведения") { inspect() }
        if let path = item.path { Button("Показать в Finder") { reveal(path) } }
      }
  }
}

struct Inspector: View {
  @ObservedObject var store: Store
  let item: Finding
  @Binding var focusKey: String?
  let backTitle: String
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let open: (Finding) -> Void
  let project: (String) -> Void
  var discuss: (() -> Void)? = nil
  let close: () -> Void
  @State private var allNeighbours = false
  private var neighbours: [Finding] { store.index.related(to: item) }
  private var file: BackupInventory.File? {
    guard let focusKey else { return nil }
    return store.backupInventories[item.id]?.files.first { ReviewTarget(item, $0).key == focusKey }
  }
  private var target: ReviewTarget { ReviewTarget(item, file) }
  private var selection: Pick? {
    if let file { return Pick(item, copy: file) }
    return Pick(item)
  }
  private var reviewPath: String? {
    guard let path = item.path else { return nil }
    return file.map { URL(fileURLWithPath: path).appendingPathComponent($0.relative).path } ?? path
  }
  var body: some View {
    GeometryReader { geo in
      let columns = geo.size.width >= 900
      ScrollViewReader { scroll in
        ScrollView {
          VStack(alignment: .leading, spacing: 18) {
            HStack {
              Button(action: close) { Label(backTitle, systemImage: "chevron.backward") }
                .buttonStyle(.link).keyboardShortcut(.escape, modifiers: []).accessibilityLabel(
                  "Вернуться · " + backTitle)
              Spacer()
              if let discuss {
                Button(action: discuss) { Label("Обсудить в терминале", systemImage: "terminal") }
              }
            }
            header
            if columns {
              HStack(alignment: .top, spacing: 22) {
                VStack(alignment: .leading, spacing: 16) {
                  conversation
                  if item.hasBackupInventory { provenance }
                }.frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .leading, spacing: 12) {
                  if item.hasBackupInventory {
                    BackupContents(store: store, item: item, focusKey: $focusKey)
                  } else {
                    provenance
                  }
                }.frame(width: min(470, geo.size.width * 0.39), alignment: .leading)
              }
            } else {
              conversation
              if item.hasBackupInventory {
                BackupContents(store: store, item: item, focusKey: $focusKey)
              }
              provenance
            }
          }.padding(.horizontal, columns ? 28 : 20).padding(.vertical, 18)
            .frame(maxWidth: 1220, alignment: .leading).frame(
              maxWidth: .infinity, alignment: .leading
            ).id("review-top")
        }.onChange(of: focusKey) { _, _ in
          withAnimation(reduceMotion ? nil : .smooth(duration: 0.22)) {
            scroll.scrollTo("review-top", anchor: .top)
          }
        }
      }
    }.task(id: store.report?.scanId) { await store.inspectBackups(item) }
  }
  private var header: some View {
    VStack(alignment: .leading, spacing: 9) {
      if focusKey != nil {
        Button {
          focusKey = nil
        } label: {
          Label(item.title, systemImage: "chevron.backward")
        }.buttonStyle(.link)
      }
      HStack(alignment: .firstTextBaseline, spacing: 14) {
        Text(file?.relative ?? item.title).font(
          .system(size: 29, weight: .semibold, design: .rounded)
        ).textSelection(.enabled)
        Spacer(minLength: 8)
        Text(file.map { Finding.format($0.bytes) } ?? item.size).font(.title.monospacedDigit())
      }
      if let path = reviewPath {
        HStack {
          Text((path as NSString).abbreviatingWithTildeInPath).font(
            .system(.callout, design: .monospaced)
          ).foregroundStyle(.secondary).textSelection(.enabled)
          Button {
            reveal(path)
          } label: {
            Image(systemName: "arrow.up.forward.square")
          }.buttonStyle(.plain).help("Показать в Finder")
        }
      }
      if let assessment = file?.assessment ?? store.assessment(item) {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
          StatusLabel(assessment: assessment)
          Text(Assessment.date(assessment.at)).font(.callout.monospacedDigit())
          Text(assessment.reason).font(.callout).foregroundStyle(.secondary)
        }
      }
      if focusKey == nil || file != nil { decisions }
    }
  }
  @ViewBuilder private var conversation: some View {
    if focusKey == nil || file != nil {
      ReviewPanel(store: store, item: item, file: file).id(target.key)
    } else {
      Text(
        store.backupInventories[item.id] == nil
          ? "Проверяем выбранный файл…" : "Файл изменился или исчез после пометки."
      ).foregroundStyle(.secondary)
    }
  }
  private var provenance: some View {
    VStack(alignment: .leading, spacing: 10) {
      if let owners = store.index.owners[item.id], !owners.isEmpty {
        Divider()
        Text("Проекты").font(.headline)
        ForEach(owners) { p in
          Button {
            project(p.id)
          } label: {
            Label(p.name, systemImage: "folder").lineLimit(1)
          }.buttonStyle(.link).help(p.shortPath)
        }
      }
      if !neighbours.isEmpty {
        Divider()
        Text("Связанные объекты · \(neighbours.count)").font(.headline)
        ForEach(allNeighbours ? neighbours : Array(neighbours.prefix(8))) { f in
          Button {
            open(f)
          } label: {
            HStack {
              Image(systemName: f.group.icon)
              Text(f.title).lineLimit(2).truncationMode(.middle)
              Spacer()
              Image(systemName: "chevron.right").font(.caption2)
            }.contentShape(Rectangle())
          }.buttonStyle(.plain).font(.callout).help(f.title)
        }
        if neighbours.count > 8 {
          Button(
            allNeighbours ? "Свернуть связи" : "Показать все связи (\(neighbours.count))"
          ) {
            allNeighbours.toggle()
          }.buttonStyle(.link)
        }
      }
      if !item.evidence.isEmpty {
        Divider()
        Text("Основания").font(.headline)
        ForEach(Array(item.evidence.enumerated()), id: \.offset) { _, fact in
          Text(fact).font(.callout).textSelection(.enabled).fixedSize(
            horizontal: false, vertical: true)
        }
      }
      if item.partial { Text("Размер измерен частично.").foregroundStyle(.secondary) }
      if let note = store.notes[item.id] {
        Divider()
        Label(
          store.historical.contains(item.id)
            ? "Пометка из прошлой проверки" : "Пометка агента",
          systemImage: "text.bubble"
        ).font(.headline)
        Text(note).font(.callout).textSelection(.enabled)
      }

    }.frame(maxWidth: .infinity, alignment: .leading)
  }
  private var decisions: some View {
    VStack(alignment: .leading, spacing: 7) {
      if let retained = file?.duplicate?.retained {
        Label("Останется " + retained, systemImage: "equal.circle").font(.caption)
          .foregroundStyle(Surface.teal).textSelection(.enabled)
      }
      if file != nil, let held = store.notebook.entries[item.id]?.mark, held.holds {
        Text("Пометка папки «" + held.label + "» защищает её файлы.").font(.caption)
          .foregroundStyle(.secondary)
      } else if store.notebook.entries[target.key]?.mark == .discard, selection == nil {
        Text(
          file == nil && item.hasBackupInventory
            ? "Выберите проверенную копию в списке файлов."
            : "Пометка сохранена для ручного разбора."
        )
        .font(.caption).foregroundStyle(.secondary)
      }
      HStack(spacing: 6) {
        let kept = store.notebook.entries[target.key]?.mark == .keep
        Button {
          store.setMark(kept ? nil : .keep, target: target)
        } label: {
          Label("Оставить", systemImage: kept ? "checkmark.shield.fill" : "shield")
        }.controlSize(.small).foregroundStyle(kept ? Color.green : .primary).disabled(
          store.busy != nil)
        MarkMenu(store: store, target: target)
        if let pick = selection {
          let picked = store.picks[pick.id] != nil
          Button {
            store.toggle(pick)
          } label: {
            Label(
              picked ? "Выбрано" : "Выбрать",
              systemImage: picked ? "checkmark.circle.fill" : "trash")
          }.controlSize(.small).disabled(store.busy != nil || !store.canSelect(pick))
            .help("Выбрать для подтверждения внизу окна")
        }
      }
    }
  }
}
