import SwiftUI

/// The first next step: tool caches that rebuild themselves, checked by default, and one
/// button that sends the checked ones to the Trash through the usual selection.
struct QuickClean: View {
  @ObservedObject var store: Store
  let wide: Bool
  /// Caches the owner unchecked. Everything else the engine allows goes.
  @State private var skipped: Set<String> = []
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let candidates = store.quickCandidates
    let chosen = candidates.compactMap(store.quickPick).filter { !skipped.contains($0.id) }
    let total = chosen.compactMap(\.bytes).reduce(0, +)
    if !candidates.isEmpty {
      VStack(alignment: .leading, spacing: Theme.Fathom.three) {
        HStack(spacing: Theme.Fathom.three) {
          Tile(icon: "sparkles", tint: Theme.shell, size: 36)
          VStack(alignment: .leading, spacing: Theme.Fathom.half) {
            Text("Быстрая очистка").font(Theme.lead)
            Text("Кэши инструментов. Они скачаются или соберутся заново, когда понадобятся.")
              .font(Theme.note).foregroundStyle(Theme.spray).lineLimit(2)
          }
          Spacer(minLength: Theme.Fathom.two)
          InventoryControl(
            kind: .confirmation(destructive: false),
            title: chosen.isEmpty ? "Освободить" : "Освободить " + Finding.format(total),
            identifier: "quick-clean", enabled: store.busy == nil && !chosen.isEmpty
          ) { store.freeNow(chosen) }
          .fixedSize()
        }
        Seam()
        LazyVGrid(
          columns: Array(
            repeating: GridItem(.flexible(), spacing: Theme.Fathom.six), count: wide ? 2 : 1),
          alignment: .leading, spacing: 0
        ) {
          ForEach(candidates) { item in
            row(item).transition(reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.97)))
          }
        }
        .animation(reduce ? nil : Theme.Motion.ebb, value: candidates.map(\.id))
      }
      .padding(Theme.Fathom.three)
      .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
      .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
    }
  }
  private func row(_ item: Finding) -> some View {
    let path = item.path ?? ""
    let pick = store.quickPick(item)
    let option = store.ownerOptions[path]
    return HStack(spacing: Theme.Fathom.two) {
      if let pick {
        InventoryControl(
          kind: .checkbox(!skipped.contains(pick.id)), title: "Убрать " + item.title,
          identifier: "quick-" + pick.id, enabled: store.busy == nil
        ) { skipped.formSymmetricDifference([pick.id]) }
        .fixedSize()
      } else {
        Image(systemName: option == nil ? "circle.dotted" : "lock").font(.system(size: 11))
          .foregroundStyle(Theme.murk).frame(width: 18)
      }
      VStack(alignment: .leading, spacing: 1) {
        Text(item.title).font(Theme.body).lineLimit(1)
          .foregroundStyle(pick == nil ? Theme.spray : Theme.foam)
        Text(pick == nil ? option?.reason ?? "Проверяем…" : item.shortPath ?? "")
          .font(Theme.note).foregroundStyle(Theme.spray).lineLimit(1)
          .truncationMode(pick == nil ? .tail : .middle)
      }
      Spacer(minLength: Theme.Fathom.two)
      Text(item.size).font(Theme.sounding(13, .medium))
        .foregroundStyle(pick == nil ? Theme.spray : Theme.foam)
    }
    .frame(height: 38)
    .help(pick == nil ? option?.reason ?? "Проверяем варианты…" : path)
  }
}
