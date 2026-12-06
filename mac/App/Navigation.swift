import Foundation

enum Destination: Hashable {
  case project(String)
  case docker, shared, all, triage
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
  var title: String {
    if let project { return project.name }
    return switch destination {
    case .triage: "Мой разбор"
    case .docker: "Docker"
    case .shared: "Общие хранилища"
    default: "Все находки"
    }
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
    case .triage: return []
    }
    return base.filter { nav.facet == nil || $0.group == nav.facet }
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
