import SwiftUI

/// Each row owns one exact preview token. The parent folder is only provenance.
struct CleanupOption: Identifiable {
  let pick: Pick
  let parent: Finding
  let name: String
  let location: String
  var id: String { pick.id }
  init?(object: Finding, project: String? = nil) {
    guard let pick = Pick(object) else { return nil }
    self.pick = pick
    parent = object
    name = object.title
    location =
      object.shortPath
      ?? (object.rule == "docker-cache" ? "BuildKit · отдельный слой" : "Docker · образ без тега")
  }
  init?(entry: CacheChoice, list: CacheListing, project: String?) {
    guard let pick = Pick(list.item, entry: entry, days: list.days) else { return nil }
    self.pick = pick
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
      location = pick.detail
    }
  }
  func matches(_ query: String) -> Bool {
    query.isEmpty || name.localizedCaseInsensitiveContains(query)
      || pick.detail.localizedCaseInsensitiveContains(query)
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
      let toggle = {
        withAnimation(reduce ? nil : .snappy(duration: 0.24)) { store.toggle(option.pick) }
      }
      InventoryControl(
        kind: .checkbox(selected), title: "Выбрать " + option.name,
        identifier: "choose-" + option.id,
        enabled: store.busy == nil && store.canSelect(option.pick), action: toggle
      )
      .fixedSize().padding(.leading, 12)
      HStack(spacing: 12) {
        Image(systemName: option.parent.group.icon).font(.system(size: 14, weight: .medium))
          .foregroundStyle(Surface.tone(option.parent.group)).frame(width: 30, height: 30)
          .background(
            Surface.tone(option.parent.group).opacity(0.12), in: RoundedRectangle(cornerRadius: 8)
          )
        VStack(alignment: .leading, spacing: 4) {
          Text(option.name).font(.system(size: 14, weight: .medium)).lineLimit(1).truncationMode(
            .middle)
          Text(option.location).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            .truncationMode(.middle)
        }
        Spacer(minLength: 10)
        Text(option.pick.bytes.map(Finding.format) ?? "—").font(
          .system(.body, design: .rounded).monospacedDigit().weight(.semibold)
        ).lineLimit(1)
      }.padding(.vertical, 10).contentShape(Rectangle())
        .onTapGesture { if store.busy == nil { toggle() } }
        .help(option.pick.detail + "\n" + option.pick.effect)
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
      ($0.pick.bytes ?? 0) > ($1.pick.bytes ?? 0)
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
        if !new.isEmpty {
          // Keep existing click targets in place as another directory finishes loading.
          available.append(contentsOf: new)
        }
      } catch {
        if Task.isCancelled { return }
        issues[item.id] = error.localizedDescription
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
        && $0.matches(search)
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
          Text(Finding.format(rows.compactMap { $0.pick.bytes }.reduce(0, +))).font(
            .callout.monospacedDigit()
          ).foregroundStyle(.secondary)
          Spacer()
          let selectable = rows.map(\.pick).filter(store.canSelect)
          let all = !selectable.isEmpty && selectable.allSatisfy { store.picks[$0.id] != nil }
          Button(all ? "Снять выбор" : "Выбрать все \(rows.count)") {
            withAnimation(reduce ? nil : .smooth(duration: 0.2)) {
              store.toggleAll(selectable)
            }
          }
          .buttonStyle(.link).disabled(store.busy != nil || selectable.isEmpty)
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
                ? "Для этого возраста доступных объектов нет." : "По этому фильтру совпадений нет."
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
