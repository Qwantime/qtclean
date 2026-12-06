import SwiftUI

struct ResourceRow: View {
  @ObservedObject var store: Store
  let item: Finding
  let selected: Bool
  let relation: String?
  let inspect: () -> Void
  var body: some View {
    HStack(spacing: Theme.Fathom.two) {
      Group {
        if let pick = Pick(item) {
          InventoryControl(
            kind: .checkbox(store.picks[pick.id] != nil), title: "Выбрать \(item.title)",
            identifier: "choose-" + pick.id, enabled: store.busy == nil && store.canSelect(pick)
          ) { store.toggle(pick) }
          .fixedSize()
        } else {
          Image(
            systemName: item.cleanup != nil
              ? "rectangle.stack"
              : item.isDockerSummary || item.rule == "docker-vm"
                ? "rectangle.3.group" : item.verdict == .protected ? "lock" : "info.circle"
          )
          .font(.system(size: 11)).foregroundStyle(item.cleanup != nil ? Theme.current : Theme.murk)
        }
      }
      .frame(width: 22)
      Button(action: inspect) {
        HStack(spacing: Theme.Fathom.three) {
          Tile(icon: item.group.icon, tint: item.group.tone)
          VStack(alignment: .leading, spacing: Theme.Fathom.half) {
            HStack(spacing: Theme.Fathom.two) {
              Text(item.title).font(Theme.strong).lineLimit(1).truncationMode(.middle)
              if store.notes[item.id] != nil {
                Image(systemName: "text.bubble.fill").font(.system(size: 10))
                  .foregroundStyle(Theme.current)
              }
              if let mark = store.notebook.entries[item.id]?.mark {
                Label(mark.label, systemImage: mark.icon).font(Theme.label)
                  .foregroundStyle(mark.tint).lineLimit(1)
              }
              if let assessment = store.assessment(item),
                item.group == .build || item.rule == "docker-cache"
              {
                StatusLabel(assessment: assessment)
              }
            }
            Text(relation ?? item.shortPath ?? item.evidence.first ?? item.group.label)
              .font(Theme.note).foregroundStyle(selected ? Theme.spray : Theme.mist).lineLimit(1)
              .truncationMode(.middle)
          }
          Spacer(minLength: Theme.Fathom.one)
          Measure(
            size: store.finished.contains(item.id) ? "Готово" : item.size,
            date: store.assessment(item)?.at)
          // The last slot of every row kind is as wide as a control, so sizes line up.
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
            .foregroundStyle(Theme.murk).frame(width: Theme.Size.control + 8, alignment: .trailing)
            .padding(.trailing, Theme.Fathom.three)
        }
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
      }
      .buttonStyle(.plain)
    }
    .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
    .rowGround(chosen: selected)
    .contextMenu {
      Button("Сведения") { inspect() }
      if let path = item.path { Button("Показать в Finder") { reveal(path) } }
    }
  }
}

