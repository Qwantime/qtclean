import SwiftUI

/// The rows of a project, a session, a Docker group or the whole report.
struct ResourceList: View {
  @ObservedObject var store: Store
  let place: Place
  let wide: Bool
  @Binding var nav: Navigation
  @Binding var order: InventoryOrder
  @Binding var unfolded: Set<String>
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let project = place.project
    let scopedRows = place.scopedRows
    let list = place.rows.filter { !store.finished.contains($0.id) }
    VStack(alignment: .leading, spacing: 0) {
      if let thread = place.thread {
        back("Сессии   /   " + thread.label) {
          nav.session = nil
          nav.selection = nil
          nav.focusKey = nil
          nav.query = ""
        }
      } else if place.destination == .docker,
        let group = place.dockerSummary.first(where: { $0.rule == nav.dockerKind })
      {
        back("Docker   /   \(group.title) · \(group.size)") {
          nav.dockerKind = nil
          nav.selection = nil
          nav.focusKey = nil
          nav.query = ""
          nav.candidatesOnly = false
        }
      }
      toolbar(project, scopedRows)
      Seam()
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
        EmptyNote(
          title: "Нет подходящих объектов",
          text: project != nil && nav.tab == .cleanup
            ? "Откройте «Все связи» для просмотра рабочих данных проекта."
            : "Измените фильтр или область проверки.")
      } else {
        let open = unfolded.contains(Place.Line.sessionsID) || !nav.query.isEmpty
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(place.lines(list, open: open)) { line in
              VStack(spacing: 0) {
                switch line {
                case .item(let item, let grouped):
                  row(item).padding(.leading, grouped ? 22 : 0)
                  Seam().padding(.leading, grouped ? 68 : 46)
                case .sessions(let logs):
                  SessionGroupRow(
                    store: store, logs: logs, date: place.date(of: logs), open: open
                  ) {
                    withAnimation(reduce ? nil : Theme.Motion.ebb) {
                      unfolded.formSymmetricDifference([Place.Line.sessionsID])
                    }
                  }
                  .disabled(!nav.query.isEmpty)
                  Seam().padding(.leading, 46)
                }
              }
              .transition(
                reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
            }
          }
          .padding(.horizontal, Theme.Fathom.three).padding(.vertical, Theme.Fathom.one)
          .animation(reduce ? nil : Theme.Motion.ebb, value: store.finished.count)
        }
        .frame(maxHeight: .infinity)
      }
    }
    .frame(maxHeight: .infinity)
    // A project's folder opens on the first visit. Folded by the owner, it stays folded.
    .onChange(of: place.folder?.path, initial: true) { _, path in
      if let path, unfolded.insert("opened:" + path).inserted { unfolded.insert(path) }
    }
    .task(id: "\(place.destination)/\(store.epoch)/\(store.days)") {
      await store.loadOwnerOptions(scopedRows)
      if let project, nav.tab == .links { _ = try? await store.loadOffer(project) }
    }
  }
  @ViewBuilder private func row(_ item: Finding) -> some View {
    let relation = place.relation(for: item) ?? place.relativePath(item)
    if item.cleanup != nil {
      InspectableFolder(store: store, item: item, inspect: { nav.inspect(item) })
    } else if let option = CleanupOption(object: item), option.pick != nil {
      CleanupOptionRow(store: store, option: option, info: { nav.inspect(item) })
    } else if item.ownerDecides {
      // The project's own folder has no finding behind it to inspect.
      OwnerFolder(
        store: store, item: item, relation: relation, unfolded: $unfolded,
        inspect: item.id == place.project?.folderID ? nil : { nav.inspect(item) })
    } else {
      ResourceRow(
        store: store, item: item, selected: item.id == nav.selection, relation: relation
      ) { nav.inspect(item) }
    }
  }
  private func back(_ title: String, _ action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Label(title, systemImage: "chevron.left").font(Theme.strong).foregroundStyle(Theme.spray)
    }
    .buttonStyle(.plain).padding(.horizontal, Theme.Fathom.five).padding(.top, Theme.Fathom.two)
  }
  /// Search and the filters. One line in a wide window. A narrow one gives the choice of
  /// objects a line of its own, so its words stay whole.
  @ViewBuilder private func toolbar(_ project: Project?, _ scopedRows: [Finding]) -> some View {
    let offer = project.flatMap { store.offers[$0.id] }.flatMap {
      $0.days == store.days ? $0 : nil
    }
    let parentIDs = Set(scopedRows.map(\.id))
    let choices = (offer?.items ?? []).filter {
      parentIDs.contains($0.pick.parentID) && store.canSelect($0.pick)
    }
    let suggested = nav.tab == .links ? choices.filter { $0.suggested }.map(\.pick) : []
    let search = SearchInset(hint: "Найти название или путь", text: $nav.query)
    let scope = HStack(spacing: Theme.Fathom.two) {
      Segments(
        label: "Объекты",
        options: [
          (false, "Все · \(scopedRows.count)"),
          (true, offer == nil ? "Можно очистить" : "Можно очистить · \(choices.count)"),
        ], selection: $nav.candidatesOnly
      )
      .fixedSize()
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
    }
    let narrowing = HStack(spacing: Theme.Fathom.two) {
      if nav.staleOnly {
        Button {
          nav.staleOnly = false
        } label: {
          Label("Больше 30 дней", systemImage: "xmark")
        }
        .buttonStyle(.quiet).help("Показаны сборки и зависимости без изменений больше 30 дней")
      }
      Menu {
        Button("Все типы") { nav.facet = nil }
        ForEach(Category.allCases) { group in
          if let count = place.kinds[group] {
            Button("\(group.label) · \(count)") { nav.facet = group }
          }
        }
      } label: {
        Label(nav.facet?.label ?? "Тип", systemImage: "line.3.horizontal.decrease")
      }
      .quietMenu()
      OrderPicker(order: $order)
    }
    Group {
      if wide {
        HStack(spacing: Theme.Fathom.two) {
          search.frame(width: 240)
          scope
          Spacer(minLength: 0)
          narrowing
        }
      } else {
        VStack(alignment: .leading, spacing: Theme.Fathom.two) {
          scope
          HStack(spacing: Theme.Fathom.two) {
            search
            narrowing
          }
        }
      }
    }
    .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
  }
}

