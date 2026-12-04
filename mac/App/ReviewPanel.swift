import SwiftUI

extension OwnerMark {
  var tint: Color {
    switch self {
    case .keep: .green
    case .verify: .orange
    case .later: .secondary
    case .discard: .pink
    }
  }
}
struct MarkMenu: View {
  @ObservedObject var store: Store
  let target: ReviewTarget
  var compact = false
  var body: some View {
    let current = store.notebook.entries[target.key]?.mark
    Menu {
      ForEach(OwnerMark.allCases) { mark in
        Button {
          store.setMark(mark, target: target)
        } label: {
          Label(mark.label, systemImage: current == mark ? "checkmark" : mark.icon)
        }
      }
      if current != nil {
        Divider()
        Button("Снять пометку") { store.setMark(nil, target: target) }
      }
    } label: {
      if compact {
        Image(systemName: current?.icon ?? "tag").foregroundStyle(current?.tint ?? .secondary)
      } else {
        Label(current?.label ?? "Пометить", systemImage: current?.icon ?? "tag")
      }
    }.fixedSize().controlSize(.small).disabled(store.busy != nil)
      .accessibilityLabel(current.map { "Пометка · " + $0.label } ?? "Поставить пометку")
      .help(current?.label ?? "Пометить")
  }
}

struct ReviewPanel: View {
  @ObservedObject var store: Store
  let item: Finding
  let file: BackupInventory.File?
  @State private var question = ""
  @State private var showHistory = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  private var target: ReviewTarget { ReviewTarget(item, file) }
  private var entry: ReviewEntry? { store.notebook.entries[target.key] }
  private var waiting: Bool { store.notebook.pending.contains(target.key) }
  private var inspecting: Bool {
    item.hasBackupInventory && store.backupInventories[item.id] == nil
      && store.backupErrors[item.id] == nil
  }
  private func ask() {
    guard !waiting, !inspecting, let scan = store.report?.scanId else { return }
    let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
    var context = ReviewContext(
      item: item, file: file, inventory: store.backupInventories[item.id],
      error: store.backupErrors[item.id], index: store.index, mark: entry?.mark)
    context.scannedAt = store.report?.scannedAt
    store.notebook.ask(
      q.isEmpty ? SolClient.firstQuestion : q, target: target, scan: scan, context: context,
      directory: item.hasBackupInventory ? nil : item.path)
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      HStack(spacing: 7) {
        Image(systemName: "bubble.left.and.text.bubble.right.fill").foregroundStyle(Surface.teal)
        Text("\(AgentClient.name) · \(AgentClient.model)").font(.headline)
        Spacer()
        Text("Codex").font(.caption).foregroundStyle(.secondary)
      }
      if let turn = entry?.turns.last {
        if (entry?.turns.count ?? 0) > 1 {
          DisclosureGroup(
            "Предыдущие вопросы · \((entry?.turns.count ?? 1) - 1)", isExpanded: $showHistory
          ) {
            ForEach(Array((entry?.turns.dropLast() ?? []).enumerated()), id: \.offset) { _, past in
              reply(past)
              Divider()
            }
          }.font(.caption).tint(.secondary)
        }
        reply(turn)
      }
      TextField(
        entry?.turns.isEmpty == false ? "Уточнить по ответу…" : "Что это и можно ли убрать?",
        text: $question, axis: .vertical
      )
      .textFieldStyle(.plain).lineLimit(1...3).padding(9)
      .background(.background, in: RoundedRectangle(cornerRadius: 7))
      .overlay { RoundedRectangle(cornerRadius: 7).strokeBorder(Surface.line) }
      .onSubmit(ask).accessibilityLabel("Вопрос \(AgentClient.name) об этой находке")
      if waiting {
        HStack(spacing: 7) {
          ProgressView().controlSize(.small)
          Text("\(AgentClient.name) изучает сведения…").font(.callout)
          Spacer()
          Button("Отменить") { store.notebook.cancel(target) }.buttonStyle(.link)
        }
      } else {
        InventoryControl(
          kind: .ask, title: entry?.turns.isEmpty == false ? "Задать вопрос" : "Спросить \(AgentClient.name)",
          identifier: "ask-sol", enabled: !inspecting, action: ask
        ).frame(maxWidth: .infinity)
          .help("Отправить вопрос и сведения о выбранном объекте через вашу подписку \(AgentClient.name)")
      }
      if let error = store.notebook.errors[target.key] {
        Label(error, systemImage: "exclamationmark.circle").font(.caption)
          .foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
      } else if entry?.turns.isEmpty != false && !waiting {
        Text("Через вашу подписку \(AgentClient.name). В запрос входят имена, размеры и связи проекта.")
          .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
      }
    }.padding(12).background(Surface.teal.opacity(0.065), in: RoundedRectangle(cornerRadius: 10))
      .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(Surface.teal.opacity(0.20)) }
      .animation(reduce ? nil : .smooth(duration: 0.22), value: waiting)
      .onChange(of: entry?.turns.last?.date) { _, _ in question = "" }
  }
  @ViewBuilder private func reply(_ turn: ReviewTurn) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      if turn.question != SolClient.firstQuestion {
        Text(turn.question).font(.callout.weight(.semibold)).textSelection(.enabled)
      }
      if turn.scan != store.report?.scanId {
        Label("Из прошлой проверки", systemImage: "clock.arrow.circlepath").font(.caption)
          .foregroundStyle(.secondary)
      }
      Text(turn.answer.assessment).font(.body).lineSpacing(3)
      ForEach(Array(turn.answer.reasons.prefix(4).enumerated()), id: \.offset) { _, reason in
        HStack(alignment: .firstTextBaseline, spacing: 5) {
          Image(systemName: "circle.fill").font(.system(size: 4)).foregroundStyle(.secondary)
          Text(reason).font(.callout).lineSpacing(3)
        }
      }
      Text(turn.answer.nextStep).font(.callout.weight(.medium))
    }.frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
      .fixedSize(horizontal: false, vertical: true)
  }
}

