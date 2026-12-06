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
      VStack(alignment: .leading, spacing: Theme.Fathom.four) {
        summary(fits, total: total)
        ForEach(groups, id: \.key) { group in
          if let item = store.index.items[group.key] { section(item, group.value) }
        }
        if !docker.isEmpty {
          VStack(alignment: .leading, spacing: Theme.Fathom.two) {
            HStack {
              Label("Docker проекта", systemImage: Category.docker.icon).font(Theme.lead)
              Spacer()
              Button("Проверить с \(AgentClient.name)") {
                store.prepareAgent(project: project, dockerOnly: true)
              }
              .buttonStyle(.quiet).disabled(store.busy != nil)
            }
            let volumes = docker.filter { $0.rule == "docker-volume" }
            let shared = docker.filter { (store.index.owners[$0.id]?.count ?? 0) > 1 }
            Text("\(docker.count) связей · томов \(volumes.count) · общих объектов \(shared.count)")
              .font(Theme.body).foregroundStyle(Theme.spray)
            if let largest = volumes.max(by: { ($0.bytes ?? 0) < ($1.bytes ?? 0) }) {
              Button {
                inspect(largest)
              } label: {
                Label(largest.title + "  ·  " + largest.size, systemImage: "externaldrive")
              }.buttonStyle(.inline)
            }
          }
          Seam()
        }
        if let issue = offer?.issues.first {
          Label(issue, systemImage: "info.circle").font(Theme.body).foregroundStyle(Theme.spray)
        }
        HStack {
          Label("Связи и рабочие данные", systemImage: "point.3.connected.trianglepath.dotted")
            .font(Theme.lead)
          Spacer()
          Button("Посмотреть \(linked.count)") { links() }.buttonStyle(.quiet)
        }
        if let item = linked.first(where: { $0.hasBackupInventory }) {
          Button {
            inspect(item)
          } label: {
            Label("Разобрать резервные копии · " + item.size, systemImage: "doc.on.doc")
          }.buttonStyle(.inline)
        }
        Seam()
        VStack(alignment: .leading, spacing: Theme.Fathom.one) {
          HStack {
            Label("Проект целиком", systemImage: "folder").font(Theme.lead)
            Spacer()
            if let chosen = store.picks["project/" + project.id] {
              Button("Снять выбор папки") { store.toggle(chosen) }.buttonStyle(.quiet)
                .disabled(store.busy != nil)
            } else {
              Button("Проверить и выбрать") { store.checkRoot(project) }.buttonStyle(.quiet)
                .disabled(store.busy != nil || store.projectHasHold(project))
            }
          }
          Text(
            store.projectHasHold(project)
              ? "Есть сохранённая пометка владельца."
              : store.rootPreviews[project.id]?.reason
                ?? "Проверить возможность переместить основную папку в Корзину."
          )
          .font(Theme.body).foregroundStyle(Theme.spray)
        }
      }.padding(.horizontal, Theme.Fathom.six).padding(.vertical, Theme.Fathom.four)
        .padding(.bottom, Theme.Fathom.five).frame(maxWidth: 1040, alignment: .leading)
    }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .task(id: "\(project.id)/\(store.report?.scanId ?? "")/\(store.days)") {
        error = nil
        do { _ = try await store.loadOffer(project) } catch is CancellationError {} catch {
          self.error = error.localizedDescription
        }
      }
  }
  /// What the engine suggests for the whole project and the one press that selects it.
  private func summary(_ fits: [Pick], total: Int64) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      HStack {
        SectionLabel("Предложение очистки")
        Spacer()
        Button("Найти ещё с \(AgentClient.name)…") { store.prepareAgent(project: project) }
          .buttonStyle(.quiet).disabled(store.busy != nil)
      }
      if let offer {
        if fits.isEmpty {
          Text("Нет готовых действий").font(Theme.heading)
          Text(
            offer.issues.isEmpty
              ? "Ядро не нашло объектов для точечной очистки по выбранным правилам."
              : "Готовых действий пока нет. Ниже указано, что требует разбора."
          ).font(Theme.body).foregroundStyle(Theme.spray)
        } else {
          Sounding(bytes: total, size: 34, tint: Theme.shell)
          HStack(spacing: Theme.Fathom.three) {
            InventoryControl(
              kind: .proposal(fits.allSatisfy { store.picks[$0.id] != nil }),
              title: fits.allSatisfy { store.picks[$0.id] != nil }
                ? "Снять выбор" : "Выбрать предложение", identifier: "choose-proposal",
              enabled: store.busy == nil
            ) { store.toggleAll(fits) }
            .fixedSize()
            Text("\(fits.count) \(numberWord(fits.count,"объект","объекта","объектов"))")
              .font(Theme.body).foregroundStyle(Theme.spray)
          }
        }
      } else if let error {
        Text(error).font(Theme.body).foregroundStyle(Theme.spray)
      } else {
        HStack {
          ProgressView().controlSize(.small)
          Text("Проверяем сигнатуры и поколения файлов…")
        }.font(Theme.body).foregroundStyle(Theme.spray)
      }
    }.padding(Theme.Fathom.four).frame(maxWidth: .infinity, alignment: .leading)
      .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
      .overlay { RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim) }
  }
  /// The suggestions under one finding: its reason, and each object when unfolded.
  private func section(_ item: Finding, _ options: [OfferItem]) -> some View {
    let open = expanded.contains(item.id)
    return VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack {
        Button {
          withAnimation(reduceMotion ? nil : Theme.Motion.ebb) {
            if !expanded.insert(item.id).inserted { expanded.remove(item.id) }
          }
        } label: {
          HStack(spacing: Theme.Fathom.two) {
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .foregroundStyle(Theme.mist).rotationEffect(.degrees(open ? 90 : 0)).frame(width: 13)
            Text(item.title).font(Theme.strong)
            Text(String(options.count)).font(Theme.sounding(11, .medium))
              .foregroundStyle(Theme.mist)
          }
          .contentShape(Rectangle())
        }.buttonStyle(.plain)
        Spacer()
        Text(Finding.format(options.compactMap(\.pick.bytes).reduce(0, +)))
          .font(Theme.sounding(13))
        Button {
          inspect(item)
        } label: {
          Image(systemName: "info.circle")
        }.buttonStyle(.icon).accessibilityLabel("Разобрать " + item.title)
      }
      if let first = options.first {
        Text(first.reason).font(Theme.body).foregroundStyle(Theme.spray).lineLimit(2)
          .padding(.leading, 21)
      }
      if open {
        HStack {
          Spacer()
          OrderPicker(order: $order)
        }
        ForEach(
          options.sorted {
            order.before(date($0), date($1), $0.pick.bytes, $1.pick.bytes, $0.id, $1.id)
          }
        ) { option in
          HStack(spacing: Theme.Fathom.two) {
            InventoryControl(
              kind: .checkbox(store.picks[option.id] != nil),
              title: "Выбрать " + option.pick.name, identifier: "choose-" + option.id,
              enabled: store.busy == nil
            ) { store.toggle(option.pick) }
            .fixedSize()
            VStack(alignment: .leading, spacing: Theme.Fathom.half) {
              Text(option.pick.name).font(Theme.body).lineLimit(2)
              Text(option.pick.detail).font(Theme.note).foregroundStyle(Theme.mist).lineLimit(1)
                .truncationMode(.middle)
            }
            Spacer()
            Measure(size: option.pick.bytes.map(Finding.format) ?? "—", date: date(option))
          }
          .padding(.horizontal, Theme.Fathom.two).frame(minHeight: 40)
          .rowGround(chosen: store.picks[option.id] != nil)
        }.padding(.leading, Theme.Fathom.three)
      }
      Seam()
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
