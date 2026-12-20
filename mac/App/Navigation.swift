import Foundation

enum Destination: Hashable {
  case home
  case project(String)
  case docker, shared, triage, all, archive, records, large, copies
  /// The quick clean, under the overview and not in the sidebar.
  case sweep
}
/// A fixed page of the sidebar.
struct Page {
  let destination: Destination
  let title, icon: String
  static let home = Page(destination: .home, title: "Обзор", icon: "water.waves")
  /// The pages under the project list, in their order. A new page is a case of
  /// `Destination` and one more line here: the sidebar, the titles and the breadcrumb follow.
  static let fixed = [
    Page(destination: .docker, title: "Docker", icon: "square.3.layers.3d"),
    Page(destination: .shared, title: "Общие хранилища", icon: "externaldrive"),
    Page(destination: .triage, title: "Мой разбор", icon: "tag"),
    Page(destination: .all, title: "Все находки", icon: "list.bullet.rectangle"),
    Page(destination: .archive, title: "Архив", icon: "archivebox"),
    Page(destination: .records, title: "Записки", icon: "doc.text"),
    Page(destination: .large, title: "Крупные файлы", icon: "doc.badge.ellipsis"),
    Page(destination: .copies, title: "Дубликаты", icon: "doc.on.doc"),
  ]
}
enum ProjectTab: String, CaseIterable {
  case board = "Разбор"
  case cleanup = "Файлы и сборки"
  case links = "Все связи"
  case sessions = "Сессии"
}

/// Where the owner is and what the page is narrowed to.
struct Navigation {
  var route: Destination?
  var chosenTab: ProjectTab?
  var selection: String?
  var terminalDraft: TerminalDraft?
  var focusKey: String?
  var session: String?
  var dockerDetails = false
  var dockerKind: String?
  var facet: Category?
  var candidatesOnly = false
  /// Only builds and dependencies nothing touched for more than thirty days.
  var staleOnly = false
  var query = ""

  var tab: ProjectTab {
    get { chosenTab ?? .board }
    set { chosenTab = newValue }
  }
  /// A new page starts without the previous page's filters.
  mutating func go(_ next: Destination) {
    self = Navigation(route: next)
  }
  mutating func inspect(_ item: Finding) {
    focusKey = nil
    selection = item.id
  }
}

/// What the current page lists: the report narrowed by the navigation.
@MainActor
struct Place {
  let store: Store
  let nav: Navigation
  let destination: Destination
  let order: InventoryOrder

