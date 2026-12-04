import SwiftUI

struct ProjectProposalView: View {
  @ObservedObject var store: Store
  let project: Project
  let inspect: (Finding) -> Void
  let links: () -> Void
  @State private var expanded: Set<String> = []
  @State private var error: String?
  @AppStorage("proposal-order") private var order: InventoryOrder = .oldest
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  private var offer: ProjectOffer? {
    guard let value = store.offers[project.id], value.days == store.days else { return nil }
    return value
  }
  private var ready: [OfferItem] {
    offer?.items.filter { $0.suggested && store.canSelect($0.pick) } ?? []
  }
  private var linked: [Finding] {
    store.index.ids(in: project).compactMap { store.index.items[$0] }
  }
  private func date(_ item: OfferItem) -> Double? {
    switch item.pick.source {
    case .file(_, _, _, let entry): return entry.assessment?.at
    case .duplicate(_, let relative, _):
      return store.backupInventories[item.pick.parentID]?.files.first(where: {
        $0.relative == relative
      })?.modified
    default: return store.index.items[item.pick.parentID].flatMap { store.assessment($0)?.at }
    }
  }
  var body: some View {
    let docker = linked.filter { $0.group == .docker }
    let fits = ready.map(\.pick)
    let total = fits.compactMap(\.bytes).reduce(0, +)
    let groups = Dictionary(grouping: ready, by: { $0.pick.parentID }).sorted {
      ($0.value.compactMap(\.pick.bytes).reduce(0, +), $0.key) > (
        $1.value.compactMap(\.pick.bytes).reduce(0, +), $1.key
      )
    }
    ScrollView {
      VStack(alignment: .leading, spacing: 20) {
        VStack(alignment: .leading, spacing: 11) {
          HStack {
            Label("Предложение очистки", systemImage: "checklist").font(.headline).foregroundStyle(
              Surface.teal)
            Spacer()
            Button("Найти ещё с \(AgentClient.name)…") { store.prepareAgent(project: project) }.disabled(
              store.busy != nil)
          }
          if let offer {
            Text(fits.isEmpty ? "Нет готовых действий" : Finding.format(total))
              .font(.system(size: 32, weight: .semibold, design: .rounded)).monospacedDigit()
            if fits.isEmpty {
              Text(
                offer.issues.isEmpty
                  ? "Ядро не нашло объектов для точечной очистки по выбранным правилам."
                  : "Готовых действий пока нет. Ниже указано, что требует разбора."
              ).foregroundStyle(.secondary)
            } else {
              HStack(spacing: 14) {
                InventoryControl(
                  kind: .proposal(fits.allSatisfy { store.picks[$0.id] != nil }),
                  title: fits.allSatisfy { store.picks[$0.id] != nil }
                    ? "Снять выбор" : "Выбрать предложение", identifier: "choose-proposal",
                  enabled: store.busy == nil
                ) { store.toggleAll(fits) }
                Text("\(fits.count) \(numberWord(fits.count,"объект","объекта","объектов"))")
                  .foregroundStyle(.secondary)
              }
            }
          } else if let error {
            Text(error).foregroundStyle(.secondary)
          } else {
            HStack {
              ProgressView().controlSize(.small)
              Text("Проверяем сигнатуры и поколения файлов…")
            }.foregroundStyle(.secondary)
          }
        }.padding(18).frame(maxWidth: .infinity, alignment: .leading)
          .background(Surface.teal.opacity(0.075), in: RoundedRectangle(cornerRadius: 12))
        ForEach(groups, id: \.key) { group in
          if let item = store.index.items[group.key] {
            VStack(alignment: .leading, spacing: 6) {
              HStack {
                Button {
                  withAnimation(reduceMotion ? nil : .smooth(duration: 0.2)) {
                    if !expanded.insert(group.key).inserted { expanded.remove(group.key) }
                  }
                } label: {
                  HStack {
                    Image(
                      systemName: expanded.contains(group.key) ? "chevron.down" : "chevron.right"
                    ).frame(width: 13)
                    Text(item.title).fontWeight(.semibold)
                    Text(String(group.value.count)).foregroundStyle(.secondary)
                  }
                }.buttonStyle(.plain)
                Spacer()
                Text(Finding.format(group.value.compactMap(\.pick.bytes).reduce(0, +)))
                  .monospacedDigit()
                Button {
                  inspect(item)
                } label: {
                  Image(systemName: "info.circle")
                }.buttonStyle(.plain).accessibilityLabel("Разобрать " + item.title)
              }
              if let first = group.value.first {
                Text(first.reason).font(.callout).foregroundStyle(.secondary).lineLimit(2).padding(
                  .leading, 21)
              }
              if expanded.contains(group.key) {
                HStack {
                  Spacer()
                  OrderPicker(order: $order)
                }
                ForEach(
                  group.value.sorted {
                    order.before(date($0), date($1), $0.pick.bytes, $1.pick.bytes, $0.id, $1.id)
                  }
                ) { option in
                  HStack {
                    InventoryControl(
                      kind: .checkbox(store.picks[option.id] != nil),
                      title: "Выбрать " + option.pick.name, identifier: "choose-" + option.id,
                      enabled: store.busy == nil
                    ) { store.toggle(option.pick) }
                    VStack(alignment: .leading) {
                      Text(option.pick.name).lineLimit(2)
                      Text(Assessment.date(date(option))).font(.caption).foregroundStyle(.secondary)
                      Text(option.pick.detail).font(.caption).foregroundStyle(.secondary).lineLimit(
                        1
                      ).truncationMode(.middle)
                    }
                    Spacer()
                    Text(option.pick.bytes.map(Finding.format) ?? "—").monospacedDigit()
                  }.padding(.vertical, 3)
                }.padding(.leading, 20)
              }
            }
            Divider()
          }
        }
        if !docker.isEmpty {
          VStack(alignment: .leading, spacing: 6) {
            HStack {
              Label("Docker проекта", systemImage: "square.3.layers.3d").font(.headline)
              Spacer()
              Button("Проверить с \(AgentClient.name)") { store.prepareAgent(project: project, dockerOnly: true) }
                .disabled(store.busy != nil)
            }
            let volumes = docker.filter { $0.rule == "docker-volume" }
            let shared = docker.filter { (store.index.owners[$0.id]?.count ?? 0) > 1 }
            Text("\(docker.count) связей · томов \(volumes.count) · общих объектов \(shared.count)")
              .foregroundStyle(.secondary)
            if let largest = volumes.max(by: { ($0.bytes ?? 0) < ($1.bytes ?? 0) }) {
              Button {
                inspect(largest)
              } label: {
                Label(largest.title + "  ·  " + largest.size, systemImage: "externaldrive")
              }.buttonStyle(.link)
            }
          }
          Divider()
        }
        if let issue = offer?.issues.first {
          Label(issue, systemImage: "info.circle").font(.callout).foregroundStyle(.secondary)
        }
        HStack {
          Label("Связи и рабочие данные", systemImage: "point.3.connected.trianglepath.dotted")
            .font(.headline)
          Spacer()
          Button("Посмотреть \(linked.count)") { links() }
        }
        if let item = linked.first(where: { $0.hasBackupInventory }) {
          Button {
            inspect(item)
          } label: {
            Label("Разобрать резервные копии · " + item.size, systemImage: "doc.on.doc")
          }.buttonStyle(.link)
        }
        Divider()
        VStack(alignment: .leading, spacing: 5) {
          HStack {
            Label("Проект целиком", systemImage: "folder").font(.headline)
            Spacer()
            if let chosen = store.picks["project/" + project.id] {
              Button("Снять выбор папки") { store.toggle(chosen) }.disabled(store.busy != nil)
            } else {
              Button("Проверить и выбрать") { store.checkRoot(project) }.disabled(
                store.busy != nil || store.projectHasHold(project))
            }
          }
          Text(
            store.projectHasHold(project)
              ? "Есть сохранённая пометка владельца."
              : store.rootPreviews[project.id]?.reason
                ?? "Проверить возможность переместить основную папку в Корзину."
          )
          .font(.callout).foregroundStyle(.secondary)
        }
      }.padding(.horizontal, 24).padding(.vertical, 10).padding(.bottom, 20).frame(
        maxWidth: 1040, alignment: .leading)
    }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .task(id: "\(project.id)/\(store.report?.scanId ?? "")/\(store.days)") {
        error = nil
        do { _ = try await store.loadOffer(project) } catch is CancellationError {} catch {
          self.error = error.localizedDescription
        }
      }
  }
}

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
      VStack(alignment: .leading, spacing: 12) {
        Text("Ресурсы по проектам").font(.title2.weight(.semibold))
        Text(
          "Откройте проект, чтобы проверить его ресурсы с \(AgentClient.name). Объём справа учитывает только собственные тома проекта."
        ).foregroundStyle(.secondary)
        ForEach(groups, id: \.0.id) { group in
          Button {
            open(group.0)
          } label: {
            HStack(spacing: 12) {
              Image(systemName: "folder").foregroundStyle(Surface.teal)
              VStack(alignment: .leading, spacing: 3) {
                Text(group.0.name).font(.headline)
                Text(group.0.shortPath + " · связей \(group.1.count)").font(.caption)
                  .foregroundStyle(.secondary)
              }
              Spacer()
              Text(Finding.format(group.2)).monospacedDigit()
              Image(systemName: "chevron.right").foregroundStyle(.tertiary)
            }.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 6).contentShape(
              Rectangle())
          }.buttonStyle(.plain)
          Divider()
        }
        if groups.isEmpty {
          Text("Подтверждённых привязок к проектам в отчёте нет.").foregroundStyle(.secondary)
        }
        Label("Общие между проектами · \(shared.count)", systemImage: "person.2").font(.headline)
        Label("Без подтверждённого проекта · \(unowned.count)", systemImage: "link.badge.plus")
          .font(.headline)
        Text("Эти объекты доступны в техническом составе.").font(.callout).foregroundStyle(
          .secondary)
      }.padding(.horizontal, 24).padding(.vertical, 12)
    }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
}
