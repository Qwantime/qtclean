import SwiftUI

/// What matters about a project: its name and place, how much it left behind and how much
/// of that can go without loss. Under it, the project's pages.
struct ProjectHeader: View {
  @ObservedObject var store: Store
  let project: Project
  let associations: Set<String>
  @Binding var nav: Navigation
  @Namespace private var underline
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(alignment: .center, spacing: Theme.Fathom.six) {
        VStack(alignment: .leading, spacing: Theme.Fathom.one) {
          Text(project.name).font(Theme.title).tracking(Theme.tightening).lineLimit(1)
          Text(project.shortPath).font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
            .truncationMode(.middle).textSelection(.enabled)
        }
        Spacer(minLength: Theme.Fathom.two)
        // The list reads the folder, the board measures it. Until one has, the figure waits.
        figure(
          "в папке",
          store.folders[project.path].flatMap { project.folder($0, without: store.finished).bytes }
            ?? store.board.desks[project.id]?.survey?.bytes,
          Theme.foam)
        figure("хвосты", store.weight(project), Theme.sand)
        // What «Сжать» of the survey takes: it loses nothing.
        let ready = store.board.squeeze(project.id)
        figure("можно убрать без потерь", ready?.bytes, Theme.shell, partial: ready?.partial == true)
      }
      .padding(.horizontal, Theme.Fathom.six).padding(.top, Theme.Fathom.three).padding(
        .bottom, Theme.Fathom.two)
      HStack(spacing: Theme.Fathom.four) {
        ForEach([ProjectTab.board, .links, .cleanup, .sessions], id: \.self) { tab in
          let active = nav.tab == tab
          Button {
            withAnimation(reduce ? nil : Theme.Motion.glide) {
              nav.tab = tab
              nav.facet = nil
              nav.session = nil
              nav.candidatesOnly = false
              nav.query = ""
            }
          } label: {
            Text(tab.rawValue).font(Theme.strong).foregroundStyle(active ? Theme.foam : Theme.mist)
              .frame(height: 34)
              .overlay(alignment: .bottom) {
                if active {
                  Rectangle().fill(Theme.current).frame(height: 2)
                    .matchedGeometryEffect(id: "tab", in: underline)
                }
              }
              .contentShape(Rectangle())
          }
          .buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
        }
        Spacer()
        Menu {
          Button("Показать в Finder") { reveal(project.path) }
          Button("В архив…") {
            store.archive.sheet = store.archive.configured ? .backup(project) : .setup
          }
          Button("Записка…") { store.openRecord(project) }.disabled(!store.boardIdle)
          // On the board, so that the whole-project sheet can follow the export there.
          Button("Выгрузить…") {
            nav.tab = .board
            store.exportProject(project)
          }
          .disabled(!store.boardIdle).accessibilityIdentifier("project-export")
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
          Image(systemName: "ellipsis")
        }
        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().tint(Theme.spray)
        .help("Действия проекта").accessibilityLabel("Действия проекта")
      }
      .padding(.horizontal, Theme.Fathom.six)
      .overlay(alignment: .bottom) { Seam() }
    }
    .task(id: "\(project.id)/\(store.epoch)") { store.openBoard(project) }
  }
  private func figure(_ caption: String, _ bytes: Int64?, _ tint: Color, partial: Bool = false)
    -> some View
  {
    VStack(alignment: .trailing, spacing: 0) {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) {
        // At least this much: a part of it has no size yet.
        if partial { Text("≥").font(Theme.sounding(20)).foregroundStyle(tint) }
        Sounding(bytes: bytes, size: 20, tint: tint)
      }
      Text(caption).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
    }
    .fixedSize()
  }
}

struct PlaceHeader: View {
  @ObservedObject var store: Store
  let place: Place
  @Binding var nav: Navigation

  var body: some View {
    let docker = place.destination == .docker
    HStack(alignment: .center, spacing: Theme.Fathom.three) {
      Tile(
        icon: place.page.icon, tint: docker ? Category.docker.tone : Theme.current, size: 36)
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text(place.title).font(Theme.title).tracking(Theme.tightening).lineLimit(1)
        Group {
          if docker {
            if let file = store.report?.findings.first(where: { $0.rule == "docker-vm" }) {
              Text("\(file.size) на диске Mac · образ виртуальной машины")
            } else {
              Text("Объекты локального движка")
            }
          } else if place.destination != .triage, let report = store.report {
            Text(report.date.stamp)
          }
        }
        .font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
      }
      Spacer(minLength: Theme.Fathom.two)
      if docker {
        Segments(
          label: "Вид Docker",
          options: [(false, "По проектам"), (true, "Технический состав")],
          selection: Binding(
            get: { nav.dockerDetails },
            set: {
              nav.dockerDetails = $0
              nav.dockerKind = nil
              nav.query = ""
              nav.candidatesOnly = false
            }))
      }
    }
    .padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.three)
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

struct SessionList: View {
  let project: Project?
  @Binding var nav: Navigation

  var body: some View {
    VStack(spacing: 0) {
      SearchInset(hint: "Поиск по папке или ID сессии", text: $nav.query)
        .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
      Seam()
      let list = (project?.sessions ?? []).filter {
        nav.query.isEmpty || $0.cwd.localizedCaseInsensitiveContains(nav.query)
          || $0.id.localizedCaseInsensitiveContains(nav.query)
      }
      if list.isEmpty {
        EmptyNote(
          title: "Сессий не найдено",
          text: "Здесь появляются сессии с рабочей папкой в этом проекте.", icon: "terminal")
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(list) { session in
              Button {
                nav.session = session.id
                nav.selection = nil
                nav.query = ""
              } label: {
                HStack(spacing: Theme.Fathom.three) {
                  Tile(icon: Category.agents.icon, tint: Category.agents.tone)
                  VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                    Text(session.label).font(Theme.strong)
                    Text((session.cwd as NSString).abbreviatingWithTildeInPath).font(Theme.note)
                      .lineLimit(1).truncationMode(.middle).foregroundStyle(Theme.mist)
                  }
                  Spacer()
                  Text(session.date.stamp).font(Theme.note).monospacedDigit()
                    .foregroundStyle(Theme.mist)
                  Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(Theme.murk)
                }
                .padding(.horizontal, Theme.Fathom.three).frame(minHeight: Theme.Size.row)
                .contentShape(Rectangle())
              }
              .buttonStyle(.plain).rowGround()
              Seam().padding(.leading, 48)
            }
          }
          .padding(.horizontal, Theme.Fathom.three)
        }
      }
    }
    .frame(maxHeight: .infinity)
  }
}
