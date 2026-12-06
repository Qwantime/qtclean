import AppKit
import SwiftUI

extension NativeContracts {
  /// The dialog list reads only the newest journals, newest first.
  @MainActor static func testDialogJournals() throws {
    let fm = FileManager.default
    let folder = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: folder) }
    let home = folder.appendingPathComponent("Dialogs/atlas", isDirectory: true)
    try fm.createDirectory(at: home, withIntermediateDirectories: true)
    let extra = 3
    for number in 0..<(SavedDialog.shown + extra) {
      let at = 1_780_000_000 + number * 60
      let file = home.appendingPathComponent("dialog-\(number).jsonl")
      try Data(
        """
        {"kind":"dialog","at":\(at),"agent":"claude"}
        {"kind":"question","text":"Вопрос \(number)"}

        """.utf8
      ).write(to: file)
      try fm.setAttributes(
        [.modificationDate: Date(timeIntervalSince1970: Double(at))], ofItemAtPath: file.path)
    }
    let dialogs = SavedDialog.recent(in: folder, project: "atlas")
    precondition(
      dialogs.count == SavedDialog.shown
        && dialogs.first?.title == "Вопрос \(SavedDialog.shown + extra - 1)"
        && dialogs.last?.title == "Вопрос \(extra)",
      "Список диалогов должен читать только свежие журналы")
    print("The dialog list read the newest \(SavedDialog.shown) journals of \(SavedDialog.shown + extra).")
  }
}
