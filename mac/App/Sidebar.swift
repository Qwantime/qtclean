import SwiftUI

struct Sidebar: View {
  @ObservedObject var store: Store
  let current: Destination
  let go: (Destination) -> Void
  @State private var projectQuery = ""
  @Namespace private var navigation

  var body: some View {
    let projects = store.index.projects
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
            navRow(
              p.name, icon: "folder", to: .project(p.id), tip: p.shortPath,
              weight: store.weight(p))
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
  private func navRow(
    _ title: String, icon: String, to dest: Destination, tip: String? = nil, weight: Int64? = nil
  ) -> some View {
    let active = dest == current
    return Button {
      go(dest)
    } label: {
      HStack(spacing: 8) {
        Image(systemName: icon).foregroundStyle(active ? Surface.teal : Color.secondary).frame(
          width: 17)
        Text(title).lineLimit(1).font(.callout.weight(active ? .semibold : .regular))
        Spacer(minLength: 4)
        if let weight, weight > 0 {
          Text(ByteCountFormatter.string(fromByteCount: weight, countStyle: .file))
            .font(.caption.monospacedDigit()).foregroundStyle(.secondary).lineLimit(1)
            .layoutPriority(1)
        }
      }.padding(.horizontal, 8).frame(height: 32).contentShape(Rectangle()).background {
        if active {
          RoundedRectangle(cornerRadius: 7).fill(Surface.teal.opacity(0.17)).matchedGeometryEffect(
            id: "sidebar-selection", in: navigation)
        }
      }

    }.buttonStyle(.plain).help(tip ?? title).accessibilityAddTraits(active ? .isSelected : [])
  }
}
