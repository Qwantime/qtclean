import Foundation

enum Destination: Hashable {
  case home
  case project(String)
  case docker, shared, triage, all, archive, large, copies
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
    Page(destination: .large, title: "Крупные файлы", icon: "doc.badge.ellipsis"),
    Page(destination: .copies, title: "Дубликаты", icon: "doc.on.doc"),
  ]
}
enum ProjectTab: String, CaseIterable {
  case proposal = "Предложение"
  case cleanup = "Файлы и сборки"
  case links = "Все связи"
  case sessions = "Сессии"
}

/// Where the owner is and what the page is narrowed to.
struct Navigation {
  var route: Destination?
  var chosenTab: ProjectTab?
  var selection: String?
  var terminalDraft: String?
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
    get { chosenTab ?? .links }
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
      base = ids.compactMap { store.index.items[$0] }.filter {
        nav.tab != .cleanup || $0.isCandidate
      }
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
    scopedRows.filter { item in
      nav.query.isEmpty
        || [
          item.title, item.shortPath ?? "", store.notes[item.id] ?? "",
          item.action?.object.id ?? "",
        ].contains { $0.localizedCaseInsensitiveContains(nav.query) }
    }.sorted { a, b in
      if nav.tab == .cleanup && destination != .docker && a.canChoose != b.canChoose {
        return a.canChoose
      }
      return order.before(
        store.assessment(a)?.at, store.assessment(b)?.at, a.bytes, b.bytes, a.id, b.id)
    }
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
