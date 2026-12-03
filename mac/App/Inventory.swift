import SwiftUI
import AppKit

struct Inventory: View {
    @ObservedObject var store: Store
    @State private var category: Category?
    @State private var selection: String?
    @State private var filter: Filter = .all
    private enum Filter: String, CaseIterable {
        case all = "Все", review = "На разбор", plan = "С планом", keep = "Сохранять"
        func matches(_ f: Finding) -> Bool {
            switch self { case .all: true; case .review: f.verdict == .review; case .plan: f.cleanup != nil; case .keep: f.verdict == .protected }
        }
    }
    @State private var query = ""
    @State private var warnings = false
    @State private var narrowDetails = false
    private var rows: [Finding] {
        (store.report?.findings ?? []).filter { row in
            filter.matches(row) && (category == nil || row.group == category) &&
                (query.isEmpty || row.title.localizedCaseInsensitiveContains(query) ||
                 row.path?.localizedCaseInsensitiveContains(query) == true ||
                 store.notes[row.id]?.localizedCaseInsensitiveContains(query) == true)
        }
    }
    private var selected: Finding? { rows.first { $0.id == selection } ?? rows.first }

    var body: some View {
        GeometryReader { geometry in
            let wide = geometry.size.width >= 860
            HStack(spacing: 0) {
                sidebar.frame(width: wide ? 158 : 132)
                Divider()
                VStack(spacing: 0) {
                    controls
                    Divider()
                    if store.report == nil {
                        Spacer()
                        ContentUnavailableView {
                            Label("Что осталось после разработки?", systemImage: "externaldrive.badge.magnifyingglass")
                        } description: {
                            Text("Проверьте кэши, сборки и рабочие копии на этом Mac.")
                        } actions: {
                            Button("Проверить Mac") { store.scan() }.buttonStyle(.borderedProminent).disabled(store.busy != nil)
                        }
                        Spacer()
                    } else if rows.isEmpty {
                        ContentUnavailableView("Совпадений нет", systemImage: "magnifyingglass",
                                               description: Text("Измените поиск, категорию или область проверки."))
                            .frame(maxHeight: .infinity)
                    } else {
                        List(selection: $selection) {
                            ForEach(rows) { f in
                                FindingRow(f: f, note: store.notes[f.id] != nil).tag(f.id)
                                    .contextMenu {
                                        Button("Сведения") { selection = f.id; if !wide { narrowDetails = true } }
                                        if let path = f.path { Button("Показать в Finder") { reveal(path) } }
                                    }
                            }
                        }
                        .listStyle(.inset)
                        if !wide, selected != nil {
                            Button("Сведения о находке") { narrowDetails = true }.padding(8)
                        }
                    }
                    if let message = store.message {
                        Divider()
                        Text(message).font(.callout).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(10)
                    }
                    footer
                }
                if wide, let selected {
                    Divider()
                    Inspector(store: store, item: selected).frame(width: min(332, geometry.size.width * 0.30))
                }
            }
            .onChange(of: rows.map(\.id), initial: true) { _, ids in
                if !ids.contains(selection ?? "") { selection = ids.first }
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .frame(minWidth: 650, minHeight: 430)
        .sheet(item: $store.plan) { PlanSheet(store: store, plan: $0) }
        .sheet(isPresented: $narrowDetails) {
            VStack(alignment: .trailing, spacing: 0) {
                Button("Готово") { narrowDetails = false }.keyboardShortcut(.cancelAction).padding()
                if let selected { Inspector(store: store, item: selected) }
            }.frame(width: 370, height: 510)
        }
        .alert("QtClean", isPresented: Binding(get: { store.issue != nil }, set: { if !$0 {store.issue = nil} })) {
            Button("Закрыть") { store.issue = nil }
        } message: { Text(store.issue ?? "") }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Image(systemName: "externaldrive").foregroundStyle(.teal).font(.title2)
                Text("QtClean").font(.title3.weight(.semibold))
            }.padding(.bottom, 22).padding(.leading, 6)
            nav(nil, text: "Все находки", icon: "tray.full")
            Divider().padding(.vertical, 8)
            ForEach(Category.allCases) { nav($0, text: $0.label, icon: $0.icon) }
            Spacer()
            Menu {
                Button("Выбрать папки проектов…") { store.scope() }
                if !store.roots.isEmpty { Button("Стандартные папки") { store.defaultScope() } }
                Divider()
                if let receipt = store.receipt, receipt.moved.contains(where: { $0.trash != nil }) {
                    Button("Последнее перемещение в Корзину") {
                        NSWorkspace.shared.activateFileViewerSelecting(receipt.moved.compactMap { $0.trash.map { URL(fileURLWithPath: $0) } })
                    }
                    Divider()
                }
                Button("Добавить каталог правил…") { store.catalog() }
                if store.rules != nil { Button("Встроенные правила") { store.defaultCatalog() } }
            } label: { Label("Параметры", systemImage: "slider.horizontal.3") }
            .menuStyle(.borderlessButton).font(.callout).disabled(store.busy != nil)
            .help((store.roots.isEmpty ? "~/Work и рабочие копии агентов" : store.roots.joined(separator: "\n")) + "\n" + (store.rules ?? "Встроенные правила"))
        }
        .padding(.horizontal, 10).padding(.vertical, 20)
        .background(Color(nsColor: .controlBackgroundColor))
    }
    private func nav(_ value: Category?, text: String, icon: String) -> some View {
        Button { category = value } label: {
            HStack(spacing: 8) {
                Image(systemName: icon).frame(width: 18)
                Text(text).lineLimit(1)
                Spacer()
            }.padding(.vertical, 7).padding(.horizontal, 6).contentShape(Rectangle())
        }
        .buttonStyle(.plain).foregroundStyle(category == value ? Color.accentColor : Color.primary)
        .background(category == value ? Color.accentColor.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 6))
        .accessibilityAddTraits(category == value ? .isSelected : [])
    }
    private var controls: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(category?.label ?? "Все находки").font(.title2.weight(.semibold))
                Spacer()
                if store.busy != nil {
                    ProgressView().controlSize(.small)
                    if store.canCancel { Button { store.cancel() } label: { Image(systemName:"xmark.circle") }.help("Отменить проверку") }
                } else {
                    Menu {
                        Button("Полная проверка") { store.quick = false; store.scan() }
                        Button("Только хранилища и Docker") { store.quick = true; store.scan() }
                    } label: { Label("Проверить", systemImage: "arrow.clockwise") }
                    .menuStyle(.button).fixedSize()
                }
            }
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Найти по имени, пути или пометке", text: $query).textFieldStyle(.plain)
                if !query.isEmpty { Button { query = "" } label: { Image(systemName:"xmark.circle.fill") }.buttonStyle(.plain) }
            }.padding(.horizontal, 9).padding(.vertical, 7)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 6))
            if store.report != nil {
                Picker("Статус", selection: $filter) {
                    ForEach(Filter.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.pickerStyle(.segmented).labelsHidden()
            }
        }.padding(16)
    }
    private var footer: some View {
        HStack(spacing: 8) {
            if let busy = store.busy { Text(busy) }
            else if let report = store.report {
                Text("Найдено \(rows.count)").monospacedDigit()
                Text("·")
                Text(report.date, style: .time)
            } else { Text("Готово к проверке") }
            Spacer()
            if let report = store.report {
                Group {
                    Button { warnings.toggle() } label: { Image(systemName:"info.circle") }
                        .help("Охват проверки").popover(isPresented: $warnings) {
                            VStack(alignment: .leading, spacing: 10) {
                                Text("Охват проверки").font(.headline)
                                Text(report.quick == true ? "Хранилища и Docker" : "Полная проверка")
                                if report.quick != true, let roots = report.roots {
                                    ForEach(roots, id: \.self) { Text(($0 as NSString).abbreviatingWithTildeInPath).font(.caption).textSelection(.enabled) }
                                }
                                ForEach(report.warnings, id: \.self) { Text($0) }
                                Text("Правила \(report.revision)").foregroundStyle(.secondary)
                            }.padding().frame(width: 320)
                        }
                }
                Menu {
                    Button("Экспорт без имён веток…") { store.exportBrief(includeBranches: false) }
                    Button("Экспорт с именами веток…") { store.exportBrief(includeBranches: true) }
                    Divider()
                    Button("Импорт пометок…") { store.importNotes() }
                } label: { Label("Агент", systemImage:"text.bubble") }
                .menuStyle(.borderlessButton).fixedSize().disabled(store.busy != nil)
            }
        }.font(.caption).foregroundStyle(.secondary).padding(.horizontal, 14).frame(height: 32)
        .overlay(alignment: .top) { Divider() }
    }
}

private struct FindingRow: View {
    let f: Finding
    let note: Bool
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: f.group.icon).frame(width: 21).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 4) {
                    Text(f.title).font(.body.weight(.medium)).lineLimit(1)
                    if note { Image(systemName:"text.bubble").font(.caption) }
                }
                Text(f.shortPath ?? "Локальный Docker").font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 6)
            Text(f.size).font(.callout.monospacedDigit()).lineLimit(1)
        }.padding(.vertical, 4).help(f.path ?? f.title)
    }
}
func reveal(_ path: String) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
