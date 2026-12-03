import WidgetKit
import SwiftUI

private struct DiskSpace: Codable {
    let free: Int64
    let total: Int64
    static func measure() -> Self? {
        let volume = FileManager.default.homeDirectoryForCurrentUser
        guard let values = try? volume.resourceValues(forKeys: [.volumeAvailableCapacityKey, .volumeTotalCapacityKey]),
              let free = values.volumeAvailableCapacity, let total = values.volumeTotalCapacity, total > 0 else { return nil }
        return .init(free: Int64(free), total: Int64(total))
    }
}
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
            Label("QtClean", systemImage: "externaldrive").font(.headline).foregroundStyle(.teal)
            Spacer()
            if let space = entry.disk {
                Text("Свободно на диске").font(.caption).foregroundStyle(.secondary)
                Text(ByteCountFormatter.string(fromByteCount: space.free, countStyle: .file))
                    .font(.system(.title, design: .rounded, weight: .semibold)).minimumScaleFactor(0.7)
                ProgressView(value: Double(space.free), total: Double(space.total)).tint(.teal)
                if family == .systemMedium {
                    if let summary = entry.summary {
                        Text("Находок: \(summary.findings) · \(summary.scannedAt.formatted(date: .abbreviated, time: .shortened))").font(.caption)
                    } else {
                        Text("Открыть последний отчёт").font(.caption).foregroundStyle(.secondary)
                    }
                }
            } else {
                Text("Открыть проверку").font(.headline)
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
