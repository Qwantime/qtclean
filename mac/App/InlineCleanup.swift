import SwiftUI

/// Each row owns one exact preview token. The parent folder is only provenance.
struct CleanupOption: Identifiable {
  let pick: Pick?
  let entry: CacheChoice?
  let parent: Finding
  let name: String
  let location: String
  var id: String { entry?.path ?? parent.id }
  var bytes: Int64? {
    if let entry { return entry.sizeKnown == false ? nil : entry.bytes }
    return parent.bytes
  }
  @MainActor func assessment(in store: Store) -> Assessment? {
    entry?.assessment ?? store.assessment(parent)
  }
  init?(object: Finding, project: String? = nil) {
    guard Pick(object) != nil || (object.group == .build && object.cleanup == nil) else {
      return nil
    }
    self.pick = Pick(object)
    entry = nil
    parent = object
    name = object.title
    location =
      object.shortPath
      ?? (object.rule == "docker-cache" ? "BuildKit · отдельный слой" : "Docker · образ без тега")
  }
  init(folder: Finding) {
    parent = folder
    pick = nil
    entry = nil
    name = folder.title
    location = folder.shortPath ?? folder.title
  }
  init?(entry: CacheChoice, list: CacheListing, project: String?) {
    let pick = Pick(list.item, entry: entry, days: list.days)
    guard pick != nil || (list.item.group == .build && entry.assessment != nil) else { return nil }
    self.pick = pick
    self.entry = entry
    parent = list.item
    let path = URL(fileURLWithPath: entry.path)
    switch list.item.cleanup {
    case "cargo":
      let unit = path.deletingLastPathComponent().lastPathComponent
      name =
        "Сборка " + (unit.split(separator: "-").dropLast().joined(separator: "-").nonEmpty ?? unit)
    case "webpack":
      let profile = path.deletingLastPathComponent().lastPathComponent
      let role =
        profile.hasPrefix("edge-server")
        ? "Edge-сборка" : profile.hasPrefix("server") ? "Серверная сборка" : "Клиентская сборка"
      name = role + " · " + path.lastPathComponent
    case "npm": name = "Объект npm · " + String(path.lastPathComponent.prefix(12))
    default: name = entry.title ?? path.lastPathComponent
    }
    if let project, entry.path.hasPrefix(project + "/") {
      location = String(entry.path.dropFirst(project.count + 1))
    } else {
      location = (entry.path as NSString).abbreviatingWithTildeInPath
    }
  }
  func matches(_ query: String) -> Bool {
    query.isEmpty || name.localizedCaseInsensitiveContains(query)
      || location.localizedCaseInsensitiveContains(query)
      || parent.title.localizedCaseInsensitiveContains(query)
  }
}
struct CleanupOptionRow: View {
  @ObservedObject var store: Store
  let option: CleanupOption
  var info: (() -> Void)? = nil
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    let selected = store.picks[option.id] != nil
    HStack(spacing: 8) {
      let toggle: () -> Void = {
        if let pick = option.pick, store.canSelect(pick) || selected {
          withAnimation(reduce ? nil : .snappy(duration: 0.24)) { store.toggle(pick) }
        } else {
          info?()
        }
      }
      if let pick = option.pick, store.canSelect(pick) || selected {
        InventoryControl(
          kind: .checkbox(selected), title: "Выбрать " + option.name,
          identifier: "choose-" + option.id,
          enabled: store.busy == nil && store.canSelect(pick), action: toggle
        )
        .fixedSize().padding(.leading, 12)
      } else {
        Image(systemName: "lock").font(.caption).foregroundStyle(.secondary).frame(width: 18)
          .padding(.leading, 12)
      }
      HStack(spacing: 12) {
        Image(systemName: option.parent.group.icon).font(.system(size: 14, weight: .medium))
          .foregroundStyle(Surface.tone(option.parent.group)).frame(width: 30, height: 30)
          .background(
            Surface.tone(option.parent.group).opacity(0.12), in: RoundedRectangle(cornerRadius: 8)
          )
        VStack(alignment: .leading, spacing: 4) {
          Text(option.name).font(.system(size: 14, weight: .medium)).lineLimit(1).truncationMode(
            .middle)
          if let note = option.assessment(in: store) {
            HStack(spacing: 6) {
              StatusLabel(assessment: note)
              Text(Assessment.date(note.at)).font(.caption.monospacedDigit()).foregroundStyle(
                .secondary)
            }
            Text(note.reason).font(.caption).foregroundStyle(.secondary).lineLimit(2).help(
              note.reason)
          }
          Text(option.location).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            .truncationMode(.middle)
        }
        Spacer(minLength: 10)
        Text(option.bytes.map(Finding.format) ?? "—").font(
          .system(.body, design: .rounded).monospacedDigit().weight(.semibold)
        ).lineLimit(1)
      }.padding(.vertical, 10).contentShape(Rectangle())
        .onTapGesture { if store.busy == nil { toggle() } }
        .help(option.entry?.reason ?? option.pick?.effect ?? option.location)
      if let info {
        Button(action: info) {
          Image(systemName: "info.circle").font(.callout).foregroundStyle(.secondary)
        }
        .buttonStyle(.plain).help("Основания и связи").accessibilityLabel(
          "Сведения о " + option.name)
      }
    }.padding(.trailing, 12)
      .background(
        selected ? Surface.teal.opacity(0.13) : Color.clear, in: RoundedRectangle(cornerRadius: 8)
      )
      .overlay {
        RoundedRectangle(cornerRadius: 8).strokeBorder(
          selected ? Surface.teal.opacity(0.28) : .clear)
      }
  }
}

