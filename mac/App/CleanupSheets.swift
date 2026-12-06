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
    SheetFrame(
      title: "Проверить выбор",
      note:
        "Файлы можно вернуть из Корзины. Docker удаляет выбранные объекты сразу. Git удаляет рабочую копию и сохраняет ветку."
    ) {
      VStack(alignment: .leading, spacing: 0) {
        Text(
          "\(store.picks.count) \(numberWord(store.picks.count,"объект","объекта","объектов")) · \(store.selectedSize)"
        )
        .font(Theme.sounding(13)).padding(.horizontal, Theme.Fathom.five).padding(
          .vertical, Theme.Fathom.three)
        Seam()
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(store.selected) { pick in
              HStack(spacing: Theme.Fathom.three) {
                VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                  Text(pick.name).font(Theme.strong).lineLimit(1).truncationMode(.middle)
                  Text(pick.detail).font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
                    .truncationMode(.middle)
                  Text(pick.effect).font(Theme.note).foregroundStyle(
                    pick.method == .trash ? Theme.spray : Theme.amber)
                }
                Spacer()
                Text(pick.bytes.map(Finding.format) ?? "—").font(Theme.sounding(13))
                Button {
                  store.toggle(pick)
                } label: {
                  Image(systemName: "minus.circle")
                }
                .buttonStyle(.icon).help("Убрать из выбора")
                .accessibilityLabel("Убрать из выбора " + pick.name)
              }
              .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
              Seam().padding(.leading, Theme.Fathom.five)
            }
          }
        }
      }
    } actions: {
      Spacer()
      Button("Назад") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
      Button("Очистить выбранное") { store.confirmSelection() }
        .buttonStyle(PillStyle(destructive: store.picks.values.contains { $0.method != .trash }))
        .disabled(store.picks.isEmpty)
    }
    .frame(width: 575, height: 440)
  }
}
struct ReviewSheet: View {
  @ObservedObject var store: Store
  let batch: Annotations
  var body: some View {
    SheetFrame(title: "Предложения агента") {
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(batch.notes, id: \.id) { note in
            VStack(alignment: .leading, spacing: Theme.Fathom.one) {
              Text(store.index.items[note.id]?.title ?? note.id).font(Theme.strong)
              Text(note.text).font(Theme.body).foregroundStyle(Theme.spray)
                .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
              HStack(spacing: Theme.Fathom.three) {
                if let project = store.index.projects.first(where: { $0.id == note.projectId }) {
                  Label(project.name, systemImage: "folder")
                }
                if let id = note.sessionId {
                  Label("Codex · " + String(id.prefix(8)), systemImage: "terminal")
                }
              }
              .font(Theme.note).foregroundStyle(Theme.mist)
            }
            .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
            Seam().padding(.leading, Theme.Fathom.five)
          }
        }
      }
    } actions: {
      Spacer()
      Button("Закрыть") { store.proposals = nil }.buttonStyle(.quiet)
        .keyboardShortcut(.cancelAction)
      Button("Принять пометки") { store.accept(batch) }.buttonStyle(.pill)
    }
    .frame(width: 520, height: 400)
  }
}

/// One line of the cleanup journal with its receipt from the Trash.
struct HistoryRow: View {
  @ObservedObject var store: Store
  let record: CleanupRecord
  private var receipt: String? {
    store.receipt?.moved.first {
      $0.source == record.id || $0.source == record.detail
        || ($0.source as NSString).abbreviatingWithTildeInPath == record.detail
    }?.trash
  }
  var body: some View {
    HStack(spacing: Theme.Fathom.three) {
      VStack(alignment: .leading, spacing: Theme.Fathom.half) {
        Text(record.name).font(Theme.strong).lineLimit(1).truncationMode(.middle)
        Text(record.detail).font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
          .truncationMode(.middle).textSelection(.enabled)
      }
      Spacer(minLength: Theme.Fathom.two)
      Text(record.effect + (record.executor.map { " · " + $0 } ?? "")).font(Theme.note)
        .foregroundStyle(Theme.spray).lineLimit(1)
      if let receipt {
        Button("Показать в Корзине") { reveal(receipt) }.buttonStyle(.inline).font(Theme.note)
      }
    }
    .frame(minHeight: Theme.Size.row)
  }
}
struct HistorySheet: View {
  @ObservedObject var store: Store
  @Environment(\.dismiss) private var dismiss
  var body: some View {
    SheetFrame(title: "Последняя очистка") {
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach(store.history, id: \.id) { record in
            HistoryRow(store: store, record: record).padding(.horizontal, Theme.Fathom.five)
            Seam().padding(.leading, Theme.Fathom.five)
          }
        }
      }
    } actions: {
      Spacer()
      Button("Закрыть") { dismiss() }.buttonStyle(.quiet).keyboardShortcut(.defaultAction)
    }
    .frame(width: 560, height: 380)
  }
}
