import SwiftUI
import AppKit

@main
enum Launcher {
    @MainActor
    static func main() async {
        let mode = CommandLine.arguments.dropFirst().first
        if mode == "--verify-docker-operation" {
            do {
                guard CommandLine.arguments.count == 3 else { throw AppError("Нет доказательств объекта Docker.") }
                let response = try await AgentOperator.finalDocker(Data(CommandLine.arguments[2].utf8))
                FileHandle.standardOutput.write(response)
            } catch { FileHandle.standardError.write(Data(error.localizedDescription.utf8)); exit(1) }
            return
        }
        guard mode == "--scan-once" || mode == "--refresh-widget" else {
            QtCleanApp.main()
            return
        }
        let store = Store()
        do {
            if mode == "--scan-once" { try await store.refresh() }
            else { await store.updateWidget() }
            print("Находок: \(store.report?.findings.count ?? 0)")
            if let issue = store.issue { throw AppError(issue) }
        } catch {
            FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
            exit(1)
        }
    }
}

struct QtCleanApp: App {
    @StateObject private var store = Store()
    @NSApplicationDelegateAdaptor(Ending.self) private var ending
    var body: some Scene {
        Window("QtClean", id: "inventory") {
            Inventory(store: store)
                .onAppear { ending.store = store }
                .onOpenURL { url in
                    if url.scheme == "qtclean", url.host == "inventory" { NSApp.activate(ignoringOtherApps: true) }
                }
        }
        // The top bar of the window stands where the title bar was.
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1160, height: 740)
        .commands {
            CommandMenu("Проверка") {
                Button("Проверить Mac") { store.quick = false; store.scan() }.keyboardShortcut("r").disabled(store.busy != nil)
                Button("Быстрая сводка") { store.quick = true; store.scan() }.disabled(store.busy != nil)
            }
            // The walk through the projects: the next one that is not settled.
            CommandMenu("Проекты") {
                Button("Следующий проект") { store.walk() }.keyboardShortcut("]").disabled(store.report == nil)
                Button("Предыдущий проект") { store.walk(forward: false) }.keyboardShortcut("[").disabled(store.report == nil)
            }
        }
        Settings { SettingsView(store: store) }
        MenuBarExtra("QtClean", systemImage: "externaldrive.badge.checkmark") { MenuContents(store: store) }
    }
}
private struct MenuContents: View {
    @ObservedObject var store: Store
    @Environment(\.openWindow) private var open
    var body: some View {
        if let report = store.report {
            Text("Последняя проверка: \(report.date.stamp)")
            Text("Находок: \(report.findings.count)")
            Divider()
        }
        Button("Открыть QtClean") { open(id: "inventory"); NSApp.activate(ignoringOtherApps: true) }
        Button(store.busy ?? "Проверить Mac") { store.scan() }.disabled(store.busy != nil)
        Divider()
        Button("Завершить QtClean") { NSApp.terminate(nil) }
    }
}
