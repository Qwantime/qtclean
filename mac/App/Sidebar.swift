import SwiftUI

struct Sidebar: View {
  @ObservedObject var store: Store
  @ObservedObject var asks: AgentAsks
  let current: Destination
  let go: (Destination) -> Void
  @State private var projectQuery = ""
  @Namespace private var selection

  var body: some View {
    let projects = store.index.projects
    let heaviest = projects.map(store.weight).max() ?? 0
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        Mark(size: 24)
        Text("QtClean").font(Theme.brand)
      }
      // The window buttons sit in the corner above the mark.
      .padding(.horizontal, Theme.Fathom.four).padding(.top, 40).padding(
        .bottom, Theme.Fathom.three)
      pageRow(.home).padding(.horizontal, Theme.Fathom.two)
      HStack {
        SectionLabel("Проекты")
        Spacer()
        if !projects.isEmpty {
          Text("\(projects.count)").font(Theme.sounding(11, .medium)).foregroundStyle(Theme.murk)
        }
      }
      .padding(.horizontal, Theme.Fathom.four).padding(.top, Theme.Fathom.four).padding(
        .bottom, Theme.Fathom.two)
      SearchInset(hint: "Найти проект", text: $projectQuery)
        .padding(.horizontal, Theme.Fathom.three).padding(.bottom, Theme.Fathom.two)
      ScrollView {
        LazyVStack(spacing: 1) {
          ForEach(
            projects.filter {
              projectQuery.isEmpty || $0.shortPath.localizedCaseInsensitiveContains(projectQuery)
            }
          ) { project in
            let weight = store.weight(project)
            SidebarRow(
              active: current == .project(project.id), selection: selection,
              tip: project.shortPath, action: { go(.project(project.id)) }
            ) { active in
              VStack(spacing: Theme.Fathom.one) {
                HStack(spacing: Theme.Fathom.two) {
                  Text(project.name).font(active ? Theme.strong : Theme.body).lineLimit(1)
                    .foregroundStyle(active ? Theme.foam : Theme.spray)
                  Spacer(minLength: Theme.Fathom.one)
                  if let settled = store.settled.line(project.id) {
                    Image(systemName: "checkmark.circle").font(.system(size: 10, weight: .medium))
                      .foregroundStyle(Theme.kelp).help(settled).accessibilityLabel(settled)
                  }
                  if asks.waiting[project.id] != nil {
                    Image(systemName: "exclamationmark.bubble.fill").font(.system(size: 11))
                      .foregroundStyle(Theme.amber).help("Агент ждёт ответа")
                      .accessibilityLabel("Агент ждёт ответа")
                  }
                  if weight > 0 {
                    Text(Finding.format(weight)).font(Theme.sounding(11, .medium)).lineLimit(1)
                      .foregroundStyle(active ? Theme.spray : Theme.mist).layoutPriority(1)
                  }
                }
                // The project's level: its leftovers against the heaviest project.
                Capsule().fill(Theme.sand.opacity(active ? 0.95 : 0.6))
                  .frame(height: 1.5)
                  .scaleEffect(
                    x: weight > 0 ? max(0.012, Double(weight) / Double(heaviest)) : 0, y: 1,
                    anchor: .leading)
              }
              .padding(.top, Theme.Fathom.two).padding(.bottom, Theme.Fathom.one)
            }
          }
          if projects.isEmpty {
            Text("Появятся после полной проверки").font(Theme.note).foregroundStyle(Theme.mist)
              .frame(maxWidth: .infinity, alignment: .leading).padding(Theme.Fathom.two)
          }
        }
        .padding(.horizontal, Theme.Fathom.two)
      }
      Seam().padding(.vertical, Theme.Fathom.two)
      VStack(spacing: 1) { ForEach(Page.fixed, id: \.destination) { pageRow($0) } }
        .padding(.horizontal, Theme.Fathom.two).padding(.bottom, Theme.Fathom.three)
    }
    .background(Theme.abyss)
  }
  private func pageRow(_ page: Page) -> some View {
    SidebarRow(
      active: current == page.destination, selection: selection, tip: page.title,
      action: { go(page.destination) }
    ) { active in
      HStack(spacing: Theme.Fathom.two) {
        Image(systemName: page.icon).font(.system(size: 12, weight: .medium))
          .foregroundStyle(active ? Theme.current : Theme.mist).frame(width: 18)
        Text(page.title).font(active ? Theme.strong : Theme.body).lineLimit(1)
          .foregroundStyle(active ? Theme.foam : Theme.spray)
        Spacer(minLength: 0)
      }
      .frame(height: 30)
    }
  }
}

/// One destination. The selection slides between rows as one piece of raised water.
private struct SidebarRow<Label: View>: View {
  let active: Bool
  let selection: Namespace.ID
  let tip: String
  let action: () -> Void
  @ViewBuilder let label: (Bool) -> Label
  @State private var hovering = false

  var body: some View {
    Button(action: action) {
      label(active).padding(.horizontal, Theme.Fathom.two).contentShape(Rectangle())
        .background {
          if active {
            RoundedRectangle(cornerRadius: Theme.Radius.stone).fill(Theme.swell)
              .matchedGeometryEffect(id: "selection", in: selection)
          } else if hovering {
            RoundedRectangle(cornerRadius: Theme.Radius.stone).fill(Theme.swell.opacity(0.5))
          }
        }
    }
    .buttonStyle(.plain).help(tip).accessibilityAddTraits(active ? .isSelected : [])
    .onHover { hovering = $0 }
  }
}
