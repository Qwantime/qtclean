import WidgetKit
import SwiftUI

private struct Entry: TimelineEntry { let date: Date; let summary: ScanSummary? }
private struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry { .init(date: .now, summary: .init(scannedAt: .now, findings: 18, worktrees: 3)) }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(context.isPreview ? placeholder(in: context) : .init(date: .now, summary: .read()))
    }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [.init(date: .now, summary: .read())], policy: .never))
    }
}
private struct SummaryView: View {
    let entry: Entry
    @Environment(\.widgetFamily) var family
    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Label("QtClean", systemImage: "externaldrive").font(.headline).foregroundStyle(.teal)
            Spacer()
            if let s = entry.summary {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text("\(s.findings)").font(.system(.largeTitle, design: .rounded, weight: .semibold))
                    Text("находок").font(.callout)
                }
                if family == .systemMedium {
                    if let count = s.worktrees { Text("Рабочих копий Git: \(count)").font(.callout) }
                    else { Text("Быстрая проверка").font(.callout) }
                }
                Text(s.scannedAt, format: .dateTime.day().month().hour().minute()).font(.caption).foregroundStyle(.secondary)
            } else {
                Text("Открыть проверку").font(.headline)
                Text("Здесь появится сводка.").font(.caption).foregroundStyle(.secondary)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
        .containerBackground(.background, for: .widget)
        .widgetURL(URL(string: "qtclean://inventory"))
    }
}
@main
enum WidgetEntry {
    @MainActor
    static func main() {
        if CommandLine.arguments.dropFirst().first == "--check-summary" {
            guard let summary = ScanSummary.read(), let bytes = try? JSONEncoder().encode(summary) else { exit(1) }
            FileHandle.standardOutput.write(bytes)
            return
        }
        QtCleanWidget.main()
    }
}
struct QtCleanWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "QtCleanSummary", provider: Provider()) { SummaryView(entry: $0) }
            .configurationDisplayName("Проверка QtClean")
            .description("Последняя проверка следов разработки на этом Mac.")
            .supportedFamilies([.systemSmall, .systemMedium])
    }
}