@MainActor
private final class ProjectChoices: ObservableObject {
  @Published private(set) var available: [CleanupOption] = []
  @Published private(set) var lists: [CacheListing] = []
  @Published private(set) var issues: [String: String] = [:]
  @Published private(set) var working = false
  func load(_ items: [Finding], project: String?, days: Int, store: Store) async {
    let fast = items.filter { $0.cleanup != nil }.sorted { a, b in
      if (a.cleanup == "dependency") != (b.cleanup == "dependency") {
        return a.cleanup != "dependency"
      }
      return (a.bytes ?? 0) > (b.bytes ?? 0)
    }
    available = items.compactMap { CleanupOption(object: $0, project: project) }.sorted {
      ($0.bytes ?? 0) > ($1.bytes ?? 0)
    }
    lists = []
    issues = [:]
    working = !fast.isEmpty
    for item in fast {
      if Task.isCancelled { return }
      do {
        let list = try await store.choices(for: item, days: days, eligibleOnly: true)
        try Task.checkCancellation()
        lists.append(list)
        let new = list.entries.compactMap { CleanupOption(entry: $0, list: list, project: project) }
        if new.isEmpty && item.group == .build { available.append(CleanupOption(folder: item)) }
        if !new.isEmpty {
          // Keep existing click targets in place as another directory finishes loading.
          available.append(contentsOf: new)
        }
      } catch {
        if Task.isCancelled { return }
        issues[item.id] = error.localizedDescription
        if item.group == .build { available.append(CleanupOption(folder: item)) }
      }
    }
    working = false
  }
}