/// The right edge of a row: its size and, under it, when it last changed.
struct Measure: View {
  let size: String
  var date: Double? = nil
  var body: some View {
    VStack(alignment: .trailing, spacing: Theme.Fathom.half) {
      Text(size).font(Theme.sounding(13)).lineLimit(1)
      if let date {
        Text(Assessment.date(date)).font(Theme.note).monospacedDigit()
          .foregroundStyle(Theme.mist).lineLimit(1)
      }
    }
    .fixedSize()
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
      let columns = geo.size.width >= 820
      ScrollViewReader { scroll in
        ScrollView {
          VStack(alignment: .leading, spacing: Theme.Fathom.four) {
            HStack {
              Button(action: close) {
                Label(backTitle, systemImage: "chevron.backward").font(Theme.strong)
              }
              .buttonStyle(.inline).keyboardShortcut(.escape, modifiers: [])
              .accessibilityLabel("Вернуться · " + backTitle)
              Spacer()
              if let discuss {
                Button(action: discuss) { Label("Обсудить в терминале", systemImage: "terminal") }
                  .buttonStyle(.quiet)
              }
            }
            header
            if columns {
              HStack(alignment: .top, spacing: Theme.Fathom.six) {
                VStack(alignment: .leading, spacing: Theme.Fathom.four) {
                  conversation
                  if item.hasBackupInventory { provenance }
                }.frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .leading, spacing: Theme.Fathom.three) {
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
          }.padding(.horizontal, columns ? 28 : 20).padding(.vertical, Theme.Fathom.four)
            .frame(maxWidth: 1220, alignment: .leading).frame(
              maxWidth: .infinity, alignment: .leading
            ).id("review-top")
        }.onChange(of: focusKey) { _, _ in
          withAnimation(reduceMotion ? nil : Theme.Motion.ebb) {
            scroll.scrollTo("review-top", anchor: .top)
          }
        }
      }
    }.task(id: store.report?.scanId) { await store.inspectBackups(item) }
  }
  private var header: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      if focusKey != nil {
        Button {
          focusKey = nil
        } label: {
          Label(item.title, systemImage: "chevron.backward")
        }.buttonStyle(.inline)
      }
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.three) {
        Text(file?.relative ?? item.title).font(Theme.title).tracking(Theme.tightening)
          .textSelection(.enabled)
        Spacer(minLength: Theme.Fathom.two)
        if let bytes = file?.bytes ?? item.bytes {
          HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) {
            if file == nil, item.partial { Text("≥").font(Theme.sounding(16)) }
            Sounding(bytes: bytes, size: 26, tint: Theme.sand)
          }
        }
      }
      if let path = reviewPath {
        HStack(spacing: Theme.Fathom.two) {
          Text((path as NSString).abbreviatingWithTildeInPath).font(Theme.path)
            .foregroundStyle(Theme.mist).textSelection(.enabled)
          Button {
            reveal(path)
          } label: {
            Image(systemName: "arrow.up.forward.square")
          }.buttonStyle(.plain).foregroundStyle(Theme.spray).help("Показать в Finder")
            .accessibilityLabel("Показать в Finder")
        }
      }
      if let assessment = file?.assessment ?? store.assessment(item) {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
          StatusLabel(assessment: assessment)
          Text(Assessment.date(assessment.at)).font(Theme.body).monospacedDigit()
          Text(assessment.reason).font(Theme.body).foregroundStyle(Theme.spray)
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
      ).font(Theme.body).foregroundStyle(Theme.spray)
    }
  }
  private var provenance: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      if let owners = store.index.owners[item.id], !owners.isEmpty {
        Seam()
        SectionLabel("Проекты")
        ForEach(owners) { p in
          Button {
            project(p.id)
          } label: {
            Label(p.name, systemImage: "folder").lineLimit(1)
          }.buttonStyle(.inline).help(p.shortPath)
        }
      }
      if !neighbours.isEmpty {
        Seam()
        SectionLabel("Связанные объекты · \(neighbours.count)")
        ForEach(allNeighbours ? neighbours : Array(neighbours.prefix(8))) { f in
          Button {
            open(f)
          } label: {
            HStack(spacing: Theme.Fathom.two) {
              Image(systemName: f.group.icon).foregroundStyle(f.group.tone)
                .frame(width: 18)
              Text(f.title).lineLimit(2).truncationMode(.middle)
              Spacer()
              Text(f.size).font(Theme.sounding(11, .medium)).foregroundStyle(Theme.mist)
              Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                .foregroundStyle(Theme.murk)
            }
            .padding(.horizontal, Theme.Fathom.two).frame(minHeight: 30).contentShape(Rectangle())
          }.buttonStyle(.plain).font(Theme.body).rowGround().help(f.title)
        }
        if neighbours.count > 8 {
          Button(
            allNeighbours ? "Свернуть связи" : "Показать все связи (\(neighbours.count))"
          ) {
            allNeighbours.toggle()
          }.buttonStyle(.inline)
        }
      }
      if !item.evidence.isEmpty {
        Seam()
        SectionLabel("Основания")
        ForEach(Array(item.evidence.enumerated()), id: \.offset) { _, fact in
          Text(fact).font(Theme.body).textSelection(.enabled).fixedSize(
            horizontal: false, vertical: true)
        }
      }
      if item.partial {
        Text("Размер измерен частично.").font(Theme.note).foregroundStyle(Theme.mist)
      }
      if let note = store.notes[item.id] {
        Seam()
        Label(
          store.historical.contains(item.id)
            ? "Пометка из прошлой проверки" : "Пометка агента",
          systemImage: "text.bubble"
        ).font(Theme.strong).foregroundStyle(Theme.current)
        Text(note).font(Theme.body).textSelection(.enabled)
      }

    }.frame(maxWidth: .infinity, alignment: .leading)
  }
  private var decisions: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      if let retained = file?.duplicate?.retained {
        Label("Останется " + retained, systemImage: "equal.circle").font(Theme.note)
          .foregroundStyle(Theme.kelp).textSelection(.enabled)
      }
      if file != nil, let held = store.notebook.entries[item.id]?.mark, held.holds {
        Text("Пометка папки «" + held.label + "» защищает её файлы.").font(Theme.note)
          .foregroundStyle(Theme.mist)
      } else if store.notebook.entries[target.key]?.mark == .discard, selection == nil {
        Text(
          file == nil && item.hasBackupInventory
            ? "Выберите проверенную копию в списке файлов."
            : "Пометка сохранена для ручного разбора."
        )
        .font(Theme.note).foregroundStyle(Theme.mist)
      }
      HStack(spacing: Theme.Fathom.two) {
        let kept = store.notebook.entries[target.key]?.mark == .keep
        Button {
          store.setMark(kept ? nil : .keep, target: target)
        } label: {
          Label("Оставить", systemImage: kept ? "checkmark.shield.fill" : "shield")
            .foregroundStyle(kept ? Theme.kelp : Theme.foam)
        }.buttonStyle(.quiet).disabled(store.busy != nil)
        MarkMenu(store: store, target: target)
        if let pick = selection {
          let picked = store.picks[pick.id] != nil
          Button {
            store.toggle(pick)
          } label: {
            Label(
              picked ? "Выбрано" : "Выбрать",
              systemImage: picked ? "checkmark.circle.fill" : "trash")
          }.buttonStyle(.quiet).disabled(store.busy != nil || !store.canSelect(pick))
            .help("Выбрать для подтверждения внизу окна")
        }
      }
    }
  }
}
