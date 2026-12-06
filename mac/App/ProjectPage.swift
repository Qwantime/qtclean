import SwiftUI

/// What matters about a project: its name and place, how much it left behind and how much
/// of that can go now. Under it, the project's pages.
struct ProjectHeader: View {
  @ObservedObject var store: Store
  let project: Project
  let associations: Set<String>
  @Binding var nav: Navigation
  @Namespace private var underline
  @Environment(\.accessibilityReduceMotion) private var reduce

  /// The engine's suggestions the owner may select as they stand.
  private var ready: Int64? {
    guard let offer = store.offers[project.id], offer.days == store.days else { return nil }
    return offer.items.filter { $0.suggested && store.canSelect($0.pick) }
      .compactMap(\.pick.bytes).reduce(0, +)
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(alignment: .center, spacing: Theme.Fathom.six) {
        VStack(alignment: .leading, spacing: Theme.Fathom.one) {
          Text(project.name).font(Theme.title).tracking(Theme.tightening).lineLimit(1)
          Text(project.shortPath).font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
            .truncationMode(.middle).textSelection(.enabled)
        }
        Spacer(minLength: Theme.Fathom.two)
        figure("хвосты", store.weight(project), Theme.sand)
        figure("можно убрать сейчас", ready, Theme.shell)
      }
      .padding(.horizontal, Theme.Fathom.six).padding(.top, Theme.Fathom.three).padding(
        .bottom, Theme.Fathom.two)
      HStack(spacing: Theme.Fathom.four) {
        ForEach([ProjectTab.links, .proposal, .cleanup, .sessions], id: \.self) { tab in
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
    .task(id: "\(project.id)/\(store.epoch)/\(store.days)") {
      _ = try? await store.loadOffer(project)
    }
  }
  private func figure(_ caption: String, _ bytes: Int64?, _ tint: Color) -> some View {
    VStack(alignment: .trailing, spacing: 0) {
      Sounding(bytes: bytes, size: 20, tint: tint)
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