struct InlineCleanup: View {
  @ObservedObject var store: Store
  let items: [Finding]
  let project: Project?
  let inspect: (Finding) -> Void
  @StateObject private var model = ProjectChoices()
  @State private var search = ""
  @State private var other = false
  @AppStorage("cleanup-order") private var order: InventoryOrder = .oldest
  @State private var status: Assessment.State?
  @State private var category: Category?
  @Environment(\.accessibilityReduceMotion) private var reduce
  private struct Source: Hashable {
    let scan: String?
    let project: String?
    let ids: [String]
    let days: Int
  }
  private var source: Source {
    .init(scan: store.report?.scanId, project: project?.id, ids: items.map(\.id), days: store.days)
  }
  private var visible: [CleanupOption] {
    model.available.filter {
      !store.finished.contains($0.id) && (category == nil || $0.parent.group == category)
        && $0.matches(search) && (status == nil || $0.assessment(in: store)?.state == status)
    }.sorted {
      order.before(
        $0.assessment(in: store)?.at, $1.assessment(in: store)?.at, $0.bytes, $1.bytes, $0.id, $1.id
      )
    }
  }
  var body: some View {
    let rows = visible
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 9) {
        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
        TextField("Найти файл, сборку или путь", text: $search).textFieldStyle(.plain)
        if !search.isEmpty {
          Button {
            search = ""
          } label: {
            Image(systemName: "xmark.circle.fill")
          }.buttonStyle(.plain)
        }
        Spacer(minLength: 5)
        Menu {
          Button("Все типы") { category = nil }
          ForEach(Category.allCases) { c in Button(c.label) { category = c } }
        } label: {
          Label(category?.label ?? "Все типы", systemImage: "line.3.horizontal.decrease")
        }.fixedSize().help("Фильтр по типу объекта")
        OrderPicker(order: $order)
        Menu {
          ForEach([1, 3, 7, 30, 90], id: \.self) { age in
            Button("Старше \(age) дн.") { store.days = age }
          }
        } label: {
          Text("Кэш от \(store.days) дн.")
        }.fixedSize().help("Минимальный возраст файлов кэша")
      }.padding(.horizontal, 12).padding(.vertical, 8).background(
        Surface.panel, in: RoundedRectangle(cornerRadius: 8)
      )
      .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(Surface.line) }.padding(
        .horizontal, 22)
      Picker("Оценка ядра", selection: $status) {
        Text("Все").tag(Optional<Assessment.State>.none)
        ForEach(Assessment.State.allCases, id: \.self) { value in
          Text(value.title).tag(Optional(value))
        }
      }.pickerStyle(.segmented).labelsHidden().padding(.horizontal, 22).padding(.top, 8)
      HStack(alignment: .center, spacing: 8) {
        if model.working {
          ProgressView().controlSize(.mini).help("Проверяем файлы текущего проекта")
        }
        Text(
          rows.isEmpty && model.working
            ? "Ищем объекты…"
            : "\(rows.count) \(numberWord(rows.count,"объект","объекта","объектов"))"
        )
        .font(.headline).contentTransition(reduce ? .identity : .numericText())
        if !rows.isEmpty {
          Text(Finding.format(rows.compactMap(\.bytes).reduce(0, +))).font(
            .callout.monospacedDigit()
          ).foregroundStyle(.secondary)
          Spacer()
          let selectable = rows.compactMap(\.pick).filter(store.canSelect)
          let all = !selectable.isEmpty && selectable.allSatisfy { store.picks[$0.id] != nil }
          if !selectable.isEmpty {
            Button(all ? "Снять выбор" : "Выбрать все \(selectable.count)") {
              withAnimation(reduce ? nil : .smooth(duration: 0.2)) {
                store.toggleAll(selectable)
              }
            }
            .buttonStyle(.link).disabled(store.busy != nil)
          }
        } else {
          Spacer()
        }
      }.padding(.horizontal, 25).padding(.vertical, 12)
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 1) {
          ForEach(rows) { row in
            CleanupOptionRow(store: store, option: row, info: { inspect(row.parent) })
              .transition(
                .asymmetric(
                  insertion: .opacity, removal: .opacity.combined(with: .move(edge: .leading))))
            Divider().padding(.leading, 44)
          }
          if !model.working && rows.isEmpty {
            Text(
              search.isEmpty && category == nil
                ? "По выбранным условиям объектов нет." : "По этому фильтру совпадений нет."
            )
            .font(.body).foregroundStyle(.secondary).padding(.horizontal, 12).padding(.vertical, 18)
          }
          if !items.isEmpty {
            Button {
              withAnimation(reduce ? nil : .smooth(duration: 0.26)) { other.toggle() }
            } label: {
              HStack(spacing: 8) {
                Image(systemName: "chevron.right").rotationEffect(.degrees(other ? 90 : 0))
                Text("Папки и основания").fontWeight(.medium)
                Text("\(items.count)").foregroundStyle(.secondary)
                Spacer()
              }.font(.callout).padding(12).contentShape(Rectangle())
            }.buttonStyle(.plain)
            if other {
              ForEach(items) { item in
                if item.cleanup == "dependency" {
                  InspectableFolder(store: store, item: item, inspect: { inspect(item) })
                } else if let list = model.lists.first(where: { $0.id == item.id }) {
                  InlineFolder(store: store, listing: list, inspect: { inspect(item) })
                } else {
                  ResourceRow(
                    store: store, item: item, selected: false, relation: model.issues[item.id],
                    inspect: { inspect(item) })
                }
              }.transition(.opacity)
            }
          }
        }.padding(.horizontal, 15).padding(.bottom, 15)
          .animation(reduce ? nil : .smooth(duration: 0.24), value: store.finished.count)
          .animation(reduce ? nil : .smooth(duration: 0.20), value: model.available.isEmpty)
      }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }.task(id: source) {
      await model.load(items, project: project?.path, days: store.days, store: store)
    }
  }
}

