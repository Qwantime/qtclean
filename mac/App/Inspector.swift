import SwiftUI

struct Inspector: View {
    @ObservedObject var store: Store
    let item: Finding
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 15) {
                    Label(item.group.label, systemImage: item.group.icon).font(.callout.weight(.semibold)).foregroundStyle(.secondary)
                    Text(item.title).font(.title2.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
                    Text(item.size).font(.system(size: 34, weight: .medium, design: .rounded)).monospacedDigit()
                    Label {
                        Text(item.verdict.label)
                    } icon: {
                        Image(systemName: item.verdict.icon).foregroundStyle(item.verdict == .protected ? Color.secondary : Color.teal)
                    }.font(.callout)
                    Divider()
                    if let path = item.shortPath {
                        Text(path).font(.system(.caption, design: .monospaced)).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    }
                    Text("Основания").font(.headline)
                    ForEach(item.evidence.indices, id: \.self) { index in
                        Text(item.evidence[index]).font(.callout).fixedSize(horizontal: false, vertical: true)
                    }
                    if item.partial { Text("Размер измерен частично.").foregroundStyle(.secondary) }
                    if let note = store.notes[item.id] {
                        Divider()
                        Label("Пометка агента", systemImage: "text.bubble").font(.headline)
                        Text(note).font(.callout).textSelection(.enabled)
                    }
                    if let path = item.path {
                        Button { reveal(path) } label: { Label("Показать в Finder", systemImage: "folder") }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading).padding(18)
            }
            if item.cleanup != nil {
                Divider()
                VStack(alignment: .leading, spacing: 10) {
                    Picker("Старше", selection: $store.days) {
                        ForEach([1, 3, 7, 30, 90], id: \.self) { Text("\($0) дн.").tag($0) }
                    }
                    Button { store.preview(item) } label: { Label("Посмотреть план", systemImage: "list.bullet.rectangle") }
                        .buttonStyle(.borderedProminent)
                }.padding(16).disabled(store.busy != nil)
            }
        }.background(Color(nsColor: .windowBackgroundColor))
    }
}
struct PlanSheet: View {
    @ObservedObject var store: Store
    let plan: Plan
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("План очистки").font(.title2.bold())
            if plan.entries.isEmpty {
                Text("Подходящих объектов старше \(plan.days) дн. не найдено.")
            } else {
                Text("\(plan.entries.count) объектов · \(plan.size)").font(.headline)
                Text("В Корзину попадут только перечисленные объекты. Место освободится после опустошения Корзины в Finder. Общие блоки файлов могут уменьшить итоговый объём.").font(.callout)
                List(plan.entries, id: \.path) { entry in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(Finding.format(entry.bytes)).font(.callout.weight(.medium))
                        Text((entry.path as NSString).abbreviatingWithTildeInPath).font(.caption).textSelection(.enabled).lineLimit(3).truncationMode(.middle)
                    }
                }.frame(minHeight: 150)
            }
            HStack {
                Spacer()
                Button("Закрыть") { dismiss() }.keyboardShortcut(.cancelAction)
                if !plan.entries.isEmpty {
                    Button("Переместить в Корзину", role: .destructive) { store.apply(plan) }
                }
            }
        }.padding(20).frame(width: 530)
        .frame(minHeight: plan.entries.isEmpty ? 150 : 380, maxHeight: 520)
    }
}
