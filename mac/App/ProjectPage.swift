import SwiftUI

struct ProjectHeader: View {
  @ObservedObject var store: Store
  let project: Project
  let associations: Set<String>
  @Binding var nav: Navigation

  var body: some View {
    HStack(spacing: 10) {
      Image(systemName: "folder.fill").font(.system(size: 24, weight: .medium)).foregroundStyle(
        Surface.teal)
      VStack(alignment: .leading, spacing: 2) {
        Text(project.name).font(.system(size: 24, weight: .semibold, design: .rounded)).lineLimit(
          1)
        Text(project.shortPath).font(.system(.caption, design: .monospaced)).foregroundStyle(
          .secondary
        )
        .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
      }
      Spacer()
      if nav.tab != .links {
        Button("К проекту") {
          nav.tab = .links
          nav.session = nil
          nav.facet = nil
        }
      }
      Menu {
        Button("Показать в Finder") { reveal(project.path) }
        ForEach([ProjectTab.links, .proposal, .cleanup, .sessions], id: \.self) { mode in
          Button(mode.rawValue) {
            nav.tab = mode
            nav.facet = nil
            nav.session = nil
            nav.candidatesOnly = false
            nav.query = ""
          }
        }
        Divider()
        Button("Проверить Docker с \(AgentClient.name)…") {
          store.prepareAgent(project: project, dockerOnly: true)
        }
        .disabled(
          store.busy != nil || !associations.contains { store.index.items[$0]?.group == .docker })
        Button("Найти хвосты вне папки…") {
          store.prepareAgent(project: project, outside: true)
        }
        .disabled(store.busy != nil)
        Button("Проверить проект целиком…") { store.checkRoot(project) }
          .disabled(store.busy != nil || store.projectHasHold(project))
      } label: {
        Image(systemName: "ellipsis.circle")
      }.menuStyle(.borderlessButton)
        .fixedSize().accessibilityLabel("Действия проекта")
    }.padding(.horizontal, 21).padding(.vertical, 10)
  }
}

struct PlaceHeader: View {
  @ObservedObject var store: Store
  let destination: Destination
  let title: String
  @Binding var nav: Navigation

  var body: some View {
    VStack(alignment: .leading, spacing: 9) {
      HStack(alignment: .center, spacing: 10) {
        Image(
          systemName: destination == .docker
            ? "square.3.layers.3d" : destination == .triage ? "tag" : "externaldrive.fill"
        )
        .font(.system(size: 21, weight: .medium)).foregroundStyle(
          destination == .docker ? .blue : Surface.teal)
        Text(title).font(.system(size: 29, weight: .semibold, design: .rounded)).lineLimit(1)
          .truncationMode(.middle)
        Spacer()
        if destination == .docker {
          Button(nav.dockerDetails ? "По проектам" : "Технический состав") {
            nav.dockerDetails.toggle()
            nav.dockerKind = nil
            nav.query = ""
            nav.candidatesOnly = false
          }
        }
      }
      if destination == .docker {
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
}

struct SessionList: View {
  let project: Project?
  @Binding var nav: Navigation

  var body: some View {
    VStack(spacing: 0) {
      SearchField(hint: "Поиск по папке или ID сессии", text: $nav.query)
      let list = (project?.sessions ?? []).filter {
        nav.query.isEmpty || $0.cwd.localizedCaseInsensitiveContains(nav.query)
          || $0.id.localizedCaseInsensitiveContains(nav.query)
      }
      if list.isEmpty {
        emptyState("Сессий не найдено", "Здесь появляются сессии с рабочей папкой в этом проекте.")
      } else {
        ScrollView {
          LazyVStack(spacing: 1) {
            ForEach(list) { s in
              Button {
                nav.session = s.id
                nav.selection = nil
                nav.query = ""
              } label: {
                HStack(spacing: 10) {
                  Image(systemName: "terminal").foregroundStyle(Color.indigo)
                  VStack(alignment: .leading, spacing: 4) {
                    Text(s.label).font(.body.weight(.medium))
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
}