struct BackupContents: View {
  private enum Scope: Hashable {
    case all, copies
    case role(String)
  }
  @ObservedObject var store: Store
  let item: Finding
  @Binding var focusKey: String?
  @State private var expanded = false
  @State private var scope = Scope.all
  @AppStorage("backup-order") private var order: InventoryOrder = .newest
  @State private var query = ""
  @Environment(\.accessibilityReduceMotion) private var reduce
  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack {
        Label("Файлы резервных копий", systemImage: "doc.on.doc").font(.headline)
        Spacer()
        if let count = store.backupInventories[item.id]?.files.count {
          Text("\(count)").font(.callout.monospacedDigit()).foregroundStyle(.secondary)
          Button {
            Task { await store.inspectBackups(item, reload: true) }
          } label: {
            Image(systemName: "arrow.clockwise")
          }.buttonStyle(.plain).help("Заново сверить файлы и копии").accessibilityLabel(
            "Обновить состав")
        }
      }
      if let list = store.backupInventories[item.id] {
        let copies = list.files.filter { $0.duplicate != nil }
        let types = Dictionary(grouping: list.files, by: \.role)
        let files = list.files.filter {
          let match =
            scope == .all || scope == .role($0.role) || (scope == .copies && $0.duplicate != nil)
          return match
            && (query.isEmpty || $0.relative.localizedCaseInsensitiveContains(query)
              || $0.role.localizedCaseInsensitiveContains(query))
        }
        .sorted {
          order.before(
            $0.modified > 0 ? $0.modified : nil, $1.modified > 0 ? $1.modified : nil, $0.bytes,
            $1.bytes, $0.relative, $1.relative)
        }
        HStack {
          Picker("Тип файлов", selection: $scope) {
            Text("Все файлы").tag(Scope.all)
            if !copies.isEmpty { Text("Точные копии · \(copies.count)").tag(Scope.copies) }
            ForEach(types.keys.sorted(), id: \.self) { role in
              Text("\(role) · \(types[role]?.count ?? 0)").tag(Scope.role(role))
            }
          }.labelsHidden().controlSize(.small).fixedSize()
          Spacer()
          OrderPicker(order: $order)
        }
        if !copies.isEmpty {
          Button {
            scope = scope == .copies ? .all : .copies
          } label: {
            Label(
              "Точные копии · \(copies.count) · "
                + Finding.format(copies.reduce(0) { $0 + $1.bytes }), systemImage: "doc.on.doc")
          }.buttonStyle(.link).font(.callout)
        }
        if list.partial || list.hashesLimited {
          Text(
            list.partial
              ? "Показана доступная часть каталога." : "Часть файлов не проверена на совпадение."
          )
          .font(.caption).foregroundStyle(.secondary)
        }
        if expanded {
          TextField("Найти файл или тип", text: $query).textFieldStyle(.roundedBorder)
        }
        ForEach(expanded ? files : Array(files.prefix(5))) { file in
          fileRow(file)
        }
        if files.isEmpty {
          Text("Файлов по этому запросу нет.").font(.callout).foregroundStyle(.secondary)
        }
        if files.count > 5 || expanded {
          Button(expanded ? "Свернуть список" : "Показать все файлы (\(files.count))") {
            withAnimation(reduce ? nil : .smooth(duration: 0.22)) {
              expanded.toggle()
              query = ""
            }
          }.buttonStyle(.link)
        }
      } else if let error = store.backupErrors[item.id] {
        Text(error).foregroundStyle(.secondary).font(.callout)
        Button("Проверить ещё раз") { Task { await store.inspectBackups(item, reload: true) } }
      } else {
        HStack {
          ProgressView().controlSize(.small)
          Text("Сверяем архивы по SHA‑256…").font(.callout)
        }
      }
    }.padding(12).frame(maxWidth: .infinity, alignment: .leading)
      .background(Surface.panel.opacity(0.65), in: RoundedRectangle(cornerRadius: 8))
  }
  private func fileRow(_ file: BackupInventory.File) -> some View {
    let target = ReviewTarget(item, file)
    let pick = Pick(item, copy: file)
    let active = focusKey == target.key
    return HStack(alignment: .top, spacing: 8) {
      if let pick {
        InventoryControl(
          kind: .checkbox(store.picks[pick.id] != nil), title: "Выбрать копию " + file.relative,
          identifier: "choose-" + pick.id, enabled: store.busy == nil && store.canSelect(pick)
        ) { store.toggle(pick) }
        .fixedSize()
      } else {
        Image(systemName: "doc").font(.caption).foregroundStyle(.secondary).frame(
          width: 18, height: 19)
      }
      Button {
        withAnimation(reduce ? nil : .smooth(duration: 0.2)) { focusKey = target.key }
      } label: {
        VStack(alignment: .leading, spacing: 3) {
          Text(file.relative).font(.callout.weight(.medium)).lineLimit(2).truncationMode(.middle)
          HStack(spacing: 6) {
            if let fact = file.assessment, file.duplicate == nil { StatusLabel(assessment: fact) }
            Text(Assessment.date(file.modified)).font(.caption.monospacedDigit()).foregroundStyle(
              .secondary)
          }
          HStack(spacing: 5) {
            Text(file.duplicate != nil ? "Точная копия" : file.role)
              .foregroundStyle(file.duplicate != nil ? Surface.teal : .secondary)
            Text(Finding.format(file.bytes)).foregroundStyle(.secondary)
          }.font(.caption.monospacedDigit())
          if let keeper = file.duplicate?.retained {
            Text("Останется \(keeper)").font(.caption).foregroundStyle(.secondary).textSelection(
              .enabled)
          }
        }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
      }.buttonStyle(.plain).help("Открыть разбор файла")
      MarkMenu(store: store, target: target, compact: true)
    }.padding(6).background(
      active ? Surface.teal.opacity(0.13) : .clear, in: RoundedRectangle(cornerRadius: 5))
  }
}
