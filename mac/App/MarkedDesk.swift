import SwiftUI

struct MarkedDesk: View {
  @ObservedObject var store: Store
  let open: (ReviewEntry, Finding) -> Void
  @State private var filter: OwnerMark?
  @State private var query = ""
  private var entries: [ReviewEntry] {
    store.notebook.entries.values.filter { e in
      guard let item = store.index.items[e.target.finding] else { return false }
      let text = [item.title, e.target.relative ?? "", item.shortPath ?? "", e.mark?.label ?? ""]
      return (filter == nil || e.mark == filter)
        && (query.isEmpty || text.contains { $0.localizedCaseInsensitiveContains(query) })
    }.sorted { a, b in
      let order = { (e: ReviewEntry) in
        (e.target.relative ?? store.index.items[e.target.finding]?.shortPath ?? e.id)
      }
      return order(a).localizedStandardCompare(order(b)) == .orderedAscending
    }
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack {
        TextField("Найти проект или файл", text: $query).textFieldStyle(.roundedBorder)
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
              ? "Задайте Sol вопрос в карточке находки или поставьте свою пометку."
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
                          entry.mark?.label ?? "Диалог с Sol",
                        ].joined(separator: " · ")
                      )
                      .font(.caption).foregroundStyle(.secondary)
                    }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                  }.buttonStyle(.plain)
                  MarkMenu(store: store, target: entry.target, compact: true)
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
