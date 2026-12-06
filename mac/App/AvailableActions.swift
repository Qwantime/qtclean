import SwiftUI

struct AvailableActions: View {
  @ObservedObject var store: Store
  let project: Project?
  let parents: [Finding]
  let query: String
  let order: InventoryOrder
  let inspect: (Finding) -> Void
  let showAll: () -> Void
  @State private var result: ProjectOffer?
  @State private var failure: String?

  private func date(_ action: OfferItem) -> Double? {
    switch action.pick.source {
    case .file(_, _, _, let entry): return entry.assessment?.at
    case .duplicate(_, let relative, _):
      return store.backupInventories[action.pick.parentID]?.files.first { $0.relative == relative }?
        .modified
    default: return store.index.items[action.pick.parentID].flatMap { store.assessment($0)?.at }
    }
  }
  private var visible: [OfferItem] {
    let ids = Set(parents.map(\.id))
    return (result?.items ?? []).filter { action in
      ids.contains(action.pick.parentID) && store.canSelect(action.pick)
        && (query.isEmpty
          || [
            action.pick.name, action.pick.detail, action.reason,
            store.index.items[action.pick.parentID]?.title ?? "",
          ].contains { $0.localizedCaseInsensitiveContains(query) })
    }.sorted { order.before(date($0), date($1), $0.pick.bytes, $1.pick.bytes, $0.id, $1.id) }
  }

  var body: some View {
    Group {
      if let result {
        let rows = visible
        if rows.isEmpty {
          VStack(spacing: Theme.Fathom.two) {
            Image(systemName: "checkmark.shield").font(.system(size: 26, weight: .light))
              .foregroundStyle(Theme.kelp)
            Text(query.isEmpty ? "Доступных действий нет" : "Совпадений нет").font(Theme.lead)
            Text(
              result.issues.first
                ?? (query.isEmpty
                  ? "По выбранным правилам ядро не подтвердило ни одного объекта для очистки."
                  : "Попробуйте другое имя или путь.")
            )
            .font(Theme.body).foregroundStyle(Theme.mist).multilineTextAlignment(.center)
            Button("Показать все связи", action: showAll).buttonStyle(.inline)
          }.padding(Theme.Fathom.three).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
          ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
              SectionLabel(
                "\(rows.count) \(numberWord(rows.count,"объект","объекта","объектов")) · \(Finding.format(rows.compactMap(\.pick.bytes).reduce(0,+)))"
              )
              .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.two)
              if let issue = result.issues.first {
                Text(issue).font(Theme.note).foregroundStyle(Theme.amber)
                  .padding(.horizontal, Theme.Fathom.two).padding(.bottom, Theme.Fathom.one)
              }
              ForEach(rows) { action in
                let pick = action.pick
                let chosen = store.picks[pick.id] != nil
                HStack(spacing: Theme.Fathom.three) {
                  InventoryControl(
                    kind: .checkbox(chosen),
                    title: "Выбрать " + pick.name, identifier: "choose-" + pick.id,
                    enabled: store.busy == nil
                  ) { store.toggle(pick) }.fixedSize().frame(width: 22)
                  Button {
                    store.toggle(pick)
                  } label: {
                    HStack {
                      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                        Text(pick.name).font(Theme.strong).lineLimit(1).truncationMode(.middle)
                        Text(action.reason).font(Theme.note).foregroundStyle(Theme.spray)
                          .lineLimit(1)
                        Text(pick.detail).font(Theme.note).lineLimit(1).truncationMode(.middle)
                          .foregroundStyle(chosen ? Theme.spray : Theme.mist)
                      }
                      Spacer()
                      Measure(size: pick.bytes.map(Finding.format) ?? "—", date: date(action))
                    }.contentShape(Rectangle())
                  }.buttonStyle(.plain).disabled(store.busy != nil)
                  if let parent = store.index.items[pick.parentID] {
                    Button {
                      inspect(parent)
                    } label: {
                      Image(systemName: "info.circle")
                    }
                    .buttonStyle(.icon).help("Основания и связи")
                    .accessibilityLabel("Сведения о " + parent.title)
                  }
                }
                .padding(.horizontal, Theme.Fathom.two).padding(.vertical, Theme.Fathom.two)
                .frame(minHeight: Theme.Size.row).rowGround(chosen: chosen)
                Seam().padding(.leading, 40)
              }
            }.padding(.horizontal, Theme.Fathom.three)
          }
        }
      } else if let failure {
        Text(failure).font(Theme.body).foregroundStyle(Theme.spray).padding()
      } else {
        HStack {
          ProgressView().controlSize(.small)
          Text("Проверяем отдельные объекты…").font(Theme.body).foregroundStyle(Theme.spray)
        }.padding()
      }
    }.frame(maxWidth: .infinity, maxHeight: .infinity)
      .task(
        id: Scope(
          scan: store.report?.scanId, days: store.days, project: project?.id,
          ids: project == nil ? parents.map(\.id).sorted() : [])
      ) {
        result = nil
        failure = nil
        guard let scan = store.report?.scanId else { return }
        do {
          let value: ProjectOffer
          if let project {
            value = try await store.loadOffer(project)
          } else {
            value = try await store.resolveOffer(parents, scan: scan, threshold: store.days)
          }
          try Task.checkCancellation()
          result = value
        } catch is CancellationError {} catch { failure = error.localizedDescription }
      }
  }
  private struct Scope: Equatable {
    let scan: String?
    let days: Int
    let project: String?
    let ids: [String]
  }
}
