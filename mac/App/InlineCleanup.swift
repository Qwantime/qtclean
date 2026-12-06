import SwiftUI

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
      // Each line of the toolbar stays whole in a wide window and splits in a narrow one.
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        let field = SearchInset(hint: "Найти файл, сборку или путь", text: $search)
        ViewThatFits(in: .horizontal) {
          HStack(spacing: Theme.Fathom.two) {
            field.frame(minWidth: 200, idealWidth: 240)
            filters
          }
          VStack(alignment: .leading, spacing: Theme.Fathom.two) {
            field
            HStack(spacing: Theme.Fathom.two) { filters }
          }
        }
        ViewThatFits(in: .horizontal) {
          HStack(spacing: Theme.Fathom.two) {
            verdicts
            count(rows)
            Spacer(minLength: 0)
            selectAll(rows)
          }
          VStack(alignment: .leading, spacing: Theme.Fathom.two) {
            verdicts
            HStack(spacing: Theme.Fathom.two) {
              count(rows)
              Spacer(minLength: 0)
              selectAll(rows)
            }
          }
        }
      }
      .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
      Seam()
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(rows) { row in
            VStack(spacing: 0) {
              CleanupOptionRow(store: store, option: row, info: { inspect(row.parent) })
              Seam().padding(.leading, 46)
            }
            .transition(
              reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
          }
          if !model.working && rows.isEmpty {
            Text(
              search.isEmpty && category == nil
                ? "По выбранным условиям объектов нет." : "По этому фильтру совпадений нет."
            )
            .font(Theme.body).foregroundStyle(Theme.mist).padding(.horizontal, Theme.Fathom.three)
            .padding(.vertical, Theme.Fathom.four)
          }
          if !items.isEmpty {
            Button {
              withAnimation(reduce ? nil : Theme.Motion.ebb) { other.toggle() }
            } label: {
              HStack(spacing: Theme.Fathom.two) {
                Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                  .foregroundStyle(Theme.mist).rotationEffect(.degrees(other ? 90 : 0))
                SectionLabel("Папки и основания · \(items.count)")
                Spacer()
              }
              .padding(.horizontal, Theme.Fathom.three).frame(height: 36).contentShape(Rectangle())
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
        }.padding(.horizontal, Theme.Fathom.three).padding(.bottom, Theme.Fathom.four)
          .animation(reduce ? nil : Theme.Motion.ebb, value: store.finished.count)
          .animation(reduce ? nil : Theme.Motion.ebb, value: model.available.isEmpty)
      }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }.task(id: source) {
      await model.load(items, project: project?.path, days: store.days, store: store)
    }
  }
  @ViewBuilder private var filters: some View {
    Menu {
      Button("Все типы") { category = nil }
      ForEach(Category.allCases) { c in Button(c.label) { category = c } }
    } label: {
      Label(category?.label ?? "Все типы", systemImage: "line.3.horizontal.decrease")
    }.quietMenu().help("Фильтр по типу объекта")
    OrderPicker(order: $order)
    Menu {
      ForEach([1, 3, 7, 30, 90], id: \.self) { age in
        Button("Старше \(age) дн.") { store.days = age }
      }
    } label: {
      Text("Кэш от \(store.days) дн.")
    }.quietMenu().help("Минимальный возраст файлов кэша")
  }
  private var verdicts: some View {
    Segments(
      label: "Оценка ядра",
      options: [(Optional<Assessment.State>.none, "Все")]
        + Assessment.State.allCases.map { (Optional($0), $0.title) },
      selection: $status
    )
    .fixedSize()
  }
  @ViewBuilder private func count(_ rows: [CleanupOption]) -> some View {
    if model.working {
      ProgressView().controlSize(.small).help("Проверяем файлы текущего проекта")
    }
    Text(
      rows.isEmpty && model.working
        ? "Ищем объекты…"
        : "\(rows.count) \(numberWord(rows.count,"объект","объекта","объектов"))"
    )
    .font(Theme.strong).lineLimit(1).contentTransition(reduce ? .identity : .numericText())
    if !rows.isEmpty {
      Text(Finding.format(rows.compactMap(\.bytes).reduce(0, +)))
        .font(Theme.sounding(13, .medium)).foregroundStyle(Theme.mist).lineLimit(1)
    }
  }
  @ViewBuilder private func selectAll(_ rows: [CleanupOption]) -> some View {
    let selectable = rows.compactMap(\.pick).filter(store.canSelect)
    if !selectable.isEmpty {
      let all = selectable.allSatisfy { store.picks[$0.id] != nil }
      Button(all ? "Снять выбор" : "Выбрать все \(selectable.count)") {
        store.toggleAll(selectable)
      }
      .buttonStyle(.quiet).disabled(store.busy != nil)
    }
  }
}
