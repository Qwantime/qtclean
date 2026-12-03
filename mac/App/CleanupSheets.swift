import SwiftUI

struct AgePicker: View {
  @Binding var days: Int
  var body: some View {
    Picker("Старше", selection: $days) {
      ForEach([1, 3, 7, 30, 90], id: \.self) { Text("\($0) дн.").tag($0) }
    }.fixedSize()
  }
}
struct CacheSheet: View {
  @ObservedObject var store: Store
  let listing: CacheListing
  @State private var search = ""
  @State private var onlyAvailable = false
  @Environment(\.dismiss) private var dismiss
  var body: some View {
    VStack(alignment: .leading, spacing: 11) {
      Label(listing.item.title, systemImage: listing.item.group.icon).font(
        .title2.weight(.semibold))
      Text(listing.item.shortPath ?? "").font(.system(.caption, design: .monospaced)).lineLimit(2)
        .truncationMode(.middle).textSelection(.enabled)
      HStack {
        AgePicker(
          days: Binding(
            get: { listing.days },
            set: { v in
              store.days = v
              store.preview(listing.item)
            }))
        Spacer()
        Text(
          "\(listing.entries.count) \(numberWord(listing.entries.count,"объект","объекта","объектов"))"
        ).foregroundStyle(.secondary)
      }.disabled(store.busy != nil)
      if listing.item.cleanup == "dependency" {
        Text(
          "Пакеты с локальным архивом можно выбрать по одному. QtClean сверит файлы с package-lock.json. После перемещения может понадобиться npm ci."
        ).font(.callout).foregroundStyle(.secondary)
      }
      if listing.entries.isEmpty {
        ContentUnavailableView(
          "Подходящих файлов нет", systemImage: "tray",
          description: Text("Измените минимальный возраст или выберите другую находку."))
      } else {
        HStack {
          TextField("Поиск по пути", text: $search).textFieldStyle(.roundedBorder)
          if listing.item.cleanup == "dependency" {
            Toggle(
              "Доступные · " + String(listing.entries.filter { $0.reason == nil }.count),
              isOn: $onlyAvailable
            ).toggleStyle(.checkbox)
          }
        }
        List(
          listing.entries.filter {
            (!onlyAvailable || $0.reason == nil)
              && (search.isEmpty || $0.path.localizedCaseInsensitiveContains(search))
          }
        ) { e in
          if let pick = Pick(listing.item, entry: e, days: listing.days) {
            Toggle(
              isOn: Binding(get: { store.picks[pick.id] != nil }, set: { _ in store.toggle(pick) })
            ) {
              HStack {
                VStack(alignment: .leading, spacing: 3) {
                  Text(pick.name).lineLimit(1).truncationMode(.middle)
                  Text(String(e.path.dropFirst((listing.item.path ?? "").count + 1))).font(.caption)
                    .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                }
                Spacer()
                Text(Finding.format(e.bytes)).font(.callout.monospacedDigit())
              }.frame(maxWidth: .infinity, alignment: .leading)
            }.toggleStyle(.checkbox).help(pick.detail).disabled(
              store.busy != nil || store.finished.contains(pick.id))
          } else {
            HStack(spacing: 9) {
              Image(systemName: "lock").foregroundStyle(.secondary)
              VStack(alignment: .leading, spacing: 3) {
                Text(e.title ?? (e.path as NSString).lastPathComponent).lineLimit(1)
                Text(e.reason ?? "Для просмотра").font(.caption).foregroundStyle(.secondary)
              }
              Spacer()
              Text(Finding.format(e.bytes)).font(.callout.monospacedDigit())
            }.padding(.vertical, 2)
          }
        }.listStyle(.inset)
      }
      HStack {
        if store.busy != nil { ProgressView().controlSize(.small) }
        Text("В общем выборе · \(store.picks.count) · \(store.selectedSize)").foregroundStyle(
          .secondary)
        Spacer()
        Button("Готово") { dismiss() }.keyboardShortcut(.defaultAction)
      }
    }.padding(20).frame(width: 570, height: 420)
  }
}
struct QueueSheet: View {
  @ObservedObject var store: Store
  @Environment(\.dismiss) private var dismiss
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Проверить выбор").font(.title2.weight(.semibold))
      Text(
        "\(store.picks.count) \(numberWord(store.picks.count,"объект","объекта","объектов")) · \(store.selectedSize)"
      ).font(.headline.monospacedDigit())
      Text(
        "Файлы можно вернуть из Корзины. Docker удаляет выбранные объекты сразу. Git удаляет рабочую копию и сохраняет ветку."
      ).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
      List(store.selected) { pick in
        HStack {
          VStack(alignment: .leading, spacing: 3) {
            Text(pick.name).lineLimit(1).truncationMode(.middle).fontWeight(.medium)
            Text(pick.detail).lineLimit(1).truncationMode(.middle).font(.caption).foregroundStyle(
              .secondary)
            Text(pick.effect).font(.caption).foregroundStyle(.secondary)
          }
          Spacer()
          Text(pick.bytes.map(Finding.format) ?? "—").font(.callout.monospacedDigit())
          Button {
            store.toggle(pick)
          } label: {
            Image(systemName: "minus.circle")
          }.buttonStyle(.plain).help("Убрать из выбора")
        }.padding(.vertical, 3)
      }.listStyle(.inset)
      HStack {
        Spacer()
        Button("Назад") { dismiss() }.keyboardShortcut(.cancelAction)
        Button("Очистить выбранное", role: .destructive) { store.applySelection() }.disabled(
          store.picks.isEmpty)
      }
    }.padding(20).frame(width: 575, height: 420)
  }
}
struct ReviewSheet: View {
  @ObservedObject var store: Store
  let batch: Annotations
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Предложения агента").font(.title2.weight(.semibold))
      List(batch.notes, id: \.id) { n in
        VStack(alignment: .leading, spacing: 3) {
          Text(store.index.items[n.id]?.title ?? n.id).font(.headline)
          Text(n.text).textSelection(.enabled)
          if let p = store.index.projects.first(where: { $0.id == n.projectId }) {
            Label(p.name, systemImage: "folder").font(.caption)
          }
          if let id = n.sessionId {
            Label("Codex · " + String(id.prefix(8)), systemImage: "terminal").font(.caption)
          }
        }.padding(.vertical, 4)
      }
      HStack {
        Spacer()
        Button("Закрыть") { store.proposals = nil }
        Button("Принять пометки") { store.accept(batch) }
      }
    }.padding(20).frame(width: 520, height: 380)
  }
}
