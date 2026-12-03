import SwiftUI

struct DockerOverview: View {
  @ObservedObject var store: Store
  let dockerSummary: [Finding]
  let open: (String, String?) -> Void
  @State private var query = ""
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 9) {
        if dockerSummary.isEmpty {
          ContentUnavailableView(
            "Нет сводки Docker", systemImage: "shippingbox",
            description: Text("Запустите локальный движок и выполните полную проверку."))
        } else {
          LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 9) {
            ForEach(dockerSummary) { group in
              let children = (group.related ?? []).compactMap { store.index.items[$0] }
              let selectable = children.compactMap(Pick.init).filter(store.canSelect).count
              let color = dockerColor(group.rule)
              Button {
                open(group.rule, nil)
              } label: {
                VStack(alignment: .leading, spacing: 7) {
                  HStack(spacing: 7) {
                    Image(systemName: dockerIcon(group.rule)).foregroundStyle(color).frame(
                      width: 23, height: 23
                    )
                    .background(color.opacity(0.14), in: RoundedRectangle(cornerRadius: 6))
                    Text(group.title).font(.headline).lineLimit(1)
                    Spacer()
                    Image(systemName: "chevron.right").font(.caption2).foregroundStyle(.tertiary)
                  }
                  Text(group.size).font(.system(size: 22, weight: .medium, design: .rounded))
                    .monospacedDigit()
                  Text(
                    group.related == nil
                      ? (group.evidence.first ?? "Требуется полная проверка")
                      : "\(children.count) \(numberWord(children.count,"объект","объекта","объектов"))"
                        + (selectable > 0 ? " · к выбору \(selectable)" : " · для просмотра")
                  ).font(.caption).foregroundStyle(.secondary)
                  GeometryReader { geo in
                    Capsule().fill(.primary.opacity(0.065)).overlay(alignment: .leading) {
                      Capsule().fill(color.opacity(0.70)).frame(
                        width: max(
                          2,
                          geo.size.width * CGFloat(group.bytes ?? 0)
                            / CGFloat(max(1, dockerSummary.compactMap(\.bytes).max() ?? 1))))
                    }
                  }.frame(height: 3)
                }.padding(12).background(Surface.panel, in: RoundedRectangle(cornerRadius: 10))
                  .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(Surface.line) }
              }.buttonStyle(.plain)
            }
          }
          let volumes = (dockerSummary.first { $0.rule == "docker-volumes" }?.related ?? [])
            .compactMap { store.index.items[$0] }.sorted { ($0.bytes ?? 0) > ($1.bytes ?? 0) }
          if !volumes.isEmpty {
            Text("Крупные тома").font(.headline).padding(.top, 6)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150))], alignment: .leading, spacing: 8)
            {
              ForEach(Array(volumes.prefix(3))) { f in
                Button {
                  open("docker-volumes", f.id)
                } label: {
                  VStack(alignment: .leading, spacing: 4) {
                    Label(f.size, systemImage: "externaldrive").font(.callout.weight(.semibold))
                      .foregroundStyle(.purple)
                    Text(f.title).font(.caption).lineLimit(1).truncationMode(.middle)
                    Text(
                      store.index.owners[f.id]?.map(\.name).joined(separator: ", ")
                        ?? "Проект не определён"
                    )
                    .font(.caption).lineLimit(1).foregroundStyle(.secondary)
                  }.frame(maxWidth: .infinity, alignment: .leading).padding(8).background(
                    .primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 7))
                }.buttonStyle(.plain).help(f.title)
              }
            }
          }
          Text("Размеры категорий рассчитаны Docker. Образы и кэш могут использовать общие слои.")
            .font(.caption).foregroundStyle(.secondary).padding(.top, 3)
          let candidates = (store.report?.findings ?? []).filter {
            $0.group == .docker && $0.action != nil && !store.finished.contains($0.id)
          }.compactMap { CleanupOption(object: $0) }
          if !candidates.isEmpty {
            HStack {
              Text("Объекты для проверки · \(candidates.count)").font(.headline)
              Spacer()
              TextField("Найти образ или слой", text: $query).textFieldStyle(.roundedBorder).frame(
                maxWidth: 215)
            }.padding(.top, 8)
            LazyVStack(spacing: 0) {
              ForEach(
                candidates.filter {
                  $0.matches(query)
                    || $0.parent.action?.object.id?.localizedCaseInsensitiveContains(query) == true
                }
              ) { row in
                CleanupOptionRow(
                  store: store, option: row,
                  info: {
                    open(
                      row.parent.rule == "docker-cache" ? "docker-build" : "docker-images",
                      row.parent.id)
                  })
                Divider().padding(.leading, 40)
              }
            }
          }

        }
      }.padding(.horizontal, 19).padding(.bottom, 14)
    }.frame(maxWidth: .infinity, maxHeight: .infinity)
  }
  private func dockerColor(_ id: String) -> Color {
    switch id {
    case "docker-volumes": .purple
    case "docker-images": .blue
    case "docker-build": .orange
    default: .teal
    }
  }
  private func dockerIcon(_ id: String) -> String {
    switch id {
    case "docker-volumes": "externaldrive"
    case "docker-images": "square.stack"
    case "docker-containers": "shippingbox"
    default: "hammer"
    }
  }
}
