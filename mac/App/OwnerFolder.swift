import SwiftUI

/// The leading control of an object the owner decides about: a checkbox, a lock that can be
/// lifted on purpose, or a mark that carries the engine's reason.
struct OwnerControl: View {
  @ObservedObject var store: Store
  let parent: Finding
  let path, name: String
  let bytes: Int64?
  @State private var asking = false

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
          store.toggle(pick)
        }
        .fixedSize()
      } else if let option, option.locked, option.token == nil {
        Button {
          asking = true
        } label: {
          Image(systemName: "lock.fill").font(.system(size: 11))
        }
        .buttonStyle(.plain).foregroundStyle(Theme.spray).disabled(store.busy != nil)
        .help("Защищённые данные. Нажмите, чтобы снять замок с этого объекта.")
        .accessibilityLabel("Снять замок с " + name)
        .popover(isPresented: $asking, arrowEdge: .bottom) { unlockPrompt(option) }
      } else {
        Image(systemName: option == nil ? "circle.dotted" : "minus.circle")
          .font(.system(size: 11)).foregroundStyle(Theme.murk)
          .help(
            option == nil
              ? "Проверяем варианты…"
              : option?.reason
                ?? "Объект удержан вашей пометкой или связан с несколькими проектами.")
      }
    }
    .frame(width: 22)
  }

  private func unlockPrompt(_ option: OwnerOption) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      Label("Снять замок с «\(name)»?", systemImage: "lock.open").font(Theme.lead)
      Text(
        "Здесь лежат данные, которые приложение бережёт: копии, базы или материалы восстановления. После снятия замка объект можно выбрать и отправить в Корзину. Замок снимается только с него."
      )
      .font(Theme.body).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      ForEach(option.cautions, id: \.self) { note in
        Label(note, systemImage: "exclamationmark.triangle").font(Theme.note)
          .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
      }
      HStack {
        Spacer()
        Button("Оставить под замком") { asking = false }.buttonStyle(.quiet)
          .keyboardShortcut(.cancelAction)
        Button("Снять замок") {
          asking = false
          store.unlock(path)
        }
        .buttonStyle(.quiet)
      }
    }
    .padding(Theme.Fathom.four).frame(width: 340).popoverGround()
  }
}

