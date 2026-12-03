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
          .disabled(store.busy != nil || store.finished.contains(pick.id)).frame(width: 21)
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
            }
            Text(relation ?? item.shortPath ?? item.evidence.first ?? item.group.label).font(
              .caption
            ).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
          }
          Spacer(minLength: 4)
          Text(store.finished.contains(item.id) ? "Готово" : item.size).font(
            .callout.monospacedDigit().weight(.medium)
          ).lineLimit(1)
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .medium))
            .foregroundStyle(.tertiary)
        }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
      }.buttonStyle(.plain)
      if item.cleanup != nil {
        Button("Состав…") { store.preview(item) }.controlSize(.small).disabled(store.busy != nil)
          .help("Посмотреть и выбрать отдельные объекты")
      }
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
  let open: (Finding) -> Void
  let project: (String) -> Void
  let close: () -> Void
  var closeBeforePreview = false
  private var neighbours: [Finding] { (item.related ?? []).compactMap { store.index.items[$0] } }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack {
        Label(item.group.label, systemImage: item.group.icon).font(.callout.weight(.medium))
          .foregroundStyle(Surface.tone(item.group))
        Spacer()
        Button(action: close) { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
          .buttonStyle(.plain).accessibilityLabel("Закрыть сведения")
      }.padding(.horizontal, 16).frame(height: 42)
      Divider()
      ScrollView {
        VStack(alignment: .leading, spacing: 12) {
          Text(item.title).font(.title2.weight(.semibold)).textSelection(.enabled).fixedSize(
            horizontal: false, vertical: true)
          Text(item.size).font(.system(size: 32, weight: .medium, design: .rounded))
            .monospacedDigit()
          Label(item.verdict.label, systemImage: item.verdict.icon).font(.callout).foregroundStyle(
            item.canChoose ? Surface.teal : .secondary)
          if let path = item.shortPath {
            Text(path).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
              .fixedSize(horizontal: false, vertical: true)
            Button {
              reveal(item.path!)
            } label: {
              Label("В Finder", systemImage: "folder")
            }.controlSize(.small)
          }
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
            ForEach(neighbours) { f in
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
              store.historical.contains(item.id) ? "Пометка из прошлой проверки" : "Пометка агента",
              systemImage: "text.bubble"
            ).font(.headline)
            Text(note).font(.callout).textSelection(.enabled)
          }
        }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
      }
      if item.cleanup != nil || item.action != nil {
        Divider()
        VStack(alignment: .leading, spacing: 8) {
          if item.cleanup != nil {
            AgePicker(days: $store.days)
            Button {
              if closeBeforePreview { close() }
              store.preview(item)
            } label: {
              Label("Выбрать файлы…", systemImage: "checklist")
            }.buttonStyle(.borderedProminent).tint(Surface.teal)
          } else if let pick = Pick(item) {
            Button {
              store.toggle(pick)
            } label: {
              Label(
                store.picks[pick.id] == nil ? "Добавить в выбор" : "Убрать из выбора",
                systemImage: store.picks[pick.id] == nil ? "plus" : "minus")
            }
            .disabled(store.finished.contains(item.id))
          }
        }.padding(13).disabled(store.busy != nil)
      }
    }.background(Surface.panel)
  }
}
