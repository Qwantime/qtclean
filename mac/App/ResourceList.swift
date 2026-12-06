import SwiftUI

struct SearchField: View {
  let hint: String
  @Binding var text: String

  var body: some View {
    HStack {
      Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
      TextField(hint, text: $text).textFieldStyle(.plain).accessibilityLabel(hint)
      if !text.isEmpty {
        Button {
          text = ""
        } label: {
          Image(systemName: "xmark.circle.fill")
        }.buttonStyle(.plain).foregroundStyle(.secondary)
      }
    }.padding(.horizontal, 9).frame(height: 28).background(
      .primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 6)
    ).padding(.horizontal, 18).padding(.vertical, 5)
  }
}

@MainActor func emptyState(_ title: String, _ text: String) -> some View {
  ContentUnavailableView(title, systemImage: "tray", description: Text(text)).frame(
    maxWidth: .infinity, maxHeight: .infinity)
}

/// The rows of a project, a session, a Docker group or the whole report.
struct ResourceList: View {
  @ObservedObject var store: Store
  let place: Place
  @Binding var nav: Navigation
  @Binding var order: InventoryOrder
  @Binding var unfolded: Set<String>

  var body: some View {
    let project = place.project
    let scopedRows = place.scopedRows
    let list = place.rows.filter { !store.finished.contains($0.id) }
    VStack(alignment: .leading, spacing: 0) {
      if let thread = place.thread {
        Button {
          nav.session = nil
          nav.selection = nil
          nav.focusKey = nil
          nav.query = ""
        } label: {
          Label("Сессии   /   " + thread.label, systemImage: "chevron.left")
        }.buttonStyle(.plain).padding(.horizontal, 19)
      } else if place.destination == .docker,
        let group = place.dockerSummary.first(where: { $0.rule == nav.dockerKind })
      {
        Button {
          nav.dockerKind = nil
          nav.selection = nil
          nav.focusKey = nil
          nav.query = ""
          nav.candidatesOnly = false
        } label: {
          Label("Docker   /   \(group.title) · \(group.size)", systemImage: "chevron.left")
        }.buttonStyle(.plain).padding(.horizontal, 19)
      }
      HStack(spacing: 8) {
        if let project, nav.tab == .links {
          let offer = store.offers[project.id].flatMap { $0.days == store.days ? $0 : nil }
          let parentIDs = Set(scopedRows.map(\.id))
          let choices = (offer?.items ?? []).filter {
            parentIDs.contains($0.pick.parentID) && store.canSelect($0.pick)
          }
          Picker("Объекты проекта", selection: $nav.candidatesOnly) {
            Text("Все связи · \(scopedRows.count)").tag(false)
            Text(offer == nil ? "Можно очистить" : "Можно очистить · \(choices.count)").tag(true)
          }.pickerStyle(.segmented).labelsHidden().fixedSize()
          let suggested = choices.filter { $0.suggested }.map(\.pick)
          if !suggested.isEmpty && !nav.candidatesOnly && nav.query.isEmpty {
            let all = suggested.allSatisfy { store.picks[$0.id] != nil }
            InventoryControl(
              kind: .proposal(all),
              title: all
                ? "Снять выбор"
                : "Выбрать · " + Finding.format(suggested.compactMap(\.bytes).reduce(0, +)),
              identifier: "choose-proposal", enabled: store.busy == nil
            ) { store.toggleAll(suggested) }.fixedSize()
          }
          Spacer()
          Menu {
            Button("Все типы") { nav.facet = nil }
            ForEach(Category.allCases) { group in
              let n = place.associations.filter { store.index.items[$0]?.group == group }.count
              if n > 0 { Button("\(group.label) · \(n)") { nav.facet = group } }
            }
          } label: {
            Label(nav.facet?.label ?? "Тип", systemImage: "line.3.horizontal.decrease")
          }
          .fixedSize().controlSize(.small)
        } else {
          Toggle("Можно очистить", isOn: $nav.candidatesOnly).toggleStyle(.checkbox).font(.callout)
          if !nav.candidatesOnly {
            Text("\(list.count)").foregroundStyle(.secondary).monospacedDigit()
          }
          Spacer()
        }
        OrderPicker(order: $order)
      }.padding(.horizontal, 20).padding(.vertical, 5)
      SearchField(hint: "Найти название или путь", text: $nav.query)
      Divider()
      if nav.candidatesOnly {
        AvailableActions(
          store: store, project: project, parents: scopedRows, query: nav.query, order: order,
          inspect: { nav.inspect($0) },
          showAll: {
            nav.candidatesOnly = false
            nav.query = ""
            nav.facet = nil
          })
      } else if list.isEmpty {
        emptyState(
          "Нет подходящих объектов",
          project != nil && nav.tab == .cleanup
            ? "Откройте «Все связи» для просмотра рабочих данных проекта."
            : "Измените фильтр или область проверки.")
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(list) { item in
              if item.cleanup != nil {
                InspectableFolder(store: store, item: item, inspect: { nav.inspect(item) })
              } else if let option = CleanupOption(object: item), option.pick != nil {
                CleanupOptionRow(store: store, option: option, info: { nav.inspect(item) })
              } else if item.ownerDecides {
                OwnerFolder(
                  store: store, item: item,
                  relation: place.relation(for: item) ?? place.relativePath(item),
                  unfolded: $unfolded
                ) { nav.inspect(item) }
              } else {
                ResourceRow(
                  store: store, item: item, selected: item.id == nav.selection,
                  relation: place.relation(for: item) ?? place.relativePath(item)
                ) { nav.inspect(item) }
              }
              Divider().padding(.leading, 46)
            }
          }.padding(.horizontal, 10)
        }.frame(maxHeight: .infinity)
      }
    }.frame(maxHeight: .infinity)
      .task(id: "\(place.destination)/\(store.report?.scanId ?? "")/\(store.days)") {
        await store.loadOwnerOptions(scopedRows)
        if let project, nav.tab == .links { _ = try? await store.loadOffer(project) }
      }
  }
}
