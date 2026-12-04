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
      HStack {
        TextField("Найти проект или файл", text: $query).textFieldStyle(.roundedBorder)
        OrderPicker(order: $order)
        Picker("Пометка", selection: $filter) {
          Text("Все записи").tag(Optional<OwnerMark>.none)
          ForEach(OwnerMark.allCases) { mark in Text(mark.label).tag(Optional(mark)) }
        }.labelsHidden().fixedSize()
      }.padding(.horizontal, 18).padding(.vertical, 8)
      Divider()
      if entries.isEmpty {
        ContentUnavailableView(
          "Пока нет записей", systemImage: "tag",
          description: Text(
            filter == nil && query.isEmpty
              ? "Задайте \(AgentClient.name) вопрос в карточке находки или поставьте свою пометку."
              : "Попробуйте другую пометку или строку поиска.")
        )
        .frame(maxWidth: .infinity, maxHeight: .infinity)
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(entries) { entry in
              if let item = store.index.items[entry.target.finding] {
                HStack(spacing: 9) {
                  Image(systemName: entry.mark?.icon ?? "text.bubble").foregroundStyle(
                    entry.mark?.tint ?? Surface.teal)
                  Button {
                    open(entry, item)
                  } label: {
                    VStack(alignment: .leading, spacing: 4) {
                      Text(entry.target.relative ?? item.title).lineLimit(2).truncationMode(.middle)
                      Text(
                        [
                          store.index.owners[item.id]?.first?.name ?? item.group.label,
                          entry.mark?.label ?? "Диалог с \(AgentClient.name)",
                        ].joined(separator: " · ")
                      )
                      .font(.caption).foregroundStyle(.secondary)
                    }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                  }.buttonStyle(.plain)
                  MarkMenu(store: store, target: entry.target, compact: true)
                  Text(Assessment.date(date(entry))).font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                }.padding(.horizontal, 12).padding(.vertical, 10)
                Divider()
              }
            }
          }.padding(.horizontal, 8)
        }.frame(maxHeight: .infinity)
      }
    }
  }
}
