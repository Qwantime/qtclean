import SwiftUI

/// The bottom of every page: the selection and its confirmation, or the running cleanup.
struct StatusDeck: View {
  @ObservedObject var store: Store
  @State private var showWarnings = false
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Divider()
      if let message = store.message, store.progress == nil {
        HStack {
          Text(message).font(.caption).foregroundStyle(.secondary)
          Spacer()
          Button {
            store.message = nil
          } label: {
            Image(systemName: "xmark")
          }.buttonStyle(.plain)
        }.padding(.horizontal, 16).padding(.top, 6)
      }
      if let p = store.progress {
        VStack(alignment: .leading, spacing: 6) {
          HStack {
            Text("Очистка · \(p.done) из \(p.total)").font(.headline)
            Spacer()
            Button(store.stopping ? "Останавливаем…" : "Остановить после объекта") {
              store.stopping = true
            }.disabled(store.stopping)
          }
          ProgressView(value: Double(p.done), total: Double(p.total)).tint(Surface.teal).animation(
            reduceMotion ? nil : .easeInOut(duration: 0.2), value: p.done)
          HStack {
            ProgressView().controlSize(.small)
            Text(p.name).font(.caption).lineLimit(1).truncationMode(.middle)
          }
        }.padding(14).transition(.opacity.combined(with: .move(edge: .bottom)))
      } else {
        HStack(spacing: 9) {
          Image(systemName: store.picks.isEmpty ? "checklist" : "checkmark.circle.fill").font(
            .title2
          )
          .foregroundStyle(store.picks.isEmpty ? Color.secondary : Surface.teal)
          VStack(alignment: .leading, spacing: 3) {
            Text(
              store.picks.isEmpty
                ? "Ничего не выбрано" : "Выбрано \(store.picks.count) · \(store.selectedSize)"
            )
            .font(.headline.monospacedDigit()).contentTransition(.numericText())
            if !store.picks.isEmpty {
              Text(store.selectionEffects).font(.caption).foregroundStyle(.secondary).transition(
                .opacity.combined(with: .offset(y: 4)))
            }
          }
          Spacer()
          if !store.picks.isEmpty {
            Button {
              store.prepareAgent()
            } label: {
              Label("Очистить с \(AgentClient.name)…", systemImage: "text.bubble")
            }
            .disabled(store.busy != nil)
            Button {
              store.reviewing = true
            } label: {
              Image(systemName: "list.bullet.rectangle")
            }
            .buttonStyle(.plain).help("Посмотреть выбранные объекты").accessibilityLabel(
              "Посмотреть выбор")
          }
          if let warnings = store.report?.warnings, !warnings.isEmpty {
            Button {
              showWarnings.toggle()
            } label: {
              Image(systemName: "info.circle")
            }.buttonStyle(.plain).help("Область и ограничения проверки")
              .popover(isPresented: $showWarnings) {
                VStack(alignment: .leading, spacing: 8) {
                  ForEach(warnings, id: \.self) { Text($0).font(.callout) }
                }.padding().frame(width: 320)
              }
          }
          InventoryControl(
            kind: .confirmation(destructive: store.picks.values.contains { $0.method != .trash }),
            title: store.picks.isEmpty ? "Очистить выбранное" : store.confirmationTitle,
            identifier: "confirm-selection", enabled: store.busy == nil && !store.picks.isEmpty,
            action: store.confirmSelection
          )
          .fixedSize()
        }.padding(.horizontal, 20).frame(height: 63).animation(
          reduceMotion ? nil : .smooth(duration: 0.23), value: store.picks.isEmpty)

      }
    }.background(.regularMaterial).clipped()
      .animation(reduceMotion ? nil : .smooth(duration: 0.28), value: store.progress != nil)
  }
}
