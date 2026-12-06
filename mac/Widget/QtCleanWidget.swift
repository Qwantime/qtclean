import WidgetKit
import SwiftUI

private struct Entry: TimelineEntry, Codable {
    let date: Date
    let disk: DiskSpace?
    let summary: ScanSummary?
    static func current() -> Self { .init(date: .now, disk: .measure(), summary: .read()) }
}
private struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry {
        .init(date: .now, disk: .init(free: 168_000_000_000, total: 1_000_000_000_000), summary: nil)
    }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(context.isPreview ? placeholder(in: context) : .current())
    }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [.current()], policy: .never))
    }
}
private struct SummaryView: View {
    let entry: Entry
    @Environment(\.widgetFamily) var family
    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Label("QtClean", systemImage: "water.waves").font(Theme.strong).foregroundStyle(Theme.current)
            Spacer()
            if let space = entry.disk {
                Text("Свободно на диске").font(Theme.note).foregroundStyle(Theme.mist)
                Text(ByteCountFormatter.string(fromByteCount: space.free, countStyle: .file))
                    .font(Theme.sounding(26)).minimumScaleFactor(0.7)
                // The waterline: used space is the water.
                Capsule().fill(Theme.trench).frame(height: 6).overlay(alignment: .leading) {
                    Capsule().fill(Theme.tide).frame(height: 6)
                        .scaleEffect(x: Double(space.used) / Double(space.total), y: 1, anchor: .leading)
                }
                if family == .systemMedium {
                    if let summary = entry.summary {
                        Text("Находок: \(summary.findings) · \(summary.scannedAt.formatted(date: .abbreviated, time: .shortened))")
                            .font(Theme.note).foregroundStyle(Theme.spray)
                    } else {
                        Text("Открыть последний отчёт").font(Theme.note).foregroundStyle(Theme.mist)
                    }
                }
            } else {
                Text("Открыть проверку").font(Theme.strong)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
        .foregroundStyle(Theme.foam)
        .containerBackground(Theme.abyss, for: .widget)
        .widgetURL(URL(string: "qtclean://inventory"))
    }
}
@main
enum WidgetEntry {
    @MainActor
    static func main() {
        if CommandLine.arguments.dropFirst().first == "--check-timeline" {
            let entry = Entry.current()
            guard entry.disk != nil, let data = try? JSONEncoder().encode(entry) else { exit(1) }
            FileHandle.standardOutput.write(data)
            return
        }
        QtCleanWidget.main()
    }
}
struct QtCleanWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "QtCleanSummary", provider: Provider()) { SummaryView(entry: $0) }
            .configurationDisplayName("Диск и проверка QtClean")
            .description("Свободное место на диске и переход к отчёту об остатках разработки.")
            .supportedFamilies([.systemSmall, .systemMedium])
    }
}
