import Foundation

private final class Job: @unchecked Sendable {
  private let lock = NSLock()
  private var process: Process?
  private var cancelled = false
  /// The cancel found the process at work and ended it.
  private var interrupted = false

  func start(_ task: Process) throws {
    lock.lock()
    defer { lock.unlock() }
    if cancelled { throw CancellationError() }
    try task.run()
    process = task
  }
  func cancel() {
    lock.lock()
    cancelled = true
    let running = process.flatMap { $0.isRunning ? $0 : nil }
    running?.terminate()
    if running != nil { interrupted = true }
    lock.unlock()
    if let running { Job.note { $0.insert(running) } }
  }

  /// The engines asked to stop that have not ended yet. One lock at a time: never this one
  /// while a job's own is held.
  private static var asked: Set<Process> = []
  private static let askedLock = NSLock()
  private static func note(_ change: (inout Set<Process>) -> Void) {
    askedLock.lock()
    defer { askedLock.unlock() }
    change(&asked)
  }
  /// Whether the cancel ended the process, rather than the process ending by itself.
  func endedByCancel(_ task: Process) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return interrupted && !(task.terminationReason == .exit && task.terminationStatus == 0)
  }
  /// The process ended: it is no longer one to end outright.
  func ended() {
    lock.lock()
    let process = self.process
    lock.unlock()
    if let process { Job.note { $0.remove(process) } }
  }
  /// Ends outright every engine that was asked to stop and still runs.
  static func killAsked() {
    note { asked in
      for process in asked where process.isRunning { kill(process.processIdentifier, SIGKILL) }
      asked.removeAll()
    }
  }
}

