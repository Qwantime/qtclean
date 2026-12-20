import SwiftUI

struct ProjectDockerList: View {
  @ObservedObject var store: Store
  let open: (Project) -> Void
  private var objects: [Finding] {
    (store.report?.findings ?? []).filter {
      ["docker-volume", "docker-container", "docker-image", "docker-cache"].contains($0.rule)
    }
  }
  var body: some View {
    let all = objects
    let unowned = all.filter { store.index.owners[$0.id] == nil }
    let shared = all.filter { (store.index.owners[$0.id]?.count ?? 0) > 1 }
    let groups = store.index.projects.compactMap { p -> (Project, [Finding], Int64)? in
      let rows = all.filter { store.index.ids(in: p).contains($0.id) }
      guard !rows.isEmpty else { return nil }
      let volumes = rows.filter {
        $0.rule == "docker-volume" && store.index.owners[$0.id]?.count == 1
      }
      return (p, rows, volumes.compactMap(\.bytes).reduce(0, +))
    }.sorted { ($0.2, $0.0.path) > ($1.2, $1.0.path) }
    ScrollView {
      VStack(alignment: .leading, spacing: 0) {
        SectionLabel("Ресурсы по проектам").padding(.horizontal, Theme.Fathom.two)
        Text(
          "Откройте проект, чтобы проверить его ресурсы с \(AgentClient.name). Объём справа учитывает только собственные тома проекта."
        ).font(Theme.body).foregroundStyle(Theme.spray).padding(.top, Theme.Fathom.one)
          .padding(.bottom, Theme.Fathom.two).padding(.horizontal, Theme.Fathom.two)
        ForEach(groups, id: \.0.id) { group in
          Button {
            open(group.0)
          } label: {
            HStack(spacing: Theme.Fathom.three) {
              Tile(icon: "folder", tint: Category.workspace.tone)
              VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                Text(group.0.name).font(Theme.strong)
                Text(group.0.shortPath + " · связей \(group.1.count)").font(Theme.note)
                  .foregroundStyle(Theme.mist).lineLimit(1).truncationMode(.middle)
              }
              Spacer()
              Text(Finding.format(group.2)).font(Theme.sounding(13))
              Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                .foregroundStyle(Theme.murk)
            }
            .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
            .contentShape(Rectangle())
          }.buttonStyle(.plain).rowGround()
          Seam().padding(.leading, 46)
        }
        if groups.isEmpty {
          Text("Подтверждённых привязок к проектам в отчёте нет.").font(Theme.body)
            .foregroundStyle(Theme.mist).padding(.vertical, Theme.Fathom.two)
        }
        VStack(alignment: .leading, spacing: Theme.Fathom.two) {
          Label("Общие между проектами · \(shared.count)", systemImage: "person.2")
          Label("Без подтверждённого проекта · \(unowned.count)", systemImage: "link.badge.plus")
          Text("Эти объекты доступны в техническом составе.").font(Theme.note)
            .foregroundStyle(Theme.mist)
        }
        .font(Theme.strong).padding(.top, Theme.Fathom.four).padding(.horizontal, Theme.Fathom.two)
      }.padding(.horizontal, Theme.Fathom.four).padding(.vertical, Theme.Fathom.three)
    }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
}
