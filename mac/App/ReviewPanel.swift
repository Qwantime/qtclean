import SwiftUI

extension OwnerMark {
  var tint: Color {
    switch self {
    case .keep: Theme.kelp
    case .verify: Theme.amber
    case .later: Theme.spray
    case .discard: Theme.coral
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
        Image(systemName: current?.icon ?? "tag").foregroundStyle(current?.tint ?? Theme.spray)
      } else {
        Label(current?.label ?? "Пометить", systemImage: current?.icon ?? "tag")
      }
    }.quietMenu().disabled(store.busy != nil)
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
      q.isEmpty ? FindingAdvisor.firstQuestion : q, target: target, scan: scan, context: context,
      directory: item.hasBackupInventory ? nil : item.path)
  }
  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.three) {
      HStack(spacing: Theme.Fathom.two) {
        Image(systemName: "bubble.left.and.text.bubble.right.fill").foregroundStyle(Theme.current)
        Text("\(AgentClient.name) · \(AgentClient.model)").font(Theme.lead)
        Spacer()
        Text("Codex").font(Theme.note).foregroundStyle(Theme.spray)
      }
      if let turn = entry?.turns.last {
        if (entry?.turns.count ?? 0) > 1 {
          DisclosureGroup(
            "Предыдущие вопросы · \((entry?.turns.count ?? 1) - 1)", isExpanded: $showHistory
          ) {
            ForEach(Array((entry?.turns.dropLast() ?? []).enumerated()), id: \.offset) { _, past in
              reply(past)
              Seam()
            }
          }.font(Theme.note).foregroundStyle(Theme.spray)
        }
        reply(turn)
      }
      TextField(
        "", text: $question,
        prompt: Text(
          entry?.turns.isEmpty == false ? "Уточнить по ответу…" : "Что это и можно ли убрать?"
        ).foregroundStyle(Theme.mist), axis: .vertical
      )
      .textFieldStyle(.plain).font(Theme.body).lineLimit(1...3).padding(Theme.Fathom.two)
      .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      .overlay { RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam) }
      .onSubmit(ask).accessibilityLabel("Вопрос \(AgentClient.name) об этой находке")
      if waiting {
        HStack(spacing: Theme.Fathom.two) {
          ProgressView().controlSize(.small)
          Text("\(AgentClient.name) изучает сведения…").font(Theme.body)
          Spacer()
          Button("Отменить") { store.notebook.cancel(target) }.buttonStyle(.inline)
        }
      } else {
        InventoryControl(
          kind: .ask,
          title: entry?.turns.isEmpty == false ? "Задать вопрос" : "Спросить \(AgentClient.name)",
          identifier: "ask-agent", enabled: !inspecting, action: ask
        ).frame(maxWidth: .infinity)
          .help(
            "Отправить вопрос и сведения о выбранном объекте через вашу подписку \(AgentClient.name)"
          )
      }
      if let error = store.notebook.errors[target.key] {
        Label(error, systemImage: "exclamationmark.circle").font(Theme.note)
          .foregroundStyle(Theme.amber).fixedSize(horizontal: false, vertical: true)
      } else if entry?.turns.isEmpty != false && !waiting {
        Text(
          "Через вашу подписку \(AgentClient.name). В запрос входят имена, размеры и связи проекта."
        )
        .font(Theme.note).foregroundStyle(Theme.spray).fixedSize(horizontal: false, vertical: true)
      }
    }.padding(Theme.Fathom.three)
      .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
      .overlay {
        RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.current.opacity(0.22))
      }
      .animation(reduce ? nil : Theme.Motion.ebb, value: waiting)
      .onChange(of: entry?.turns.last?.date) { _, _ in question = "" }
  }
  @ViewBuilder private func reply(_ turn: ReviewTurn) -> some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      if turn.question != FindingAdvisor.firstQuestion {
        Text(turn.question).font(Theme.strong).textSelection(.enabled)
      }
      if !store.isCurrent(turn.scan) {
        Label("Из прошлой проверки", systemImage: "clock.arrow.circlepath").font(Theme.note)
          .foregroundStyle(Theme.spray)
      }
      Text(turn.answer.assessment).font(Theme.body).lineSpacing(3)
      ForEach(Array(turn.answer.reasons.prefix(4).enumerated()), id: \.offset) { _, reason in
        HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) {
          Image(systemName: "circle.fill").font(.system(size: 4)).foregroundStyle(Theme.spray)
          Text(reason).font(Theme.body).lineSpacing(3)
        }
      }
      Text(turn.answer.nextStep).font(Theme.strong)
    }.frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
      .foregroundStyle(Theme.foam).fixedSize(horizontal: false, vertical: true)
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
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack {
        Label("Файлы резервных копий", systemImage: "doc.on.doc").font(Theme.lead)
        Spacer()
        if let count = store.backupInventories[item.id]?.files.count {
          Text("\(count)").font(Theme.sounding(13, .medium)).foregroundStyle(Theme.spray)
          Button {
            Task { await store.inspectBackups(item, reload: true) }
          } label: {
            Image(systemName: "arrow.clockwise")
          }.buttonStyle(.icon).help("Заново сверить файлы и копии").accessibilityLabel(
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
          Menu {
            Button("Все файлы") { scope = .all }
            if !copies.isEmpty {
              Button("Точные копии · \(copies.count)") { scope = .copies }
            }
            ForEach(types.keys.sorted(), id: \.self) { role in
              Button("\(role) · \(types[role]?.count ?? 0)") { scope = .role(role) }
            }
          } label: {
            switch scope {
            case .all: Text("Все файлы")
            case .copies: Text("Точные копии")
            case .role(let role): Text(role)
            }
          }
          .quietMenu().accessibilityLabel("Тип файлов")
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
          }.buttonStyle(.inline).font(Theme.body)
        }
        if list.partial || list.hashesLimited {
          Text(
            list.partial
              ? "Показана доступная часть каталога." : "Часть файлов не проверена на совпадение."
          )
          .font(Theme.note).foregroundStyle(Theme.spray)
        }
        if expanded { SearchInset(hint: "Найти файл или тип", text: $query) }
        ForEach(expanded ? files : Array(files.prefix(5))) { file in
          fileRow(file)
        }
        if files.isEmpty {
          Text("Файлов по этому запросу нет.").font(Theme.body).foregroundStyle(Theme.spray)
        }
        if files.count > 5 || expanded {
          Button(expanded ? "Свернуть список" : "Показать все файлы (\(files.count))") {
            withAnimation(reduce ? nil : Theme.Motion.ebb) {
              expanded.toggle()
              query = ""
            }
          }.buttonStyle(.inline)
        }
      } else if let error = store.backupErrors[item.id] {
        Text(error).foregroundStyle(Theme.spray).font(Theme.body)
        Button("Проверить ещё раз") { Task { await store.inspectBackups(item, reload: true) } }
          .buttonStyle(.quiet)
      } else {
        HStack {
          ProgressView().controlSize(.small)
          Text("Сверяем архивы по SHA‑256…").font(Theme.body)
        }
      }
    }.padding(Theme.Fathom.three).frame(maxWidth: .infinity, alignment: .leading)
      .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
      .overlay { RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.seam) }
  }
  private func fileRow(_ file: BackupInventory.File) -> some View {
    let target = ReviewTarget(item, file)
    let pick = Pick(item, copy: file)
    let active = focusKey == target.key
    return HStack(alignment: .top, spacing: Theme.Fathom.two) {
      if let pick {
        InventoryControl(
          kind: .checkbox(store.picks[pick.id] != nil), title: "Выбрать копию " + file.relative,
          identifier: "choose-" + pick.id, enabled: store.busy == nil && store.canSelect(pick)
        ) { store.toggle(pick) }
        .fixedSize()
      } else {
        Image(systemName: "doc").font(.system(size: 11)).foregroundStyle(Theme.spray).frame(
          width: 18, height: 19)
      }
      Button {
        withAnimation(reduce ? nil : Theme.Motion.ebb) { focusKey = target.key }
      } label: {
        VStack(alignment: .leading, spacing: Theme.Fathom.one) {
          Text(file.relative).font(Theme.strong).lineLimit(2).truncationMode(.middle)
          HStack(spacing: Theme.Fathom.two) {
            if let fact = file.assessment, file.duplicate == nil { StatusLabel(assessment: fact) }
            Text(Assessment.date(file.modified)).font(Theme.note).monospacedDigit()
              .foregroundStyle(Theme.spray)
          }
          HStack(spacing: Theme.Fathom.one) {
            Text(file.duplicate != nil ? "Точная копия" : file.role)
              .foregroundStyle(file.duplicate != nil ? Theme.kelp : Theme.spray)
            Text(Finding.format(file.bytes)).foregroundStyle(Theme.spray)
          }.font(Theme.note).monospacedDigit()
          if let keeper = file.duplicate?.retained {
            Text("Останется \(keeper)").font(Theme.note).foregroundStyle(Theme.spray)
              .textSelection(.enabled)
          }
        }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
      }.buttonStyle(.plain).help("Открыть разбор файла")
      MarkMenu(store: store, target: target, compact: true)
    }.padding(Theme.Fathom.two).rowGround(chosen: active, radius: Theme.Radius.pebble)
  }
}