enum Engine {
  static func run(_ args: [String]) async throws -> Data {
    guard let binary = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else {
      throw AppError("В комплекте приложения отсутствует Rust-ядро.")
    }
    return try await run(args, using: binary)
  }
  /// `line`, when given, gets each line of stdout as the engine prints it.
  static func run(
    _ args: [String], using binary: URL, directory: URL? = nil, input: URL? = nil,
    environment: [String: String]? = nil, acceptingFailure: Bool = false,
    line: (@Sendable (Data) -> Void)? = nil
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
        let bytes =
          line.map { Engine.read(output.fileHandleForReading, line: $0) }
          ?? output.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        job.ended()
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

  /// A long engine command. Every JSON line it writes to stderr arrives while it runs, and
  /// `input` is what it reads, of any length. Cancelling the task asks the engine to stop; what
  /// it printed on the way out, if it ended well, is still the answer.
  typealias Stream = (
    _ args: [String], _ input: Data?, _ line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data

  static func stream(
    _ args: [String], input: Data?, line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data {
    guard let binary = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else {
      throw AppError("В комплекте приложения отсутствует Rust-ядро.")
    }
    return try await stream(args, using: binary, input: input, line: line)
  }
  static func stream(
    _ args: [String], using binary: URL, input: Data?,
    line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data {
    let job = Job()
    return try await withTaskCancellationHandler {
      let data = try await Task.detached(priority: .userInitiated) { () throws -> Data in
        let task = Process()
        let output = Pipe()
        let errors = Pipe()
        let feed = Pipe()
        task.executableURL = binary
        task.arguments = args
        task.standardOutput = output
        task.standardError = errors
        if input == nil { task.standardInput = FileHandle.nullDevice } else {
          task.standardInput = feed
        }
        // A process that ends before it read its input must not take the app with it: a
        // write into its closed pipe fails instead of raising SIGPIPE.
        signal(SIGPIPE, SIG_IGN)
        try job.start(task)
        // The input may be large, such as a choice of a whole board: it is written beside the
        // reads, so that neither side waits for the other.
        let writer = input.map { input in
          Task.detached { () -> Bool in
            defer { try? feed.fileHandleForWriting.close() }
            do {
              try feed.fileHandleForWriting.write(contentsOf: input)
              return true
            } catch { return false }
          }
        }
        // Progress is JSON, one object per line. Anything else is what the engine says
        // about a failure.
        async let said = Task.detached { () -> Data in
          var rest = Data()
          var words = Data()
          func take(_ one: Data) {
            if one.first == UInt8(ascii: "{") { line(one) } else { words.append(one + [0x0A]) }
          }
          while true {
            let chunk = errors.fileHandleForReading.availableData
            if chunk.isEmpty { break }
            rest.append(chunk)
            while let end = rest.firstIndex(of: 0x0A) {
              take(Data(rest[..<end]))
              rest = Data(rest[(end + 1)...])
            }
          }
          if !rest.isEmpty { take(rest) }
          return words
        }.value
        let bytes = output.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        job.ended()
        let detail = await said
        let wrote = await writer?.value ?? true
        guard task.terminationStatus == 0 else {
          throw EngineRefusal(
            errorDescription: String(data: detail.suffix(4096), encoding: .utf8)?
              .trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty ?? "Операция прервана.",
            output: bytes)
        }
        // The engine closed its input before it read all of it: that is its refusal.
        guard wrote else { throw AppError("Ядро не приняло ввод целиком и ничего не сделало.") }
        return bytes
      }.value
      // A stop asks the engine to end; what it printed when it ended is still its answer, such
      // as the receipt of a run stopped between two steps.
      return data
    } onCancel: {
      job.cancel()
    }
  }
}
extension Engine {
  /// «Прервать сейчас»: every engine the app asked to stop that has not ended is ended outright.
  static func killStopped() { Job.killAsked() }

  /// A program that answers in lines of JSON on stdout, such as Claude Code's stream: each line
  /// arrives while it runs, and all of stdout is the answer whatever its exit status, since
  /// Claude Code reports a refused request there too. Cancelling the task ends the program;
  /// only a program the cancel ended is a cancellation, one that had finished is its answer.
  /// Unlike `runLines`, a failing exit status is no error here.
  static func lines(
    _ args: [String], using binary: URL, directory: URL, input: URL,
    environment: [String: String], line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data {
    let job = Job()
    return try await withTaskCancellationHandler {
      let data = try await Task.detached(priority: .userInitiated) { () throws -> (Data, Bool) in
        let task = Process()
        let output = Pipe()
        let errors = Pipe()
        task.executableURL = binary
        task.arguments = args
        task.currentDirectoryURL = directory
        task.environment = environment
        task.standardOutput = output
        task.standardError = errors
        let handle = try FileHandle(forReadingFrom: input)
        defer { try? handle.close() }
        task.standardInput = handle
        try job.start(task)
        async let ignored = Task.detached { errors.fileHandleForReading.readDataToEndOfFile() }
          .value
        let all = Engine.read(output.fileHandleForReading, line: line)
        task.waitUntilExit()
        let cut = job.endedByCancel(task)
        job.ended()
        _ = await ignored
        return (all, cut)
      }.value
      if data.1 { throw CancellationError() }
      return data.0
    } onCancel: {
      job.cancel()
    }
  }

  /// The engine's answer line by line as it prints it, such as `survey --both`: the survey
  /// first, then the text for a model. All of stdout is the answer, as for `run`.
  typealias Lines = (
    _ args: [String], _ line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data

  /// `run` of the bundled engine with its lines as they come: unlike `lines`, a failing exit
  /// status throws the engine's words, as `run` does.
  static func runLines(
    _ args: [String], line: @escaping @Sendable (Data) -> Void
  ) async throws -> Data {
    guard let binary = Bundle.main.url(forAuxiliaryExecutable: "qtclean-engine") else {
      throw AppError("В комплекте приложения отсутствует Rust-ядро.")
    }
    return try await run(args, using: binary, line: line)
  }

  /// All of a pipe, each of its lines handed to `line` as it arrives.
  private static func read(_ pipe: FileHandle, line: (Data) -> Void) -> Data {
    var all = Data()
    var rest = Data()
    while true {
      let chunk = pipe.availableData
      if chunk.isEmpty { break }
      all.append(chunk)
      rest.append(chunk)
      while let end = rest.firstIndex(of: 0x0A) {
        line(Data(rest[..<end]))
        rest = Data(rest[(end + 1)...])
      }
    }
    if !rest.isEmpty { line(rest) }
    return all
  }
}
extension String { var nonEmpty: String? { isEmpty ? nil : self } }
/// A long command that ended in failure: the engine's words, and what it printed on stdout
/// all the same, such as a record's answer that names the kind of failure.
struct EngineRefusal: LocalizedError {
  let errorDescription: String?
  let output: Data
}