/// Ancillary views can unfold every entry, including packages for which proof is unavailable.
struct InlineFolder: View {
  @ObservedObject var store: Store
  let listing: CacheListing
  let inspect: () -> Void
  @State var expanded = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack {
        if let path = listing.item.path {
          OwnerControl(
            store: store, parent: listing.item, path: path, name: listing.item.title,
            bytes: listing.item.bytes)
        }
        Button {
          withAnimation(reduce ? nil : .smooth(duration: 0.25)) { expanded.toggle() }
        } label: {
          HStack(spacing: 8) {
            Image(systemName: "chevron.right").font(.caption).rotationEffect(
              .degrees(expanded ? 90 : 0))
            VStack(alignment: .leading, spacing: 3) {
              Text(listing.item.title).fontWeight(.medium)
              Text(listing.item.shortPath ?? "").lineLimit(1).truncationMode(.middle).font(.caption)
                .foregroundStyle(.secondary)
            }
            Spacer()
            Text("\(listing.entries.count)").foregroundStyle(.secondary)
          }.padding(.vertical, 8).contentShape(Rectangle())
        }.buttonStyle(.plain)
        Button(action: inspect) { Image(systemName: "info.circle") }.buttonStyle(.plain)
          .accessibilityLabel("Сведения")
      }.padding(.horizontal, 12)
      if expanded {
        ForEach(listing.entries) { entry in
          if let row = CleanupOption(entry: entry, list: listing, project: nil) {
            CleanupOptionRow(store: store, option: row)
          } else {
            HStack {
              Image(systemName: "lock").foregroundStyle(.secondary)
              VStack(alignment: .leading) {
                Text(entry.title ?? URL(fileURLWithPath: entry.path).lastPathComponent)
                Text(entry.reason ?? "").font(.caption).foregroundStyle(.secondary)
              }
              Spacer()
              Text(Finding.format(entry.bytes)).monospacedDigit()
            }.padding(.vertical, 6).padding(.horizontal, 12)
          }
        }.padding(.leading, 16).transition(.opacity)
      }
    }
  }
}

struct InspectableFolder: View {
  @ObservedObject var store: Store
  let item: Finding
  let inspect: () -> Void
  @State private var open = false
  @State private var listing: CacheListing?
  @State private var issue: String?
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    if let listing {
      InlineFolder(store: store, listing: listing, inspect: inspect, expanded: true)
    } else {
      HStack(spacing: 10) {
        if let path = item.path {
          OwnerControl(
            store: store, parent: item, path: path, name: item.title, bytes: item.bytes)
        }
        Button {
          withAnimation(reduce ? nil : .smooth(duration: 0.22)) {
            open = true
            issue = nil
          }
        } label: {
          HStack(spacing: 9) {
            if open && issue == nil {
              ProgressView().controlSize(.mini)
            } else {
              Image(systemName: "chevron.right").font(.caption)
            }
            VStack(alignment: .leading, spacing: 3) {
              Text(item.title).fontWeight(.medium)
              Text(issue ?? item.shortPath ?? "").font(.caption).foregroundStyle(.secondary)
                .lineLimit(1).truncationMode(.middle)
            }
            Spacer()
            Text(item.size).monospacedDigit()
          }.padding(.vertical, 9).contentShape(Rectangle())
        }.buttonStyle(.plain)
        Button(action: inspect) { Image(systemName: "info.circle") }.buttonStyle(.plain).help(
          "Основания и связи")
      }.padding(.horizontal, 12)
        .task(id: open) {
          guard open else { return }
          do {
            let loaded = try await store.choices(for: item, days: store.days)
            try Task.checkCancellation()
            withAnimation(reduce ? nil : .smooth(duration: 0.23)) { listing = loaded }
          } catch {
            if !Task.isCancelled {
              issue = error.localizedDescription
              open = false
            }
          }
        }
    }
  }
}
