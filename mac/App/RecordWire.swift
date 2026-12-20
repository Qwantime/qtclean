import Foundation

/// `record --probe`: whether QtArchitect is found, where and which version, and QtClean's
/// folder for records and exports.
struct RecordProbe: Decodable, Equatable {
  var found: Bool
  var path, version: String?
  var folder: String?
  /// What of the saved settings could not be taken.
  var warning: String?
}

/// What `record` answers: QtArchitect's result with the file of the record, or a failure
/// with its kind and the engine's sentence for the owner.
struct RecordResult: Decodable, Equatable {
  struct Usage: Decodable, Equatable {
    var input, output, cacheRead, cacheWrite: Int?
    var costUsd, seconds: Double?
  }
  struct Failure: Decodable, Equatable {
    var kind, message: String?
  }
  var file, title, state, model: String?
  var cards, dropped, kept, assumed: Int?
  var partial: Bool?
  /// QtArchitect gave a ready answer from its cache rather than reading the project now.
  var cached: Bool?
  var usage: Usage?
  var error: Failure?
  var said: String?
  /// A sentence beside the result, such as an index that could not be read.
  var warning: String?
}

/// One line of QtArchitect's progress.
struct RecordStep: Decodable, Equatable {
  var t: Double?
  var event: String
  var text: String?
}

/// `records`: the records whose files still exist, newest first, and their folder.
struct RecordListing: Decodable, Equatable {
  struct Listed: Decodable, Equatable, Identifiable {
    var name, project, root, file: String
    var at: Double
    var title: String
    var state: String?
    var cards, kept, dropped: Int?
    var partial: Bool
    var model: String?
    var costUsd: Double?
    /// The project is in the inventory; `nil` when it was not asked.
    var inInventory: Bool?
    /// The file's disk did not answer: whether it is still there is not known.
    var unknown: Bool?
    var id: String { file }
  }
  var folder: String
  @Lenient var records: [Listed]
  var warning: String?
}

/// What the record's figures say, in the owner's words.
enum RecordWords {
  /// The state of the project as QtArchitect judged it; a word it does not know is not
  /// shown as it came.
  static func state(_ state: String?) -> String? {
    switch state {
    case nil: nil
    case "active": "в работе"
    case "paused": "на паузе"
    case "finished": "завершён"
    case "abandoned": "заброшен"
    case "unclear": "состояние неясно"
    default: "состояние не названо"
    }
  }
  /// Text from QtArchitect or the engine where one line is expected.
  static func line(_ text: String?) -> String? {
    text.map { $0.plain(200) }.flatMap { $0.isEmpty ? nil : $0 }
  }
  /// «30 утверждений со ссылками, отброшено 0», and the assumptions when there are any.
  static func statements(kept: Int?, dropped: Int?, assumed: Int?) -> String? {
    guard let kept else { return nil }
    var line =
      "\(kept) " + numberWord(kept, "утверждение", "утверждения", "утверждений")
      + " со ссылками, отброшено \(dropped ?? 0)"
    if let assumed, assumed > 0 { line += ", предположений: \(assumed)" }
    return line
  }
  static func cards(_ cards: Int?) -> String? {
    cards.map { "\($0) " + numberWord($0, "карточка", "карточки", "карточек") }
  }
  /// A step of the run as the sheet lists it; `nil` for a line it does not show.
  static func step(_ event: String) -> String? {
    switch event {
    case "scan": "Снимок проекта"
    case "git": "История Git"
    case "documents": "Документы и заметки"
    case "sessions": "Журналы сессий"
    case "cache": "Готовый ответ из кэша"
    case "agent", "tool", "waiting": "Модель читает"
    case "check": "Проверка ссылок"
    case "written": "Запись"
    default: nil
    }
  }
  /// Seconds as «35 с» or «2 мин 5 с».
  static func time(_ seconds: Double) -> String {
    let whole = max(0, Int(seconds.isFinite ? seconds.rounded() : 0))
    return whole < 60 ? "\(whole) с" : "\(whole / 60) мин \(whole % 60) с"
  }
}