/// The agents' session logs of a list under one line: how many of each agent and how much.
struct SessionGroupRow: View {
  @ObservedObject var store: Store
  let logs: [Finding]
  let date: Double?
  let open: Bool
  let toggle: () -> Void

  var body: some View {
    let codex = logs.filter { $0.rule == "codex-session" }.count
    let claude = logs.count - codex
    // A folded group still says what of it is chosen.
    let chosen = logs.filter { store.picks[$0.id] != nil || store.picks[$0.path ?? ""] != nil }
      .count
    let parts = [
      codex > 0 ? "Codex · \(codex) \(numberWord(codex, "журнал", "журнала", "журналов"))" : nil,
      claude > 0
        ? "Claude Code · \(claude) \(numberWord(claude, "папка", "папки", "папок"))" : nil,
      chosen > 0 ? "выбрано \(chosen)" : nil,
    ].compactMap { $0 }
    let bytes = logs.compactMap(\.bytes).reduce(0, +)
    let partial = logs.contains { $0.partial || $0.bytes == nil }
    let size = (partial ? "≥ " : "") + Finding.format(bytes)
    HStack(spacing: Theme.Fathom.two) {
      Color.clear.frame(width: 22)
      Button(action: toggle) {
        HStack(spacing: Theme.Fathom.three) {
          Tile(icon: Category.agents.icon, tint: Category.agents.tone)
          VStack(alignment: .leading, spacing: Theme.Fathom.half) {
            Text("Сессии агентов").font(Theme.strong).lineLimit(1)
            Text(parts.joined(separator: "  ·  ")).font(Theme.note).foregroundStyle(Theme.mist)
              .lineLimit(1).truncationMode(.middle)
          }
          Spacer(minLength: 6)
          Measure(size: size, date: date)
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
            .foregroundStyle(Theme.murk).rotationEffect(.degrees(open ? 90 : 0)).frame(width: 10)
        }
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Сессии агентов, " + size)
      .accessibilityHint(open ? "Свернуть журналы" : "Показать журналы")
      // The slot of the info button in the other rows, so the sizes line up.
      Color.clear.frame(width: Theme.Size.control)
    }
    .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
    .rowGround()
  }
}
