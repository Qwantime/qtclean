import SwiftUI

/// The leading control of an object the owner decides about: a checkbox, a lock that can be
/// lifted on purpose, or a mark that carries the engine's reason.
struct OwnerControl: View {
  @ObservedObject var store: Store
  let parent: Finding
  let path, name: String
  let bytes: Int64?
  @State private var asking = false
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let option = store.ownerOptions[path]
    let pick = option.flatMap {
      Pick(parent: parent, path: path, name: name, bytes: bytes, option: $0)
    }
    let selected = store.picks[path] != nil
    Group {
      if let pick, selected || store.canSelect(pick) {
        InventoryControl(
          kind: .checkbox(selected), title: "Выбрать " + name, identifier: "choose-" + path,
          enabled: store.busy == nil
        ) {
          withAnimation(reduce ? nil : .snappy(duration: 0.22)) { store.toggle(pick) }
        }
        .fixedSize()
      } else if let option, option.locked, option.token == nil {
        Button {
          asking = true
        } label: {
          Image(systemName: "lock.fill").font(.system(size: 12))
        }
        .buttonStyle(.plain).foregroundStyle(.secondary).disabled(store.busy != nil)
        .help("Защищённые данные. Нажмите, чтобы снять замок с этого объекта.")
        .accessibilityLabel("Снять замок с " + name)
        .popover(isPresented: $asking, arrowEdge: .bottom) { unlockPrompt(option) }
      } else {
        Image(systemName: option == nil ? "circle.dotted" : "minus.circle")
          .font(.system(size: 12)).foregroundStyle(.tertiary)
          .help(
            option == nil
              ? "Проверяем варианты…"
              : option?.reason ?? "Объект удержан вашей пометкой или связан с несколькими проектами.")
      }
    }
    .frame(width: 22)
  }

  private func unlockPrompt(_ option: OwnerOption) -> some View {
    VStack(alignment: .leading, spacing: 10) {
      Label("Снять замок с «\(name)»?", systemImage: "lock.open").font(.headline)
      Text(
        "Здесь лежат данные, которые приложение бережёт: копии, базы или материалы восстановления. После снятия замка объект можно выбрать и отправить в Корзину. Замок снимается только с него."
      )
      .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
      ForEach(option.cautions, id: \.self) { note in
        Label(note, systemImage: "exclamationmark.triangle").font(.caption)
          .foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
      }
      HStack {
        Spacer()
        Button("Оставить под замком") { asking = false }.keyboardShortcut(.cancelAction)
        Button("Снять замок") {
          asking = false
          store.unlock(path)
        }
      }
    }
    .padding(16).frame(width: 340)
  }
}

/// Cautions never block the move. They sit next to the name so the owner reads them first.
private struct CautionMark: View {
  let option: OwnerOption?
  var body: some View {
    if let option, option.token != nil, option.locked {
      Label("Замок снят", systemImage: "lock.open").labelStyle(.iconOnly).font(.caption2)
        .foregroundStyle(.orange).help("Замок снят вами для этого объекта.")
    }
    if let notes = option?.cautions, !notes.isEmpty {
      Image(systemName: "exclamationmark.triangle").font(.caption2).foregroundStyle(.orange)
        .help(notes.joined(separator: "\n")).accessibilityLabel(notes.joined(separator: ". "))
    }
  }
}

/// A folder from the inventory. It unfolds into its children, each with its own decision.
struct OwnerFolder: View {
  @ObservedObject var store: Store
  let item: Finding
  let relation: String?
  /// Unfolded paths live above the lazy list, which recycles its rows.
  @Binding var unfolded: Set<String>
  let inspect: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let path = item.path ?? ""
    // A finding can be a single file, such as a session log. Only a folder unfolds.
    var directory: ObjCBool = false
    let folder = FileManager.default.fileExists(atPath: path, isDirectory: &directory)
      && directory.boolValue
    let open = folder && unfolded.contains(path)
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        OwnerControl(store: store, parent: item, path: path, name: item.title, bytes: item.bytes)
        Button {
          guard folder else { return inspect() }
          withAnimation(reduce ? nil : .smooth(duration: 0.24)) {
            unfolded.formSymmetricDifference([path])
          }
        } label: {
          HStack(spacing: 10) {
            Image(systemName: item.group.icon).font(.system(size: 13, weight: .medium))
              .foregroundStyle(Surface.tone(item.group)).frame(width: 28, height: 28)
              .background(
                Surface.tone(item.group).opacity(0.12), in: RoundedRectangle(cornerRadius: 7))
            VStack(alignment: .leading, spacing: 3) {
              HStack(spacing: 5) {
                Text(item.title).font(.body.weight(.medium)).lineLimit(1).truncationMode(.middle)
                CautionMark(option: store.ownerOptions[path])
                if let mark = store.notebook.entries[item.id]?.mark {
                  Label(mark.label, systemImage: mark.icon).font(.caption)
                    .foregroundStyle(mark.tint)
                }
              }
              Text(relation ?? item.shortPath ?? item.group.label).font(.caption)
                .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 6)
            Text(store.finished.contains(path) ? "В Корзине" : item.size)
              .font(.callout.monospacedDigit().weight(.medium)).lineLimit(1)
            Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold))
              .foregroundStyle(.tertiary).rotationEffect(.degrees(open ? 90 : 0))
              .opacity(folder ? 1 : 0)
          }
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain).disabled(store.finished.contains(path))
        .accessibilityLabel(item.title + ", " + item.size)
        .accessibilityHint(folder ? (open ? "Свернуть состав" : "Показать состав") : "Сведения")
        Button(action: inspect) {
          Image(systemName: "info.circle").foregroundStyle(.secondary)
        }
        .buttonStyle(.plain).help("Основания и связи").accessibilityLabel("Сведения о " + item.title)
      }
      .padding(.horizontal, 7).padding(.vertical, 7)
      .background(
        store.picks[path] != nil ? Surface.teal.opacity(0.13) : .clear,
        in: RoundedRectangle(cornerRadius: 7))
      if open && !store.finished.contains(path) {
        FolderContents(
          store: store, parent: item, path: path, depth: 1, unfolded: $unfolded
        )
        .transition(.opacity)
      }
    }
    .contextMenu {
      Button("Сведения") { inspect() }
      Button("Показать в Finder") { reveal(path) }
    }
  }
}

