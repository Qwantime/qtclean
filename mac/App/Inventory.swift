import AppKit
import SwiftUI

enum Destination: Hashable {
  case project(String)
  case docker, shared, all, triage
}
private enum ProjectTab: String, CaseIterable {
  case cleanup = "Очистка"
  case links = "Все связи"
  case sessions = "Сессии"
}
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
  @Namespace private var navigation
  @State private var route: Destination?
  @State private var chosenTab: ProjectTab?
  @State private var selection: String?
  @State private var focusKey: String?
  @State private var session: String?
  @State private var dockerKind: String?
  @State private var facet: Category?
  @State private var candidatesOnly = false
  @State private var query = ""
  @State private var projectQuery = ""
  @State private var details = false
  @State private var showWarnings = false
  @State private var showHistory = false
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  init(store: Store, destination: Destination? = nil, finding: String? = nil) {
    self.store = store
    _route = State(initialValue: destination)
    _selection = State(initialValue: finding)
    _chosenTab = State(initialValue: finding == nil ? nil : .links)
  }
  private var projects: [Project] { store.index.projects }
  private var destination: Destination {
    if let route { return route }
    if let lastProject, projects.contains(where: { $0.id == lastProject }) {
      return .project(lastProject)
    }
    return projects.first.map { .project($0.id) } ?? .all
  }
  private var project: Project? {
    if case .project(let id) = destination { return projects.first { $0.id == id } }
    return nil
  }
  private var thread: Project.Session? { project?.sessions.first { $0.id == session } }
  private var tab: ProjectTab {
    get {
      if let chosenTab { return chosenTab }
      if let project, !project.links.isEmpty,
        !project.links.contains(where: { store.index.items[$0.findingId]?.isCandidate == true })
      {
        return .links
      }
      return .cleanup
    }
    nonmutating set { chosenTab = newValue }
  }
  private var dockerSummary: [Finding] {
    let order = ["docker-volumes", "docker-images", "docker-build", "docker-containers"]
    return order.compactMap { rule in store.report?.findings.first { $0.rule == rule } }
  }
  private var selected: Finding? { selection.flatMap { store.index.items[$0] } }
  private var associations: Set<String> {
    guard let project else { return [] }
    return store.index.ids(in: project).union(
      store.suggestions.values.filter { $0.projectId == project.id }.map(\.id))
  }
  private var rows: [Finding] {
    let report = store.report?.findings ?? []
    let base: [Finding]
    switch destination {
    case .project:
      let ids: Set<String>
      if tab == .sessions {
        guard let thread else { return [] }
        ids = Set(thread.related).union(
          store.suggestions.values.filter { $0.sessionId == thread.id }.map(\.id))
      } else {
        ids = associations
      }
      base = ids.compactMap { store.index.items[$0] }.filter { tab != .cleanup || $0.isCandidate }
    case .docker:
      guard let kind = dockerKind, let group = dockerSummary.first(where: { $0.rule == kind })
      else { return [] }
      base = (group.related ?? []).compactMap { store.index.items[$0] }
    case .shared:
      base = report.filter { store.index.owners[$0.id] == nil && $0.group != .docker }
    case .all: base = report
    case .triage: return []
    }
    return base.filter { item in
      (facet == nil || item.group == facet) && (!candidatesOnly || item.canChoose)
        && (query.isEmpty
          || [
            item.title, item.shortPath ?? "", store.notes[item.id] ?? "",
            item.action?.object.id ?? "",
          ].contains { $0.localizedCaseInsensitiveContains(query) })
    }.sorted { a, b in
      if tab == .cleanup && destination != .docker && a.canChoose != b.canChoose {
        return a.canChoose
      }
      if a.bytes != b.bytes { return (a.bytes ?? -1) > (b.bytes ?? -1) }
      return a.id < b.id
    }
  }
  var body: some View {
    GeometryReader { geo in
      let wide = geo.size.width >= 1000
      HStack(spacing: 0) {
        sidebar.frame(width: geo.size.width >= 1240 ? 205 : 165)
        Divider()
        VStack(spacing: 0) {
          topbar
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
          } else {
            header(wide: wide)
            if destination == .triage {
              MarkedDesk(store: store) { entry, item in
                selection = item.id
                focusKey = entry.target.relative == nil ? nil : entry.id
                details = !wide
              }
            } else if (project != nil && tab == .cleanup) || destination == .shared {
              InlineCleanup(
                store: store, items: rows, project: project, inspect: { goTo($0, detail: !wide) }
              )
              .id(project?.id ?? "shared").transition(.opacity)
            } else if destination == .docker && dockerKind == nil {
              DockerOverview(store: store, dockerSummary: dockerSummary) { kind, id in
                dockerKind = kind
                focusKey = nil
                selection = id ?? (wide ? dockerSummary.first(where: { $0.rule == kind })?.id : nil)
                candidatesOnly = false
                query = ""
                if !wide && id != nil { details = true }
              }
            } else if tab == .sessions && project != nil && session == nil {
              sessions
            } else {
              resourceList(wide: wide)
            }
          }
          tray
        }.frame(maxWidth: .infinity)
        if wide, let item = selected {
          Divider()
          Inspector(
            store: store, item: item, focusKey: $focusKey,
            inlineFiles: destination == .triage || destination == .shared || tab == .cleanup,
            open: { goTo($0, detail: false) },
            project: { navigate(.project($0)) }, close: { selection = nil }
          )
          .id(item.id).frame(width: min(400, max(335, geo.size.width * 0.31))).transition(
            .move(edge: .trailing).combined(with: .opacity))
        }
      }
      .animation(reduceMotion ? nil : .smooth(duration: 0.27), value: wide && selected != nil)
      .sheet(isPresented: $details) {
        if let item = selected {
          Inspector(
            store: store, item: item, focusKey: $focusKey, inlineFiles: true, compact: true,
            open: { goTo($0, detail: true) },
            project: {
              details = false
              navigate(.project($0))
            }, close: { details = false }
          ).id(item.id).frame(
            width: min(470, geo.size.width - 64), height: min(650, geo.size.height - 20))
        }
      }
      .onChange(of: wide) { _, full in if full { details = false } }
      .onAppear { if wide, selection == nil, let project { selection = soleReviewItem(project) } }
      .onOpenURL { url in
        guard url.scheme == "qtclean" else { return }
        NSApp.activate(ignoringOtherApps: true)
        guard url.host == "finding", let item = store.index.items[url.lastPathComponent] else {
          return
        }
        navigate(store.index.owners[item.id]?.first.map { .project($0.id) } ?? .all)
        tab = .links
        selection = item.id
        details = !wide
      }
    }
    .frame(minWidth: 730, minHeight: 490)
    .background(Color(nsColor: .windowBackgroundColor))
    .onChange(of: store.report?.scanId) { _, _ in
      if case .project(let id) = route, !projects.contains(where: { $0.id == id }) { route = nil }
      if let selection, store.index.items[selection] == nil { self.selection = nil }
    }
    .sheet(isPresented: $showHistory) {
      VStack(alignment: .leading, spacing: 12) {
        Text("Последняя очистка").font(.title2.weight(.semibold))
        List(store.history, id: \.id) { row in
          VStack(alignment: .leading, spacing: 4) {
            Text(row.name).font(.headline)
            Text(row.detail).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            Text(row.effect).font(.caption)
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
  private func navigate(_ next: Destination) {
    withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) {
      route = next
      if case .project(let id) = next { lastProject = id }
      facet = nil
      chosenTab = nil
      session = nil
      dockerKind = nil
      selection = nil
      focusKey = nil
      if case .project(let id) = next, let p = projects.first(where: { $0.id == id }) {
        selection = soleReviewItem(p)
      }
      query = ""
      candidatesOnly = false
    }
  }
  private func soleReviewItem(_ p: Project) -> String? {
    let ids = store.index.ids(in: p)
    guard ids.count == 1, let id = ids.first, store.index.items[id]?.isCandidate == false else {
      return nil
    }
    return id
  }
  private func goTo(_ item: Finding, detail: Bool) {
    if item.isDockerSummary || item.rule == "docker-vm" {
      navigate(.docker)
      dockerKind = item.isDockerSummary ? item.rule : nil
    }
    focusKey = nil
    selection = item.id
    details = detail
  }
  private var sidebar: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 10) {
        Image(systemName: "square.stack.3d.up.fill").font(.title2).foregroundStyle(Surface.teal)
        Text("QtClean").font(.system(size: 19, weight: .semibold, design: .rounded))
      }.padding(.horizontal, 16).padding(.vertical, 17)
      HStack(spacing: 6) {
        Image(systemName: "magnifyingglass")
        TextField("Найти проект", text: $projectQuery).textFieldStyle(.plain).accessibilityLabel(
          "Найти проект")
      }.font(.callout).foregroundStyle(.secondary).padding(7).background(
        .primary.opacity(0.055), in: RoundedRectangle(cornerRadius: 7)
      ).padding(.horizontal, 11)
      Text("Проекты").font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(
        .horizontal, 16
      ).padding(.top, 16).padding(.bottom, 5)
      ScrollView {
        LazyVStack(spacing: 2) {
          ForEach(
            projects.filter {
              projectQuery.isEmpty || $0.shortPath.localizedCaseInsensitiveContains(projectQuery)
            }
          ) { p in
            navRow(p.name, icon: "folder", to: .project(p.id), tip: p.shortPath)
          }
          if projects.isEmpty {
            Text("После полной проверки").font(.caption).foregroundStyle(.secondary).padding(9)
          }
        }.padding(.horizontal, 8)
      }
      Divider().padding(.vertical, 8)
      VStack(spacing: 2) {
        navRow("Мой разбор", icon: "tag", to: .triage)
        navRow("Docker", icon: "square.3.layers.3d", to: .docker)
        navRow("Общие хранилища", icon: "externaldrive", to: .shared)
        navRow("Все находки", icon: "list.bullet.rectangle", to: .all)
      }.padding(.horizontal, 8).padding(.bottom, 10)
    }.background(.regularMaterial)
  }
  private func navRow(_ title: String, icon: String, to dest: Destination, tip: String? = nil)
    -> some View
  {
    let active = dest == destination
    return Button {
      navigate(dest)
    } label: {
      HStack(spacing: 8) {
        Image(systemName: icon).foregroundStyle(active ? Surface.teal : Color.secondary).frame(
          width: 17)
        Text(title).lineLimit(1).font(.callout.weight(active ? .semibold : .regular))
        Spacer(minLength: 0)
      }.padding(.horizontal, 8).frame(height: 32).contentShape(Rectangle()).background {
        if active {
          RoundedRectangle(cornerRadius: 7).fill(Surface.teal.opacity(0.17)).matchedGeometryEffect(
            id: "sidebar-selection", in: navigation)
        }
      }

    }.buttonStyle(.plain).help(tip ?? title).accessibilityAddTraits(active ? .isSelected : [])
  }
  private var topbar: some View {
    HStack(spacing: 10) {
      Text(project == nil ? "Хранилище" : "Проекты").font(.callout.weight(.medium)).foregroundStyle(
        .secondary)
      Spacer()
      if store.busy != nil { ProgressView().controlSize(.small) }
      if store.canCancel {
        Button("Остановить") { store.cancel() }
      } else {
        Menu {
          Button("Полная проверка") {
            store.quick = false
            store.scan()
          }
          Button("Быстрая сводка") {
            store.quick = true
            store.scan()
          }
        } label: {
          Label("Проверить", systemImage: "arrow.clockwise")
        } primaryAction: {
          store.quick = false
          store.scan()
        }
        .fixedSize().disabled(store.busy != nil)
      }
      if store.pendingCount > 0 {
        Button {
          store.staged()
        } label: {
          Label(String(store.pendingCount), systemImage: "text.bubble.fill").foregroundStyle(
            Surface.teal)
        }
        .help("Разобрать предложения агента").accessibilityLabel(
          "Предложения агента · " + String(store.pendingCount)
        ).disabled(store.busy != nil)
      }
      Menu {
        Button("Скопировать настройки MCP") { store.copyMCP(paths: false) }
        Button("Скопировать MCP с локальными путями") { store.copyMCP(paths: true) }
        Button("Предложения агента…") { store.staged() }
        Divider()
        Button("Экспорт без путей…") { store.exportBrief(includeBranches: false) }
        Button("Экспорт с путями и ветками…") { store.exportBrief(includeBranches: true) }
        Button("Импорт пометок…") { store.importNotes() }
      } label: {
        Label("Агент", systemImage: "text.bubble")
      }.help("Агент и пометки").accessibilityLabel("Агент").fixedSize().disabled(store.busy != nil)
      Menu {
        Button("Выбрать папки проектов…") { store.scope() }
        Button("Стандартные папки") { store.defaultScope() }
        Divider()
        Button("Подключить каталог правил…") { store.catalog() }
        if store.rules != nil { Button("Встроенные правила") { store.defaultCatalog() } }
        if !store.history.isEmpty { Button("Журнал последней очистки…") { showHistory = true } }
        if let receipt = store.receipt, !receipt.moved.isEmpty {
          Button("Показать последнее перемещение") {
            NSWorkspace.shared.activateFileViewerSelecting(
              receipt.moved.compactMap { $0.trash.map { URL(fileURLWithPath: $0) } })
          }
        }
      } label: {
        Image(systemName: "slider.horizontal.3")
      }.fixedSize().help("Параметры").accessibilityLabel("Параметры").disabled(store.busy != nil)
    }.padding(.horizontal, 18).frame(height: 42)
  }
  private var title: String {
    if let project { return project.name }
    return switch destination {
    case .triage: "Мой разбор"
    case .docker: "Docker"
    case .shared: "Общие хранилища"
    default: "Все находки"
    }
  }
  private func header(wide: Bool) -> some View {
    VStack(alignment: .leading, spacing: 9) {
      HStack(alignment: .center, spacing: 10) {
        Image(
          systemName: project != nil
            ? "folder.fill"
            : destination == .docker
              ? "square.3.layers.3d" : destination == .triage ? "tag" : "externaldrive.fill"
        )
        .font(.system(size: 21, weight: .medium)).foregroundStyle(
          destination == .docker ? .blue : Surface.teal)
        Text(title).font(.system(size: 29, weight: .semibold, design: .rounded)).lineLimit(1)
          .truncationMode(.middle)
        Spacer()
        if let project {
          Button {
            reveal(project.path)
          } label: {
            Image(systemName: "arrow.up.forward.square")
          }.buttonStyle(.plain).foregroundStyle(.secondary).help("Показать проект в Finder")
        } else if destination == .docker,
          let item = dockerSummary.first(where: { $0.rule == dockerKind })
            ?? store.report?.findings.first(where: { $0.rule == "docker-vm" })
        {
          Button {
            goTo(item, detail: !wide)
          } label: {
            Label("Разобрать с Sol", systemImage: "text.bubble")
          }.controlSize(.small)
        }
      }
      if let project {
        Text(project.shortPath).font(.system(.caption, design: .monospaced)).foregroundStyle(
          .secondary
        ).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
        HStack(spacing: 6) {
          ForEach(ProjectTab.allCases, id: \.self) { value in
            let count =
              value == .sessions
              ? project.sessions.count
              : value == .links
                ? associations.count
                : associations.compactMap { store.index.items[$0] }.filter(\.isCandidate).count
            Button {
              withAnimation(reduceMotion ? nil : .snappy(duration: 0.25)) {
                tab = value
                facet = nil
                selection = nil
                session = nil
                candidatesOnly = false
                query = ""
              }
            } label: {
              HStack(spacing: 4) {
                Text(value.rawValue)
                if value != .cleanup {
                  Text("\(count)").monospacedDigit().foregroundStyle(.secondary)
                }
              }
              .font(.callout.weight(tab == value ? .semibold : .regular)).padding(.horizontal, 9)
              .padding(.vertical, 5)
              .background {
                if tab == value {
                  RoundedRectangle(cornerRadius: 7).fill(Surface.teal.opacity(0.17))
                    .matchedGeometryEffect(id: "project-tab", in: navigation)
                }
              }

            }.buttonStyle(.plain).accessibilityAddTraits(tab == value ? .isSelected : [])
          }
        }.padding(.top, 3)
        if tab == .links {
          let counts = Dictionary(
            grouping: associations.compactMap { store.index.items[$0] }, by: \.group)
          ScrollView(.horizontal) {
            HStack(spacing: 6) {
              ForEach(
                [Category.docker, .build, .worktrees, .workspace, .packages, .agents], id: \.self
              ) { group in
                if let items = counts[group] {
                  Button {
                    let off = facet == group
                    facet = off ? nil : group
                    tab = .links
                    selection = nil
                    query = ""
                    candidatesOnly = false
                  } label: {
                    HStack(spacing: 4) {
                      Image(systemName: group.icon).foregroundStyle(Surface.tone(group))
                      Text(group == .workspace ? "Данные" : group.label)
                      Text(String(items.count)).monospacedDigit().foregroundStyle(.secondary)
                    }.font(.caption).padding(.horizontal, 7).padding(.vertical, 4)
                      .background(
                        facet == group ? Surface.tone(group).opacity(0.17) : Surface.panel,
                        in: RoundedRectangle(cornerRadius: 5)
                      )
                      .overlay { RoundedRectangle(cornerRadius: 5).strokeBorder(Surface.line) }
                  }.buttonStyle(.plain).help("Показать связи проекта · " + group.label)
                }
              }
            }
          }.scrollIndicators(.hidden)
        }
      } else if destination == .docker {
        if let file = store.report?.findings.first(where: { $0.rule == "docker-vm" }) {
          Text("\(file.size) на диске Mac · образ виртуальной машины").font(.callout)
            .foregroundStyle(.secondary)
        } else {
          Text("Объекты локального движка").foregroundStyle(.secondary)
        }
      } else if destination != .triage, let report = store.report {
        Text(report.date.formatted(date: .abbreviated, time: .shortened)).font(.callout)
          .foregroundStyle(.secondary)
      }
    }.padding(.horizontal, 24).padding(.vertical, 16).frame(
      maxWidth: .infinity, alignment: .leading)
  }
  private var sessions: some View {
    VStack(spacing: 0) {
      search("Поиск по папке или ID сессии")
      let list = (project?.sessions ?? []).filter {
        query.isEmpty || $0.cwd.localizedCaseInsensitiveContains(query)
          || $0.id.localizedCaseInsensitiveContains(query)
      }
      if list.isEmpty {
        empty("Сессий не найдено", "Здесь появляются сессии с рабочей папкой в этом проекте.")
      } else {
        ScrollView {
          LazyVStack(spacing: 1) {
            ForEach(list) { s in
              Button {
                session = s.id
                selection = nil
                query = ""
              } label: {
                HStack(spacing: 10) {
                  Image(systemName: "terminal").foregroundStyle(Color.indigo)
                  VStack(alignment: .leading, spacing: 4) {
                    Text("Codex · \(s.id.prefix(8))").font(.body.weight(.medium))
                    Text((s.cwd as NSString).abbreviatingWithTildeInPath).font(.caption).lineLimit(
                      1
                    ).truncationMode(.middle).foregroundStyle(.secondary)
                  }
                  Spacer()
                  Text(s.date.formatted(date: .abbreviated, time: .shortened)).font(.caption)
                    .foregroundStyle(.secondary)
                  Image(systemName: "chevron.right").font(.caption)
                }.padding(.horizontal, 12).padding(.vertical, 8).contentShape(Rectangle())
              }.buttonStyle(.plain)
              Divider()
            }
          }.padding(.horizontal, 13)
        }
      }
    }.frame(maxHeight: .infinity)
  }
  private func search(_ hint: String) -> some View {
    HStack {
      Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
      TextField(hint, text: $query).textFieldStyle(.plain).accessibilityLabel(hint)
      if !query.isEmpty {
        Button {
          query = ""
        } label: {
          Image(systemName: "xmark.circle.fill")
        }.buttonStyle(.plain).foregroundStyle(.secondary)
      }
    }.padding(.horizontal, 9).frame(height: 28).background(
      .primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 6)
    ).padding(.horizontal, 18).padding(.vertical, 5)
  }
  private func resourceList(wide: Bool) -> some View {
    let list = rows.filter { !store.finished.contains($0.id) }
    return VStack(alignment: .leading, spacing: 0) {
      if let thread {
        Button {
          session = nil
          selection = nil
          query = ""
        } label: {
          Label("Сессии   /   Codex · \(thread.id.prefix(8))", systemImage: "chevron.left")
        }.buttonStyle(.plain).padding(.horizontal, 19)
      } else if destination == .docker,
        let group = dockerSummary.first(where: { $0.rule == dockerKind })
      {
        Button {
          dockerKind = nil
          selection = nil
          query = ""
          candidatesOnly = false
        } label: {
          Label("Docker   /   \(group.title) · \(group.size)", systemImage: "chevron.left")
        }.buttonStyle(.plain).padding(.horizontal, 19)
      }
      search("Поиск по находкам")
      HStack {
        Text("\(list.count) \(numberWord(list.count, "объект", "объекта", "объектов"))").font(
          .caption.weight(.semibold)
        ).foregroundStyle(.secondary)
        Spacer()
        Toggle("Только с выбором", isOn: $candidatesOnly).toggleStyle(.checkbox).font(.caption)
      }.padding(.horizontal, 20).padding(.vertical, 7)
      Divider()
      if list.isEmpty {
        empty(
          "Нет подходящих объектов",
          project != nil && tab == .cleanup
            ? "Откройте «Все связи» для просмотра рабочих данных проекта."
            : "Измените фильтр или область проверки.")
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(list) { item in
              if item.cleanup != nil {
                InspectableFolder(store: store, item: item, inspect: { goTo(item, detail: !wide) })
              } else if let option = CleanupOption(object: item) {
                CleanupOptionRow(store: store, option: option, info: { goTo(item, detail: !wide) })
              } else {
                ResourceRow(
                  store: store, item: item, selected: item.id == selection,
                  relation: relation(for: item) ?? relativePath(item)
                ) { goTo(item, detail: !wide) }
              }
              if wide, item.hasBackupInventory, item.id == selection {
                BackupContents(store: store, item: item, focusKey: $focusKey)
                  .padding(.leading, 23).padding(.vertical, 5).transition(.opacity)
              }
              Divider().padding(.leading, 46)
            }
          }.padding(.horizontal, 10)
        }.frame(maxHeight: .infinity)
      }
    }.frame(maxHeight: .infinity)
  }
  private func relativePath(_ f: Finding) -> String? {
    guard let path = f.path, let p = project, path.hasPrefix(p.path + "/") else { return nil }
    return String(path.dropFirst(p.path.count + 1))
  }
  private func relation(for f: Finding) -> String? {
    guard let project else { return nil }
    if store.suggestions[f.id]?.projectId == project.id { return "Связь предложил агент" }
    let links = project.links.filter { $0.findingId == f.id }.map(\.relation)
    if links.contains("compose") { return "Рабочая папка Compose" }
    if links.contains("bind") { return "Папка подключена к контейнеру" }
    if links.contains("compose_label") { return "Метка проекта Compose" }
    return nil
  }
  private func empty(_ title: String, _ text: String) -> some View {
    ContentUnavailableView(title, systemImage: "tray", description: Text(text)).frame(
      maxWidth: .infinity, maxHeight: .infinity)
  }
  private var tray: some View {
    VStack(alignment: .leading, spacing: 0) {
      Divider()
      if let message = store.message, store.progress == nil {
        HStack {
          Text(message).font(.caption).foregroundStyle(.secondary)
          Spacer()
          Button {
            store.message = nil
          } label: {
            Image(systemName: "xmark")
          }.buttonStyle(.plain)
        }.padding(.horizontal, 16).padding(.top, 6)
      }
      if let p = store.progress {
        VStack(alignment: .leading, spacing: 6) {
          HStack {
            Text("Очистка · \(p.done) из \(p.total)").font(.headline)
            Spacer()
            Button(store.stopping ? "Останавливаем…" : "Остановить после объекта") {
              store.stopping = true
            }.disabled(store.stopping)
          }
          ProgressView(value: Double(p.done), total: Double(p.total)).tint(Surface.teal).animation(
            reduceMotion ? nil : .easeInOut(duration: 0.2), value: p.done)
          HStack {
            ProgressView().controlSize(.small)
            Text(p.name).font(.caption).lineLimit(1).truncationMode(.middle)
          }
        }.padding(14).transition(.opacity.combined(with: .move(edge: .bottom)))
      } else {
        HStack(spacing: 9) {
          Image(systemName: store.picks.isEmpty ? "checklist" : "checkmark.circle.fill").font(
            .title2
          )
          .foregroundStyle(store.picks.isEmpty ? Color.secondary : Surface.teal)
          VStack(alignment: .leading, spacing: 3) {
            Text(
              store.picks.isEmpty
                ? "Ничего не выбрано" : "Выбрано \(store.picks.count) · \(store.selectedSize)"
            )
            .font(.headline.monospacedDigit()).contentTransition(.numericText())
            if !store.picks.isEmpty {
              Text(store.selectionEffects).font(.caption).foregroundStyle(.secondary).transition(
                .opacity.combined(with: .offset(y: 4)))
            }
          }
          Spacer()
          if !store.picks.isEmpty {
            Button {
              store.reviewing = true
            } label: {
              Image(systemName: "list.bullet.rectangle")
            }
            .buttonStyle(.plain).help("Посмотреть выбранные объекты").accessibilityLabel(
              "Посмотреть выбор")
          }
          if let warnings = store.report?.warnings, !warnings.isEmpty {
            Button {
              showWarnings.toggle()
            } label: {
              Image(systemName: "info.circle")
            }.buttonStyle(.plain).help("Область и ограничения проверки")
              .popover(isPresented: $showWarnings) {
                VStack(alignment: .leading, spacing: 8) {
                  ForEach(warnings, id: \.self) { Text($0).font(.callout) }
                }.padding().frame(width: 320)
              }
          }
          InventoryControl(
            kind: .confirmation(destructive: store.picks.values.contains { $0.method != .trash }),
            title: store.picks.isEmpty ? "Очистить выбранное" : store.confirmationTitle,
            identifier: "confirm-selection", enabled: store.busy == nil && !store.picks.isEmpty,
            action: store.confirmSelection
          )
          .fixedSize()
        }.padding(.horizontal, 20).frame(height: 63).animation(
          reduceMotion ? nil : .smooth(duration: 0.23), value: store.picks.isEmpty)

      }
    }.background(.regularMaterial).clipped()
      .animation(reduceMotion ? nil : .smooth(duration: 0.28), value: store.progress != nil)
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
