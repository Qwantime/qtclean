import AppKit
import SwiftUI

enum Surface {
  static let teal = Color(nsColor: .systemTeal)
  static let panel = Color(nsColor: .controlBackgroundColor)
  static let line = Color.primary.opacity(0.10)
  static func tone(_ group: Category) -> Color {
    switch group {
    case .build: .orange
    case .docker: .blue
    case .worktrees: .purple
    case .packages: .teal
    case .agents: .indigo
    case .workspace: .secondary
    }
  }
}
struct Inventory: View {
  @ObservedObject var store: Store
  @SceneStorage("last-project") private var lastProject: String?
  @State private var nav: Navigation
  @AppStorage("finding-order") private var order: InventoryOrder = .largest
  @State private var showHistory = false
  @State private var unfolded: Set<String>
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  init(
    store: Store, destination: Destination? = nil, finding: String? = nil,
    unfolded: Set<String> = []
  ) {
    self.store = store
    _unfolded = State(initialValue: unfolded)
    _nav = State(
      initialValue: Navigation(
        route: destination, chosenTab: finding == nil ? nil : .links, selection: finding))
  }
  private var projects: [Project] { store.index.projects }
  private var destination: Destination {
    if let route = nav.route { return route }
    if let lastProject, projects.contains(where: { $0.id == lastProject }) {
      return .project(lastProject)
    }
    return projects.first.map { .project($0.id) } ?? .all
  }
  private var place: Place {
    Place(store: store, nav: nav, destination: destination, order: order)
  }
  var body: some View {
    let place = place
    let project = place.project
    let selected = nav.selection.flatMap { store.index.items[$0] }
    GeometryReader { geo in
      HStack(spacing: 0) {
        Sidebar(store: store, current: destination, go: navigate)
          .frame(width: geo.size.width >= 1240 ? 236 : 190)
        Divider()
        VStack(spacing: 0) {
          TopBar(store: store, project: project, showHistory: $showHistory)
          if store.busy == "Идёт проверка" {
            HStack {
              ProgressView().controlSize(.small)
              Text("Проверяем папки проектов, сборки и Docker…")
              Spacer()
            }
            .font(.callout).padding(.horizontal, 20).padding(.bottom, 8)
          }
          Divider()
          if store.report == nil {
            ContentUnavailableView {
              Label("Проверить папки проектов", systemImage: "folder.badge.magnifyingglass")
            } description: {
              Text("QtClean найдёт сборки, рабочие копии и связанные объекты Docker.")
            } actions: {
              Button("Начать проверку") { store.scan() }.disabled(store.busy != nil)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
          } else if let item = selected {
            Inspector(
              store: store, item: item, focusKey: $nav.focusKey, backTitle: place.title,
              open: { nav.inspect($0) }, project: { navigate(.project($0)) },
              discuss: (store.index.owners[item.id]?.first { $0.id == project?.id }
                ?? store.index.owners[item.id]?.first).map { owner in
                {
                  navigate(.project(owner.id))
                  nav.terminalDraft =
                    "Разбери находку \(item.id). Что занимает место и кто этим пользуется?"
                }
              },
              close: {
                nav.selection = nil
                nav.focusKey = nil
              }
            )
            .id(item.id).transition(.opacity)
          } else {
            page(place, compact: geo.size.height < 670)
          }
          StatusDeck(store: store)
        }.frame(maxWidth: .infinity)
      }
      .animation(reduceMotion ? nil : .smooth(duration: 0.22), value: selected?.id)

      .onOpenURL { url in
        guard url.scheme == "qtclean" else { return }
        NSApp.activate(ignoringOtherApps: true)
        guard url.host == "finding", let item = store.index.items[url.lastPathComponent] else {
          return
        }
        navigate(store.index.owners[item.id]?.first.map { .project($0.id) } ?? .all)
        nav.tab = .links
        nav.selection = item.id
      }
    }
    .frame(minWidth: 730, minHeight: 490)
    .background(Color(nsColor: .windowBackgroundColor))
    .task(id: store.report?.scanId) { await store.loadDates() }
    .onChange(of: store.report?.scanId) { _, _ in
      if case .project(let id) = nav.route, !projects.contains(where: { $0.id == id }) {
        nav.route = nil
      }
      if let selection = nav.selection, store.index.items[selection] == nil {
        nav.selection = nil
      }
    }
    .sheet(item: $store.agentDraft) { draft in AgentOperationSheet(store: store, draft: draft) }
    .sheet(isPresented: $showHistory) {
      VStack(alignment: .leading, spacing: 12) {
        Text("Последняя очистка").font(.title2.weight(.semibold))
        List(store.history, id: \.id) { row in
          VStack(alignment: .leading, spacing: 4) {
            Text(row.name).font(.headline)
            Text(row.detail).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            Text(row.effect + (row.executor.map { " · " + $0 } ?? "")).font(.caption)
          }
        }
        HStack {
          Spacer()
          Button("Закрыть") { showHistory = false }
        }
      }.padding(18).frame(width: 515, height: 360)
    }
    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification))
    { _ in store.checkInbox() }
    .sheet(isPresented: $store.reviewing) { QueueSheet(store: store) }
    .sheet(
      isPresented: Binding(
        get: { store.proposals != nil }, set: { if !$0 { store.proposals = nil } })
    ) {
      if let batch = store.proposals { ReviewSheet(store: store, batch: batch) }
    }
    .alert(
      "QtClean",
      isPresented: Binding(get: { store.issue != nil }, set: { if !$0 { store.issue = nil } })
    ) {
      Button("Закрыть") { store.issue = nil }
    } message: {
      Text(store.issue ?? "")
    }
  }
  /// The page of the current destination under its header.
  @ViewBuilder private func page(_ place: Place, compact: Bool) -> some View {
    let project = place.project
    if let project {
      ProjectHeader(store: store, project: project, associations: place.associations, nav: $nav)
    } else {
      PlaceHeader(store: store, destination: destination, title: place.title, nav: $nav)
    }
    if let project, nav.tab == .links {
      TerminalPanel(
        store: store, project: project, compact: compact,
        terminals: store.terminals, draft: $nav.terminalDraft
      ).id(project.id)
    }
    if destination == .triage {
      MarkedDesk(store: store) { entry, item in
        nav.selection = item.id
        nav.focusKey = entry.target.relative == nil ? nil : entry.id
      }
    } else if let project, nav.tab == .proposal {
      ProjectProposalView(
        store: store, project: project, inspect: { nav.inspect($0) },
        links: { nav.tab = .links }
      ).id(project.id)
    } else if (project != nil && nav.tab == .cleanup) || destination == .shared {
      InlineCleanup(
        store: store, items: place.rows, project: project, inspect: { nav.inspect($0) }
      )
      .id(project?.id ?? "shared").transition(.opacity)
    } else if destination == .docker && nav.dockerKind == nil && !nav.dockerDetails {
      ProjectDockerList(store: store, open: { navigate(.project($0.id)) })
    } else if destination == .docker && nav.dockerKind == nil {
      DockerOverview(store: store, dockerSummary: place.dockerSummary) { kind, id in
        nav.dockerKind = kind
        nav.focusKey = nil
        nav.selection = id
        nav.candidatesOnly = false
        nav.query = ""
      }
    } else if nav.tab == .sessions && project != nil && nav.session == nil {
      SessionList(project: project, nav: $nav)
    } else {
      ResourceList(store: store, place: place, nav: $nav, order: $order, unfolded: $unfolded)
    }
  }
  private func navigate(_ next: Destination) {
    withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) {
      nav.go(next)
      if case .project(let id) = next { lastProject = id }
    }
  }
}
func numberWord(_ value: Int, _ one: String, _ few: String, _ many: String) -> String {
  if (11...14).contains(value % 100) { return many }
  return switch value % 10 {
  case 1: one
  case 2...4: few
  default: many
  }
}
func reveal(_ path: String) {
  NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
}