struct FolderContents: View {
  @ObservedObject var store: Store
  let parent: Finding
  let path: String
  let depth: Int
  @Binding var unfolded: Set<String>
  @State private var issue: String?
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let listing = store.folders[path]
    VStack(alignment: .leading, spacing: 0) {
      if let listing {
        let rows = listing.entries.filter { !store.finished.contains($0.path) }
        ForEach(rows) { entry in
          FolderEntryRow(
            store: store, parent: parent, entry: entry, depth: depth, unfolded: $unfolded
          )
            .transition(
              .asymmetric(
                insertion: .opacity, removal: .opacity.combined(with: .move(edge: .leading))))
        }
        if rows.isEmpty { note("Папка пуста.") }
        if listing.limited { note("Показаны первые 2000 объектов.") }
      } else if let issue {
        HStack(spacing: 8) {
          Text(issue).font(.caption).foregroundStyle(.secondary)
          Button("Повторить") {
            self.issue = nil
            Task { await load(reload: true) }
          }
          .buttonStyle(.link).font(.caption)
        }
        .padding(.vertical, 7).padding(.leading, indent)
      } else {
        HStack(spacing: 8) {
          ProgressView().controlSize(.small)
          Text("Считаем размеры…").font(.caption).foregroundStyle(.secondary)
        }
        .padding(.vertical, 7).padding(.leading, indent)
      }
    }
    .animation(reduce ? nil : .smooth(duration: 0.24), value: store.finished.count)
    .task(id: path) { await load(reload: false) }
  }
  private var indent: CGFloat { CGFloat(depth) * 22 + 15 }
  private func note(_ text: String) -> some View {
    Text(text).font(.caption).foregroundStyle(.secondary).padding(.vertical, 6)
      .padding(.leading, indent)
  }
  private func load(reload: Bool) async {
    do { _ = try await store.loadFolder(path, reload: reload) } catch {
      if !Task.isCancelled { issue = error.localizedDescription }
    }
  }
}

private struct FolderEntryRow: View {
  @ObservedObject var store: Store
  let parent: Finding
  let entry: FolderListing.Entry
  let depth: Int
  @Binding var unfolded: Set<String>
  @Environment(\.accessibilityReduceMotion) private var reduce

  private var icon: String {
    switch entry.kind {
    case "directory": "folder"
    case "link": "arrow.up.right.square"
    default: "doc"
    }
  }
  var body: some View {
    let folder = entry.kind == "directory"
    let open = unfolded.contains(entry.path)
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        OwnerControl(
          store: store, parent: parent, path: entry.path, name: entry.name, bytes: entry.bytes)
        HStack(spacing: 8) {
          Image(systemName: icon).font(.system(size: 12)).foregroundStyle(.secondary)
            .frame(width: 18)
          Text(entry.name).font(.callout).lineLimit(1).truncationMode(.middle)
          CautionMark(option: store.ownerOptions[entry.path])
          Spacer(minLength: 6)
          Text(Assessment.date(entry.modified)).font(.caption.monospacedDigit())
            .foregroundStyle(.tertiary)
          Text(entry.size).font(.callout.monospacedDigit()).frame(minWidth: 76, alignment: .trailing)
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
            .foregroundStyle(.tertiary).rotationEffect(.degrees(open ? 90 : 0))
            .opacity(folder ? 1 : 0)
        }
        .contentShape(Rectangle())
        .onTapGesture {
          guard folder else { return }
          withAnimation(reduce ? nil : .smooth(duration: 0.22)) {
            unfolded.formSymmetricDifference([entry.path])
          }
        }
        .help(store.ownerOptions[entry.path]?.reason ?? entry.path)
      }
      .padding(.vertical, 5).padding(.leading, CGFloat(depth) * 22).padding(.trailing, 30)
      .background(
        store.picks[entry.path] != nil ? Surface.teal.opacity(0.11) : .clear,
        in: RoundedRectangle(cornerRadius: 6))
      if open {
        FolderContents(
          store: store, parent: parent, path: entry.path, depth: depth + 1, unfolded: $unfolded
        )
        .transition(.opacity)
      }
    }
    .contextMenu { Button("Показать в Finder") { reveal(entry.path) } }
  }
}