  var project: Project? {
    if case .project(let id) = destination { return store.index.projects.first { $0.id == id } }
    return nil
  }
  var thread: Project.Session? { project?.sessions.first { $0.id == nav.session } }
  var page: Page { Page.fixed.first { $0.destination == destination } ?? .home }
  var title: String { project?.name ?? page.title }
  /// The way from the sidebar to what is on screen.
  var crumbs: [String] {
    var trail = project.map { ["Проекты", $0.name] } ?? [page.title]
    if destination == .sweep { trail.append("Быстрая очистка") }
    if let thread { trail += ["Сессии", thread.label] }
    if let group = dockerSummary.first(where: { $0.rule == nav.dockerKind }) {
      trail.append(group.title)
    }
    if let item = nav.selection.flatMap({ store.index.items[$0] }) { trail.append(item.title) }
    return trail
  }
  var dockerSummary: [Finding] {
    let order = ["docker-volumes", "docker-images", "docker-build", "docker-containers"]
    return order.compactMap { rule in store.report?.findings.first { $0.rule == rule } }
  }
  /// The project's own folder, first on the page of all its links. A folder that holds other
  /// projects shows nothing of its own: the engine lists only what one project owns.
  var folder: Finding? {
    guard let project, nav.tab == .links,
      !store.index.projects.contains(where: { $0.path.hasPrefix(project.path + "/") })
    else { return nil }
    return project.folder(store.folders[project.path], without: store.finished)
  }
  var associations: Set<String> {
    guard let project else { return [] }
    return store.index.ids(in: project).union(
      store.suggestions.values.filter { $0.projectId == project.id }.map(\.id))
  }
  var scopedRows: [Finding] {
    reach.filter {
      (nav.facet == nil || $0.group == nav.facet) && (!nav.staleOnly || store.isStale($0))
    }
  }
  /// How many rows of each kind the page holds before the kind filter.
  var kinds: [Category: Int] {
    Dictionary(grouping: reach, by: \.group).mapValues(\.count)
  }
  /// Everything the page reaches, before the owner narrows it.
  private var reach: [Finding] {
    let report = store.report?.findings ?? []
    let base: [Finding]
    switch destination {
    case .project:
      let ids: Set<String>
      if nav.tab == .sessions {
        guard let thread else { return [] }
        ids = Set(thread.related).union(
          store.suggestions.values.filter { $0.sessionId == thread.id }.map(\.id))
      } else {
        ids = associations
      }
      base =
        ids.compactMap { store.index.items[$0] }.filter {
          nav.tab != .cleanup || $0.isCandidate
        } + (folder.map { [$0] } ?? [])
    case .docker:
      guard let kind = nav.dockerKind,
        let group = dockerSummary.first(where: { $0.rule == kind })
      else { return [] }
      base = (group.related ?? []).compactMap { store.index.items[$0] }
    case .shared:
      base = report.filter { store.index.owners[$0.id] == nil && $0.group != .docker }
    case .all: base = report
    // The overview, the owner's notebook and any page that brings its own content.
    default: return []
    }
    return base
  }
  var rows: [Finding] {
    let pinned = folder?.id
    return scopedRows.filter { item in
      nav.query.isEmpty
        || [
          item.title, item.shortPath ?? "", store.notes[item.id] ?? "",
          item.action?.object.id ?? "",
        ].contains { $0.localizedCaseInsensitiveContains(nav.query) }
    }.sorted { a, b in
      if (a.id == pinned) != (b.id == pinned) { return a.id == pinned }
      if nav.tab == .cleanup && destination != .docker && a.canChoose != b.canChoose {
        return a.canChoose
      }
      return order.before(
        store.assessment(a)?.at, store.assessment(b)?.at, a.bytes, b.bytes, a.id, b.id)
    }
  }
  /// A line of the list: one object, or the session logs of the agents under one line.
  enum Line: Identifiable {
    case item(Finding, grouped: Bool)
    case sessions([Finding])
    static let sessionsID = "agent-sessions"
    static let sessionRules: Set<String> = ["codex-session", "claude-sessions"]
    var id: String {
      switch self {
      case .item(let f, _): f.id
      case .sessions: Self.sessionsID
      }
    }
  }
  /// Two and more session logs fold into one line that stands where their total does in the
  /// order. An open group lists its logs right under it.
  func lines(_ rows: [Finding], open: Bool) -> [Line] {
    let logs = rows.filter { Line.sessionRules.contains($0.rule) }
    guard logs.count > 1 else { return rows.map { .item($0, grouped: false) } }
    var lines = rows.filter { !Line.sessionRules.contains($0.rule) }.map {
      Line.item($0, grouped: false)
    }
    let bytes = logs.compactMap(\.bytes).reduce(0, +)
    let at = date(of: logs)
    let pinned = folder?.id
    let place =
      lines.firstIndex { line in
        guard case .item(let f, _) = line, f.id != pinned else { return false }
        return order.before(at, store.assessment(f)?.at, bytes, f.bytes, Line.sessionsID, f.id)
      } ?? lines.count
    lines.insert(
      contentsOf: [.sessions(logs)] + (open ? logs.map { .item($0, grouped: true) } : []),
      at: place)
    return lines
  }
  /// The date a group of logs stands by and shows: its oldest log's under «Сначала старые»,
  /// its newest log's otherwise.
  func date(of logs: [Finding]) -> Double? {
    let dates = logs.compactMap { store.assessment($0)?.at }
    return order == .oldest ? dates.min() : dates.max()
  }
  func relativePath(_ f: Finding) -> String? {
    guard let path = f.path, let p = project, path.hasPrefix(p.path + "/") else { return nil }
    return String(path.dropFirst(p.path.count + 1))
  }
  func relation(for f: Finding) -> String? {
    guard let project else { return nil }
    if store.suggestions[f.id]?.projectId == project.id { return "Связь предложил агент" }
    let links = project.links.filter { $0.findingId == f.id }.map(\.relation)
    if links.contains("compose") { return "Рабочая папка Compose" }
    if links.contains("bind") { return "Папка подключена к контейнеру" }
    if links.contains("compose_label") { return "Метка проекта Compose" }
    return nil
  }
}