/// Cautions never block the move. They sit next to the name so the owner reads them first.
private struct CautionMark: View {
  let option: OwnerOption?
  var body: some View {
    if let option, option.token != nil, option.locked {
      Label("Замок снят", systemImage: "lock.open").labelStyle(.iconOnly)
        .font(.system(size: 10)).foregroundStyle(Theme.amber)
        .help("Замок снят вами для этого объекта.")
    }
    if let notes = option?.cautions, !notes.isEmpty {
      Image(systemName: "exclamationmark.triangle").font(.system(size: 10))
        .foregroundStyle(Theme.amber)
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
  /// The evidence of the finding. A row without a finding behind it has none.
  let inspect: (() -> Void)?
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let path = item.path ?? ""
    // A finding can be a single file, such as a session log. Only a folder unfolds.
    var directory: ObjCBool = false
    let folder =
      FileManager.default.fileExists(atPath: path, isDirectory: &directory)
      && directory.boolValue
    let open = folder && unfolded.contains(path)
    let chosen = store.picks[path] != nil
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        OwnerControl(store: store, parent: item, path: path, name: item.title, bytes: item.bytes)
        Button {
          guard folder else {
            inspect?()
            return
          }
          withAnimation(reduce ? nil : Theme.Motion.ebb) {
            unfolded.formSymmetricDifference([path])
          }
        } label: {
          HStack(spacing: Theme.Fathom.three) {
            Tile(icon: item.group.icon, tint: item.group.tone)
            VStack(alignment: .leading, spacing: Theme.Fathom.half) {
              HStack(spacing: Theme.Fathom.two) {
                Text(item.title).font(Theme.strong).lineLimit(1).truncationMode(.middle)
                CautionMark(option: store.ownerOptions[path])
                if let mark = store.notebook.entries[item.id]?.mark {
                  Label(mark.label, systemImage: mark.icon).font(Theme.label)
                    .foregroundStyle(mark.tint).lineLimit(1)
                }
              }
              Text(relation ?? item.shortPath ?? item.group.label).font(Theme.note)
                .foregroundStyle(chosen ? Theme.spray : Theme.mist).lineLimit(1)
                .truncationMode(.middle)
            }
            Spacer(minLength: 6)
            Measure(
              size: store.finished.contains(path) ? "В Корзине" : item.size,
              date: store.assessment(item)?.at)
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .foregroundStyle(Theme.murk).rotationEffect(.degrees(open ? 90 : 0))
              .opacity(folder ? 1 : 0).frame(width: 10)
          }
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain).disabled(store.finished.contains(path))
        .accessibilityLabel(item.title + ", " + item.size)
        .accessibilityHint(folder ? (open ? "Свернуть состав" : "Показать состав") : "Сведения")
        if let inspect {
          Button(action: inspect) { Image(systemName: "info.circle") }
            .buttonStyle(.icon).help("Основания и связи")
            .accessibilityLabel("Сведения о " + item.title)
        } else {
          // The slot of the button, so the sizes line up with the other rows.
          Color.clear.frame(width: Theme.Size.control)
        }
      }
      .padding(.horizontal, Theme.Fathom.two).frame(minHeight: Theme.Size.row)
      .rowGround(chosen: chosen)
      if open && !store.finished.contains(path) {
        FolderContents(
          store: store, parent: item, path: path, depth: 1, unfolded: $unfolded
        )
        .transition(.opacity)
      }
    }
    .contextMenu {
      if let inspect { Button("Сведения", action: inspect) }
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
            reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
        }
        if rows.isEmpty { note("Папка пуста.") }
        if listing.limited { note("Показаны первые 2000 объектов.") }
      } else if let issue {
        HStack(spacing: Theme.Fathom.two) {
          Text(issue).font(Theme.note).foregroundStyle(Theme.spray)
          Button("Повторить") {
            self.issue = nil
            Task { await reload() }
          }
          .buttonStyle(.inline).font(Theme.note)
        }
        .padding(.vertical, Theme.Fathom.two).padding(.leading, indent)
      } else {
        HStack(spacing: Theme.Fathom.two) {
          ProgressView().controlSize(.small)
          Text("Считаем размеры…").font(Theme.note).foregroundStyle(Theme.spray)
        }
        .padding(.vertical, Theme.Fathom.two).padding(.leading, indent)
      }
    }
    .animation(reduce ? nil : Theme.Motion.ebb, value: store.finished.count)
    // An open folder is read again after every check, quiet ones too, and after a new report.
    .task(id: "\(path)/\(store.epoch)/\(store.report?.scannedAt ?? 0)") {
      do { try await store.loadCurrentFolder(path) } catch is CancellationError {} catch {
        if !Task.isCancelled { issue = error.localizedDescription }
      }
    }
  }
  private var indent: CGFloat { CGFloat(depth) * 22 + 15 }
  private func note(_ text: String) -> some View {
    Text(text).font(Theme.note).foregroundStyle(Theme.mist).padding(.vertical, Theme.Fathom.two)
      .padding(.leading, indent)
  }
  private func reload() async {
    do { _ = try await store.loadFolder(path, reload: true) } catch is CancellationError {} catch {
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
    let chosen = store.picks[entry.path] != nil
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        OwnerControl(
          store: store, parent: parent, path: entry.path, name: entry.name, bytes: entry.bytes)
        HStack(spacing: Theme.Fathom.two) {
          Image(systemName: icon).font(.system(size: 11)).foregroundStyle(Theme.mist)
            .frame(width: 18)
          Text(entry.name).font(Theme.body).lineLimit(1).truncationMode(.middle)
          CautionMark(option: store.ownerOptions[entry.path])
          Spacer(minLength: 6)
          Text(Assessment.date(entry.modified)).font(Theme.note).monospacedDigit()
            .foregroundStyle(chosen ? Theme.spray : Theme.mist)
          Text(entry.size).font(Theme.sounding(13, .medium))
            .frame(minWidth: 76, alignment: .trailing)
          Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
            .foregroundStyle(Theme.murk).rotationEffect(.degrees(open ? 90 : 0))
            .opacity(folder ? 1 : 0).frame(width: 10)
        }
        .contentShape(Rectangle())
        .onTapGesture {
          guard folder else { return }
          withAnimation(reduce ? nil : Theme.Motion.ebb) {
            unfolded.formSymmetricDifference([entry.path])
          }
        }
        .help(store.ownerOptions[entry.path]?.reason ?? entry.path)
      }
      // The sizes of the children stand under the size of their folder.
      .frame(minHeight: 32).padding(.leading, CGFloat(depth) * 22).padding(.trailing, 44)
      .rowGround(chosen: chosen, radius: Theme.Radius.pebble)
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
