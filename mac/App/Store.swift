import AppKit
import SwiftUI
import WidgetKit
import UniformTypeIdentifiers

@MainActor
final class Store: ObservableObject {
    @Published var report: Report?
    @Published var notes: [String: String] = [:]
    @Published var receipt: Outcome?
    @Published var plan: Plan?
    @Published var busy: String?
    @Published var message: String?
    @Published var issue: String?
    @Published var roots: [String]
    @Published var rules: String?
    @Published var days = 7
    @Published var quick = false
    private var task: Task<Void, Never>?
    private var cancellable = false
    var canCancel: Bool { busy != nil && cancellable }
    private let folder: URL
    private let preferences: UserDefaults

    init(load: Bool = true, defaults: UserDefaults = .standard) {
        preferences = defaults
        folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("QtClean", isDirectory: true)
        roots = load ? defaults.stringArray(forKey: "roots") ?? [] : []
        rules = load ? defaults.string(forKey: "rules") : nil
        if load, let data = try? Data(contentsOf: folder.appendingPathComponent("last-move.json")) {
            receipt = try? JSONDecoder.wire.decode(Outcome.self, from: data)
        }
        if load, let data = try? Data(contentsOf: folder.appendingPathComponent("last.json")),
           let last = try? Report.parse(data) {
            report = last
            if let data = try? Data(contentsOf: folder.appendingPathComponent("notes.json")),
               let saved = try? Annotations.validate(data, for: last) { setNotes(saved) }
        }
    }

    func operation(_ label: String, mayCancel: Bool = true, _ body: @escaping @MainActor () async throws -> Void) {
        guard busy == nil else { return }
        busy = label
        issue = nil
        cancellable = mayCancel
        task = Task {
            defer { busy = nil; task = nil; cancellable = false }
            do { try await body() }
            catch { if !Task.isCancelled { issue = error.localizedDescription } }
        }
    }

    func cancel() { if canCancel { task?.cancel() } }
    func scan() {
        message = nil
        operation("Идёт проверка") { try await self.refresh() }
    }

    func refresh() async throws {
        var args = ["scan"]
        if quick { args.append("--quick") }
        for root in roots { args += ["--root", root] }
        if let rules { args += ["--rules", rules] }
        let data = try await Engine.run(args)
        let updated = try Report.parse(data)
        report = updated
        plan = nil
        notes = [:]
        try persist(data, name: "last.json")
        await updateWidget()
    }
    func updateWidget() async {
        guard let summary = report?.summary else { return }
        do {
            if ScanSummary.isConfigured {
                try await Task.detached(priority: .utility) { try summary.save() }.value
            }
            WidgetCenter.shared.reloadTimelines(ofKind: "QtCleanSummary")
        } catch { issue = "Отчёт готов. Общие настройки виджета недоступны." }
    }

    func preview(_ f: Finding) {
        guard let path = f.path, let kind = f.cleanup else { return }
        operation("Готовится план") {
            let bytes = try await Engine.run(["plan","--kind",kind,"--path",path,"--days",String(self.days)])
            self.plan = try JSONDecoder.wire.decode(Plan.self, from: bytes)
        }
    }

    func apply(_ selected: Plan) {
        guard plan?.token == selected.token else { return }
        plan = nil
        operation("Перемещение в Корзину", mayCancel: false) {
            let data = try await Engine.run(["apply","--kind",selected.kind,"--path",selected.root,"--days",String(selected.days),"--confirm",selected.token])
            let result = try JSONDecoder.wire.decode(Outcome.self, from: data)
            if !result.moved.isEmpty {
                self.receipt = result
                try self.persist(try JSONEncoder.wire.encode(result), name: "last-move.json")
            }
            self.message = "Перемещено в Корзину: \(result.moved.count)." + (result.stopped.map { " Остановлено: \($0)" } ?? "")
            try await self.refresh()
        }
    }

    func scope() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.prompt = "Выбрать"
        if panel.runModal() == .OK { roots = panel.urls.map(\.path); preferences.set(roots, forKey: "roots") }
    }
    func defaultScope() { roots = []; preferences.removeObject(forKey: "roots") }
    func catalog() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        if panel.runModal() == .OK { rules = panel.url?.path; preferences.set(rules, forKey: "rules") }
    }
    func defaultCatalog() { rules = nil; preferences.removeObject(forKey: "rules") }

    func exportBrief(includeBranches: Bool) {
        guard let report else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "qtclean-review.json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do { try JSONEncoder.wire.encode(AgentBrief(report, includeBranches: includeBranches)).write(to: url, options: .atomic) }
        catch { issue = error.localizedDescription }
    }
    func importNotes() {
        guard let report else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            let data = try handle.read(upToCount: 1024 * 1024 + 1) ?? Data()
            let parsed = try Annotations.validate(data, for: report)
            try persist(try JSONEncoder.wire.encode(parsed), name: "notes.json")
            setNotes(parsed)
            message = "Загружено пометок: \(parsed.notes.count)."
        } catch { issue = error.localizedDescription }
    }
    private func setNotes(_ value: Annotations) { notes = Dictionary(uniqueKeysWithValues: value.notes.map { ($0.id, $0.text) }) }
    private func persist(_ data: Data, name: String) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let url = folder.appendingPathComponent(name)
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}
