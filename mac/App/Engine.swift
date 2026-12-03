import Foundation

private final class Job: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var cancelled = false

    func start(_ task: Process) throws {
        lock.lock()
        defer { lock.unlock() }
        if cancelled { throw CancellationError() }
        try task.run()
        process = task
    }
    func cancel() {
        lock.lock()
        defer { lock.unlock() }
        cancelled = true
        if let process, process.isRunning { process.terminate() }
    }
}

enum Engine {
    static func run(_ args: [String]) async throws -> Data {
        guard let binary = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else {
            throw AppError("В комплекте приложения отсутствует Rust-ядро.")
        }
        let job = Job()
        return try await withTaskCancellationHandler {
            let data = try await Task.detached(priority: .userInitiated) { () throws -> Data in
                let task = Process(), output = Pipe(), errors = Pipe()
                task.executableURL = binary
                task.arguments = args
                task.standardOutput = output
                task.standardError = errors
                task.standardInput = FileHandle.nullDevice
                try job.start(task)
                // Drain the two independent pipes even if the engine fails during a scan.
                async let diagnostic = Task.detached { errors.fileHandleForReading.readDataToEndOfFile() }.value
                let bytes = output.fileHandleForReading.readDataToEndOfFile()
                task.waitUntilExit()
                let detail = await diagnostic
                guard task.terminationStatus == 0 else {
                    throw AppError(String(data: detail.prefix(4096), encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty ?? "Проверка прервана.")
                }
                return bytes
            }.value
            try Task.checkCancellation()
            return data
        } onCancel: { job.cancel() }
    }
}
extension String { var nonEmpty: String? { isEmpty ? nil : self } }
