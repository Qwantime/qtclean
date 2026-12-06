import SwiftUI

struct MarkedDesk: View {
  @ObservedObject var store: Store
  let open: (ReviewEntry, Finding) -> Void
  @State private var filter: OwnerMark?
  @State private var query = ""
  @AppStorage("review-order") private var order: InventoryOrder = .newest
  private func date(_ entry: ReviewEntry) -> Double? {
    (entry.changedAt ?? entry.turns.last?.date)?.timeIntervalSince1970
  }
  private func size(_ entry: ReviewEntry) -> Int64? {
    if let relative = entry.target.relative {
      return store.backupInventories[entry.target.finding]?.files.first {
        $0.relative == relative && $0.fingerprint == entry.target.fingerprint
      }?.bytes
    }
    return store.index.items[entry.target.finding]?.bytes
  }
  private var entries: [ReviewEntry] {
    store.notebook.entries.values.filter { e in
      guard let item = store.index.items[e.target.finding] else { return false }
      let text = [item.title, e.target.relative ?? "", item.shortPath ?? "", e.mark?.label ?? ""]
      return (filter == nil || e.mark == filter)
        && (query.isEmpty || text.contains { $0.localizedCaseInsensitiveContains(query) })
    }.sorted { a, b in
      order.before(date(a), date(b), size(a), size(b), a.id, b.id)
    }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        SearchInset(hint: "Найти проект или файл", text: $query)
        OrderPicker(order: $order)
        Menu {
          Button("Все записи") { filter = nil }
          ForEach(OwnerMark.allCases) { mark in Button(mark.label) { filter = mark } }
        } label: {
          Text(filter?.label ?? "Все записи")
        }
        .quietMenu().accessibilityLabel("Пометка")
      }.padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
      Seam()
      if entries.isEmpty {
        EmptyNote(
          title: "Пока нет записей",
          text: filter == nil && query.isEmpty
            ? "Задайте \(AgentClient.name) вопрос в карточке находки или поставьте свою пометку."
            : "Попробуйте другую пометку или строку поиска.", icon: "tag")
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(entries) { entry in
              if let item = store.index.items[entry.target.finding] {
                HStack(spacing: Theme.Fathom.three) {
                  Tile(
                    icon: entry.mark?.icon ?? "text.bubble",
                    tint: entry.mark?.tint ?? Theme.current)
                  Button {
                    open(entry, item)
                  } label: {
                    VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                      Text(entry.target.relative ?? item.title).font(Theme.strong).lineLimit(2)
                        .truncationMode(.middle)
                      Text(
                        [
                          store.index.owners[item.id]?.first?.name ?? item.group.label,
                          entry.mark?.label ?? "Диалог с \(AgentClient.name)",
                        ].joined(separator: " · ")
                      )
                      .font(Theme.note).foregroundStyle(Theme.mist)
                    }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                  }.buttonStyle(.plain)
                  Text(Assessment.date(date(entry))).font(Theme.note).monospacedDigit()
                    .foregroundStyle(Theme.mist)
                  MarkMenu(store: store, target: entry.target, compact: true)
                }
                .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
                .rowGround()
                Seam().padding(.leading, 46)
              }
            }
          }.padding(.horizontal, Theme.Fathom.three)
        }.frame(maxHeight: .infinity)
      }
    }
  }
}
