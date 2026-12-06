import SwiftUI

struct CleanupOptionRow: View {
  @ObservedObject var store: Store
  let option: CleanupOption
  var info: (() -> Void)? = nil
  var body: some View {
    let selected = store.picks[option.id] != nil
    HStack(spacing: Theme.Fathom.two) {
      let toggle: () -> Void = {
        if let pick = option.pick, store.canSelect(pick) || selected {
          store.toggle(pick)
        } else {
          info?()
        }
      }
      Group {
        if let pick = option.pick, store.canSelect(pick) || selected {
          InventoryControl(
            kind: .checkbox(selected), title: "Выбрать " + option.name,
            identifier: "choose-" + option.id,
            enabled: store.busy == nil && store.canSelect(pick), action: toggle
          )
          .fixedSize()
        } else {
          Image(systemName: "lock").font(.system(size: 11)).foregroundStyle(Theme.murk)
        }
      }
      .frame(width: 22)
      HStack(spacing: Theme.Fathom.three) {
        Tile(icon: option.parent.group.icon, tint: option.parent.group.tone)
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          HStack(spacing: Theme.Fathom.two) {
            Text(option.name).font(Theme.strong).lineLimit(1).truncationMode(.middle)
            if let note = option.assessment(in: store) { StatusLabel(assessment: note) }
          }
          if let note = option.assessment(in: store) {
            Text(note.reason).font(Theme.note).foregroundStyle(Theme.spray).lineLimit(1)
              .help(note.reason)
          }
          Text(option.location).font(Theme.note).lineLimit(1).truncationMode(.middle)
            .foregroundStyle(selected ? Theme.spray : Theme.mist)
        }
        Spacer(minLength: 10)
        Measure(
          size: option.bytes.map(Finding.format) ?? "—", date: option.assessment(in: store)?.at)
        Color.clear.frame(width: 10, height: 1)
      }
      .padding(.vertical, Theme.Fathom.two).contentShape(Rectangle())
      .onTapGesture { if store.busy == nil { toggle() } }
      .help(option.entry?.reason ?? option.pick?.effect ?? option.location)
      if let info {
        Button(action: info) { Image(systemName: "info.circle") }
          .buttonStyle(.icon).help("Основания и связи")
          .accessibilityLabel("Сведения о " + option.name)
      }
    }
    .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
    .rowGround(chosen: selected)
  }
}

/// Ancillary views can unfold every entry, including packages for which proof is unavailable.
struct InlineFolder: View {
  @ObservedObject var store: Store
  let listing: CacheListing
  let inspect: () -> Void
  @State var expanded = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        if let path = listing.item.path {
          OwnerControl(
            store: store, parent: listing.item, path: path, name: listing.item.title,
            bytes: listing.item.bytes)
        }
        Button {
          withAnimation(reduce ? nil : Theme.Motion.ebb) { expanded.toggle() }
        } label: {
          HStack(spacing: Theme.Fathom.three) {
            Tile(icon: listing.item.group.icon, tint: listing.item.group.tone)
            VStack(alignment: .leading, spacing: Theme.Fathom.half) {
              Text(listing.item.title).font(Theme.strong).lineLimit(1)
              Text(listing.item.shortPath ?? "").lineLimit(1).truncationMode(.middle)
                .font(Theme.note).foregroundStyle(Theme.mist)
            }
            Spacer()
            Text("\(listing.entries.count)").font(Theme.sounding(11, .medium))
              .foregroundStyle(Theme.mist)
            Measure(size: listing.item.size)
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .foregroundStyle(Theme.murk).rotationEffect(.degrees(expanded ? 90 : 0))
              .frame(width: 10)
          }
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        Button(action: inspect) { Image(systemName: "info.circle") }.buttonStyle(.icon)
          .help("Основания и связи").accessibilityLabel("Сведения о " + listing.item.title)
      }
      .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row).rowGround()
      if expanded {
        ForEach(listing.entries) { entry in
          if let row = CleanupOption(entry: entry, list: listing, project: nil) {
            CleanupOptionRow(store: store, option: row)
          } else {
            HStack(spacing: Theme.Fathom.two) {
              Image(systemName: "lock").font(.system(size: 11)).foregroundStyle(Theme.murk)
                .frame(width: 22)
              VStack(alignment: .leading, spacing: Theme.Fathom.half) {
                Text(entry.title ?? URL(fileURLWithPath: entry.path).lastPathComponent)
                  .font(Theme.body).lineLimit(1)
                Text(entry.reason ?? "").font(Theme.note).foregroundStyle(Theme.mist)
                  .lineLimit(1)
              }
              Spacer()
              Text(Finding.format(entry.bytes)).font(Theme.sounding(13, .medium))
                .foregroundStyle(Theme.spray)
            }
            .padding(.horizontal, Theme.Fathom.two).frame(minHeight: 36)
          }
        }
        .padding(.leading, Theme.Fathom.five).transition(.opacity)
      }
    }
  }
}

struct InspectableFolder: View {
  @ObservedObject var store: Store
  let item: Finding
  let inspect: () -> Void
  @State private var open = false
  @State private var listing: CacheListing?
  @State private var issue: String?
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    if let listing {
      InlineFolder(store: store, listing: listing, inspect: inspect, expanded: true)
    } else {
      HStack(spacing: Theme.Fathom.two) {
        if let path = item.path {
          OwnerControl(
            store: store, parent: item, path: path, name: item.title, bytes: item.bytes)
        }
        Button {
          withAnimation(reduce ? nil : Theme.Motion.ebb) {
            open = true
            issue = nil
          }
        } label: {
          HStack(spacing: Theme.Fathom.three) {
            Tile(icon: item.group.icon, tint: item.group.tone)
            VStack(alignment: .leading, spacing: Theme.Fathom.half) {
              Text(item.title).font(Theme.strong).lineLimit(1)
              Text(issue ?? item.shortPath ?? "").font(Theme.note)
                .foregroundStyle(issue == nil ? Theme.mist : Theme.amber)
                .lineLimit(1).truncationMode(.middle)
            }
            Spacer()
            Measure(size: item.size, date: store.assessment(item)?.at)
            if open && issue == nil {
              ProgressView().controlSize(.mini).frame(width: 10)
            } else {
              Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                .foregroundStyle(Theme.murk).frame(width: 10)
            }
          }
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        Button(action: inspect) { Image(systemName: "info.circle") }.buttonStyle(.icon)
          .help("Основания и связи").accessibilityLabel("Сведения о " + item.title)
      }
      .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row).rowGround()
      .task(id: open) {
        guard open else { return }
        do {
          let loaded = try await store.choices(for: item, days: store.days)
          try Task.checkCancellation()
          withAnimation(reduce ? nil : Theme.Motion.ebb) { listing = loaded }
        } catch {
          if !Task.isCancelled {
            issue = error.localizedDescription
            open = false
          }
        }
      }
    }
  }
}
