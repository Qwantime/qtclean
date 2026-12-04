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
    return try await run(args, using: binary)
  }
  static func run(
    _ args: [String], using binary: URL, directory: URL? = nil, input: URL? = nil,
    environment: [String: String]? = nil, acceptingFailure: Bool = false
  ) async throws -> Data {
    let job = Job()
    return try await withTaskCancellationHandler {
      let data = try await Task.detached(priority: .userInitiated) { () throws -> Data in
        let task = Process()
        let output = Pipe()
        let errors = Pipe()
        task.executableURL = binary
        task.arguments = args
        task.currentDirectoryURL = directory
        if let environment { task.environment = environment }
        task.standardOutput = output
        task.standardError = errors
        let handle = try input.map(FileHandle.init(forReadingFrom:))
        defer { try? handle?.close() }
        task.standardInput = handle ?? FileHandle.nullDevice
        try job.start(task)
        // Drain the two independent pipes even if the engine fails during a scan.
        async let diagnostic = Task.detached { errors.fileHandleForReading.readDataToEndOfFile() }
          .value
        let bytes = output.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        let detail = await diagnostic
        // Claude Code reports a refused request on stdout and exits with a failure status.
        guard task.terminationStatus == 0 || acceptingFailure else {
          throw AppError(
            String(data: detail.prefix(4096), encoding: .utf8)?.trimmingCharacters(
              in: .whitespacesAndNewlines
            ).nonEmpty ?? "Проверка прервана.")
        }
        return bytes
      }.value
      try Task.checkCancellation()
      return data
    } onCancel: {
      job.cancel()
    }
  }
}
extension String { var nonEmpty: String? { isEmpty ? nil : self } }
