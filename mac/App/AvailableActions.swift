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
          VStack(spacing: 9) {
            Image(systemName: "checkmark.shield").font(.title2).foregroundStyle(Surface.teal)
            Text(query.isEmpty ? "Доступных действий нет" : "Совпадений нет").font(.headline)
            Text(
              result.issues.first
                ?? (query.isEmpty
                  ? "По выбранным правилам ядро не подтвердило ни одного объекта для очистки."
                  : "Попробуйте другое имя или путь.")
            )
            .font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
            Button("Показать все связи", action: showAll).buttonStyle(.link)
          }.padding(12).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
          ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
              Text(
                "\(rows.count) \(numberWord(rows.count,"объект","объекта","объектов")) · \(Finding.format(rows.compactMap(\.pick.bytes).reduce(0,+)))"
              )
              .font(.caption.weight(.medium)).foregroundStyle(.secondary).padding(.vertical, 7)
              if let issue = result.issues.first {
                Text(issue).font(.caption).foregroundStyle(.secondary)
              }
              ForEach(rows) { action in
                let pick = action.pick
                HStack(spacing: 10) {
                  InventoryControl(
                    kind: .checkbox(store.picks[pick.id] != nil),
                    title: "Выбрать " + pick.name, identifier: "choose-" + pick.id,
                    enabled: store.busy == nil
                  ) { store.toggle(pick) }.fixedSize()
                  Button {
                    store.toggle(pick)
                  } label: {
                    HStack {
                      VStack(alignment: .leading, spacing: 3) {
                        Text(pick.name).font(.body.weight(.medium)).lineLimit(1).truncationMode(
                          .middle)
                        Text(action.reason).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                        Text(
                          [date(action).map { Assessment.date($0) }, pick.detail].compactMap { $0 }
                            .joined(separator: " · ")
                        )
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(
                          .middle)
                      }
                      Spacer()
                      Text(pick.bytes.map(Finding.format) ?? "—").monospacedDigit()
                    }.contentShape(Rectangle())
                  }.buttonStyle(.plain).disabled(store.busy != nil)
                  if let parent = store.index.items[pick.parentID] {
                    Button {
                      inspect(parent)
                    } label: {
                      Image(systemName: "info.circle")
                    }
                    .buttonStyle(.plain).help("Основания и связи")
                  }
                }.padding(.vertical, 8)
                Divider()
              }
            }.padding(.horizontal, 20)
          }
        }
      } else if let failure {
        Text(failure).foregroundStyle(.secondary).padding()
      } else {
        HStack {
          ProgressView().controlSize(.small)
          Text("Проверяем отдельные объекты…")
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
