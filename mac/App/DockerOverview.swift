import SwiftUI

struct DockerOverview: View {
  @ObservedObject var store: Store
  let dockerSummary: [Finding]
  let open: (String, String?) -> Void
  @State private var query = ""
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Theme.Fathom.three) {
        if dockerSummary.isEmpty {
          EmptyNote(
            title: "Нет сводки Docker",
            text: "Запустите локальный движок и выполните полную проверку.", icon: "shippingbox")
        } else {
          let largest = max(1, dockerSummary.compactMap(\.bytes).max() ?? 1)
          LazyVGrid(
            columns: [
              GridItem(.flexible(), spacing: Theme.Fathom.three), GridItem(.flexible()),
            ], spacing: Theme.Fathom.three
          ) {
            ForEach(dockerSummary) { group in
              let children = (group.related ?? []).compactMap { store.index.items[$0] }
              let selectable = children.compactMap(Pick.init).filter(store.canSelect).count
              Button {
                open(group.rule, nil)
              } label: {
                VStack(alignment: .leading, spacing: Theme.Fathom.two) {
                  HStack(spacing: Theme.Fathom.two) {
                    Tile(icon: dockerIcon(group.rule), tint: Category.docker.tone, size: 24)
                    Text(group.title).font(Theme.strong).lineLimit(1)
                    Spacer()
                    Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                      .foregroundStyle(Theme.murk)
                  }
                  HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) {
                    if group.partial { Text("≥").font(Theme.sounding(13)) }
                    Sounding(bytes: group.bytes, size: 20)
                  }
                  Text(
                    group.related == nil
                      ? (group.evidence.first ?? "Требуется полная проверка")
                      : "\(children.count) \(numberWord(children.count,"объект","объекта","объектов"))"
                        + (selectable > 0 ? " · к выбору \(selectable)" : " · для просмотра")
                  ).font(Theme.note).foregroundStyle(Theme.spray).lineLimit(1)
                  // The group's share of the largest group, as a level.
                  Capsule().fill(Theme.trench).frame(height: 3).overlay(alignment: .leading) {
                    Capsule().fill(Theme.sand).frame(height: 3)
                      .scaleEffect(
                        x: max(0.01, Double(group.bytes ?? 0) / Double(largest)), y: 1,
                        anchor: .leading)
                  }
                }
                .padding(Theme.Fathom.three)
                .background(
                  Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab)
                )
                .overlay {
                  RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.seam)
                }
                .contentShape(Rectangle())
              }.buttonStyle(.plain)
            }
          }
          let volumes = (dockerSummary.first { $0.rule == "docker-volumes" }?.related ?? [])
            .compactMap { store.index.items[$0] }.sorted { ($0.bytes ?? 0) > ($1.bytes ?? 0) }
          if !volumes.isEmpty {
            SectionLabel("Крупные тома").padding(.top, Theme.Fathom.two)
            VStack(spacing: 0) {
              ForEach(Array(volumes.prefix(3))) { f in
                Button {
                  open("docker-volumes", f.id)
                } label: {
                  HStack(spacing: Theme.Fathom.three) {
                    Tile(icon: "externaldrive", tint: Category.docker.tone)
                    VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                      Text(f.title).font(Theme.strong).lineLimit(1).truncationMode(.middle)
                      Text(
                        store.index.owners[f.id]?.map(\.name).joined(separator: ", ")
                          ?? "Проект не определён"
                      )
                      .font(Theme.note).lineLimit(1).foregroundStyle(Theme.mist)
                    }
                    Spacer()
                    Text(f.size).font(Theme.sounding(13))
                    Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                      .foregroundStyle(Theme.murk)
                  }
                  .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
                  .contentShape(Rectangle())
                }.buttonStyle(.plain).rowGround().help(f.title)
                Seam().padding(.leading, 46)
              }
            }
          }
          Text("Размеры категорий рассчитаны Docker. Образы и кэш могут использовать общие слои.")
            .font(Theme.note).foregroundStyle(Theme.mist)
          let candidates = (store.report?.findings ?? []).filter {
            $0.group == .docker && $0.action != nil && !store.finished.contains($0.id)
          }.compactMap { CleanupOption(object: $0) }
          if !candidates.isEmpty {
            HStack {
              SectionLabel("Объекты для проверки · \(candidates.count)")
              Spacer()
              SearchInset(hint: "Найти образ или слой", text: $query).frame(maxWidth: 230)
            }.padding(.top, Theme.Fathom.two)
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
                Seam().padding(.leading, 46)
              }
            }
          }

        }
      }.padding(.horizontal, Theme.Fathom.five).padding(.bottom, Theme.Fathom.three)
    }.frame(maxWidth: .infinity, maxHeight: .infinity)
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
