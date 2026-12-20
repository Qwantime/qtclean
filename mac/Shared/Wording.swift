import Foundation

/// The interface speaks Russian whatever the system language is. Sizes, dates and money in
/// the app and its widget are worded here.
enum Wording {
    static let locale = Locale(identifier: "ru_RU")

    /// A size as Finder counts it: "12,68 ГБ".
    static func size(_ bytes: Int64) -> String {
        bytes.formatted(.byteCount(style: .file, spellsOutZero: false).locale(locale))
    }
}

extension Date {
    /// A day and a time: "6 дек. 2026 г., 20:11".
    var stamp: String {
        formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Wording.locale))
    }
}
