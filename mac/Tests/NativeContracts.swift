import AppKit
import SwiftUI

@main
enum NativeContracts {
    @MainActor
    static func main() throws {
        _ = NSApplication.shared
        NSApp.setActivationPolicy(.prohibited)
        let store = Store(load: false)
        let items = [
            Finding(id: "1", rule: "cargo-target", title: "Cargo · результаты сборки", group: .build, verdict: .review,
                    path: "/Work/Projects/Studio/target", bytes: 12683409920, partial: false,
                    evidence: ["Каталог сборки Cargo.", "План включает старые сессии инкрементальной компиляции. Последняя сборка каждого модуля сохраняется."], cleanup: "cargo"),
            Finding(id: "2", rule: "docker-build", title: "Docker · сборочный кэш", group: .docker, verdict: .review,
                    path: nil, bytes: 7800000000, partial: false, evidence: ["Оценка BuildKit."], cleanup: nil),
            Finding(id: "3", rule: "pnpm-mac", title: "pnpm · хранилище пакетов", group: .packages, verdict: .rebuildable,
                    path: "/Library/pnpm/store", bytes: 2640000000, partial: false, evidence: [], cleanup: nil),
            Finding(id: "4", rule: "git-worktree", title: "Worktree · preview", group: .worktrees, verdict: .protected,
                    path: "/Work/Trees/private-checkout", bytes: 964000000, partial: false, evidence: ["Ветка: private-branch", "В копии есть игнорируемые файлы."], cleanup: nil),
            Finding(id: "5", rule: "swift-build", title: "SwiftPM · результаты сборки", group: .build, verdict: .review,
                    path: "/Work/Projects/Terminal/.build", bytes: 685000000, partial: false, evidence: [], cleanup: nil)
        ]
        let report = Report(schema: 1, revision: "fixture", scanId: "scan-1", scannedAt: 1764763200, findings: items, warnings: [])
        let brief = try JSONEncoder.wire.encode(AgentBrief(report, includeBranches: false))
        let compact = String(decoding: brief, as: UTF8.self)
        precondition(!compact.contains("/Work") && !compact.contains("private-branch"))
        let notes = Annotations(schema: 1, scanId: report.scanId, notes: [.init(id: "4", text: "Сохранить рабочие файлы")])
        _ = try Annotations.validate(JSONEncoder.wire.encode(notes), for: report)
        for invalid in [Annotations(schema: 1, scanId: "old", notes: notes.notes),
                        Annotations(schema: 1, scanId: report.scanId, notes: notes.notes + notes.notes)] {
            let data = try JSONEncoder.wire.encode(invalid)
            precondition((try? Annotations.validate(data, for: report)) == nil)
        }
        let data = try JSONEncoder.wire.encode(report)
        let decoded = try Report.parse(data)
        precondition(decoded.summary == report.summary)
        if CommandLine.arguments.count > 2 {
            let local = try Report.parse(Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2])))
            if CommandLine.arguments.count > 3 {
                let notes = try Annotations.validate(Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[3])), for: local)
                print("Validated notes for this scan: \(notes.notes.count)")
            }
        }
        let suiteName = "dev.qtclean.contract." + UUID().uuidString
        let suite = UserDefaults(suiteName: suiteName)!
        defer { suite.removePersistentDomain(forName: suiteName) }
        try report.summary.save(to: suite)
        precondition(ScanSummary.read(from: suite) == report.summary)
        store.report = report
        let size = NSSize(width: 1060, height: 610)
        let host = NSHostingView(rootView: Inventory(store: store))
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = host
        window.orderBack(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        host.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { throw AppError("Снимок недоступен") }
        host.cacheDisplay(in: host.bounds, to: rep)
        let target = URL(fileURLWithPath: CommandLine.arguments[1])
        try rep.representation(using: .png, properties: [:])!.write(to: target)
        window.orderOut(nil)
        print("Native contracts passed.")
    }
}
