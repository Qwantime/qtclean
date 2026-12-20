import AppKit
import SwiftUI

/// The window: the sidebar, and beside it the top bar, the current page and the status deck.
struct Inventory: View {
  @ObservedObject var store: Store
  @State private var nav: Navigation
  @AppStorage("finding-order") private var order: InventoryOrder = .largest
  @State private var unfolded: Set<String>
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  init(
    store: Store, destination: Destination? = nil, tab: ProjectTab? = nil,
    finding: String? = nil, unfolded: Set<String> = []
  ) {
    self.store = store
    _unfolded = State(initialValue: unfolded)
    _nav = State(
      initialValue: Navigation(
        route: destination, chosenTab: finding == nil ? tab : .links, selection: finding))
  }
  /// The overview is where the owner starts, and all there is before the first check.
  private var destination: Destination { store.report == nil ? .home : nav.route ?? .home }

  var body: some View {
    let place = Place(store: store, nav: nav, destination: destination, order: order)
    let selected = nav.selection.flatMap { store.index.items[$0] }
    GeometryReader { geo in
      let wide = geo.size.width >= 980
      HStack(spacing: 0) {
        Sidebar(
          store: store, asks: store.terminals.asks,
          current: destination == .sweep ? .home : destination, go: navigate)
          .frame(width: wide ? Theme.Size.sidebar : Theme.Size.narrowSidebar)
        VStack(spacing: 0) {
          VStack(spacing: 0) {
            TopBar(store: store, crumbs: place.crumbs)
            if destination == .home {
              Home(
                store: store, soundings: store.soundings, archive: store.archive, wide: wide
              ) { next in
                withAnimation(reduceMotion ? nil : Theme.Motion.glide) { nav = next }
              }
            } else if destination == .archive {
              ArchivePage(archive: store.archive, wide: wide)
            } else if destination == .records {
              RecordsPage(records: store.records, wide: wide)
            } else if destination == .large {
              LargeFilesPage(store: store, hunt: store.files, wide: wide)
            } else if destination == .copies {
              CopiesPage(store: store, hunt: store.files, wide: wide)
            } else if let item = selected {
              inspector(item, in: place).id(item.id).transition(.opacity)
            } else if destination == .sweep {
              SweepPage(store: store, sweep: store.sweep, wide: wide) { nav.inspect($0) }
            } else {
              page(place, wide: wide, compact: geo.size.height < 670)
            }
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
          .background(Theme.deep)
          StatusDeck(
            store: store, soundings: store.soundings, asks: store.terminals.asks,
            // The open terminal shows its own request. The deck speaks for the others.
            onScreen: selected == nil && nav.tab == .links ? place.project?.id : nil,
            open: { navigate(.project($0)) },
            files: destination == .large ? .large : destination == .copies ? .copies : nil,
            sweep: destination == .sweep && selected == nil,
            board: selected == nil && nav.tab == .board ? place.project : nil)
        }
      }
      .animation(reduceMotion ? nil : Theme.Motion.ebb, value: selected?.id)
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
    .nightWater(Theme.abyss)
    // The top bar stands where the title bar was.
    .ignoresSafeArea(.container, edges: .top)
    .task(id: store.epoch) {
      await store.loadDates()
    }
    .task {
      // The report keeps itself fresh: the first quiet check is due at launch.
      while !Task.isCancelled {
        store.refreshIfDue()
        do { try await Task.sleep(for: .seconds(1)) } catch { return }
      }
    }
    .task {
      // The disk changes under other programs too. Half a minute keeps the waterline honest.
      while !Task.isCancelled {
        await store.soundings.take()
        do { try await Task.sleep(for: .seconds(30)) } catch { return }
      }
    }
    .onChange(of: store.settled.step) { _, step in
      guard let step else { return }
      store.settled.step = nil
      walk(forward: step.forward)
    }
    .onChange(of: store.epoch) { _, _ in
      if case .project(let id) = nav.route, !store.index.projects.contains(where: { $0.id == id }) {
        nav.route = nil
      }
      if let selection = nav.selection, store.index.items[selection] == nil {
        nav.selection = nil
      }
    }
    .background(ArchiveSheets(store: store, archive: store.archive))
    .background(RecordSheetHost(store: store, records: store.records))
    .modifier(SweepSheet(store: store, sweep: store.sweep))
    .task { await store.archive.load() }
    .sheet(item: $store.agentDraft) { draft in AgentOperationSheet(store: store, draft: draft) }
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
  private func inspector(_ item: Finding, in place: Place) -> some View {
    let owners = store.index.owners[item.id]
    return Inspector(
      store: store, item: item, focusKey: $nav.focusKey, backTitle: place.title,
      open: { nav.inspect($0) }, project: { navigate(.project($0)) },
      discuss: (owners?.first { $0.id == place.project?.id } ?? owners?.first).map { owner in
        {
          navigate(.project(owner.id))
          nav.terminalDraft = TerminalDraft(
            text: "Разбери находку \(item.id). Что занимает место и кто этим пользуется?")
        }
      },
      close: {
        nav.selection = nil
        nav.focusKey = nil
      }
    )
  }
  /// The page of the current destination under its header.
  @ViewBuilder private func page(_ place: Place, wide: Bool, compact: Bool) -> some View {
    let project = place.project
    if let project {
      ProjectHeader(store: store, project: project, associations: place.associations, nav: $nav)
    } else {
      PlaceHeader(store: store, place: place, nav: $nav)
    }
    if let project, nav.tab == .links {
      TerminalPanel(
        store: store, project: project, compact: compact,
        terminals: store.terminals, asks: store.terminals.asks, draft: $nav.terminalDraft
      ).id(project.id)
    }
    if destination == .triage {
      MarkedDesk(store: store) { entry, item in
        nav.selection = item.id
        nav.focusKey = entry.target.relative == nil ? nil : entry.id
      }
    } else if let project, nav.tab == .board {
      BoardPage(
        store: store, board: store.board, asks: store.terminals.asks, project: project,
        inspect: { nav.inspect($0) },
        discuss: { draft in
          nav.tab = .links
          nav.terminalDraft = draft
        }
      )
      .id(project.id)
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
      ResourceList(
        store: store, place: place, wide: wide, nav: $nav, order: $order, unfolded: $unfolded)
    }
  }
  private func navigate(_ next: Destination) {
    withAnimation(reduceMotion ? nil : Theme.Motion.glide) { nav.go(next) }
  }
  /// The next project in the sidebar's order that is not settled, or the word that none is.
  private func walk(forward: Bool) {
    var current: String?
    if case .project(let id) = destination { current = id }
    let next = store.settled.next(after: current, in: store.index.projects, forward: forward)
    if let next, next.id != current {
      navigate(.project(next.id))
    } else {
      store.message =
        next == nil ? "Все проекты разобраны" : "Неразобранным остался только этот проект"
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
