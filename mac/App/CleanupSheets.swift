import SwiftUI

struct AgePicker: View {
  @Binding var days: Int
  var body: some View {
    Picker("Старше", selection: $days) {
      ForEach([1, 3, 7, 30, 90], id: \.self) { Text("\($0) дн.").tag($0) }
    }.fixedSize()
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
        Button("Очистить выбранное", role: .destructive) { store.confirmSelection() }.disabled(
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
