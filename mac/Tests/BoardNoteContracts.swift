import AppKit
import PDFKit
import SwiftUI

extension NativeContracts {
  /// What the board says beside the rows: the projects nested in the folder, which its survey
  /// did not count, in words that agree with the number, drawn on the board; and the notes of a
  /// whole-project plan drawn above its steps, as a trim plan's cautions stand, while a plan
  /// without them reads as before.
  @MainActor static func testBoardNotes(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    let store = engine.store(temp)
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func desk() -> Board.Desk { board.desks["harbor"] ?? Board.Desk() }
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }

    // The nested projects: one quiet line, its words agreeing with the number.
    let said = [
      1: "Внутри ещё 1 проект: он не посчитан.", 3: "Внутри ещё 3 проекта: они не посчитаны.",
      5: "Внутри ещё 5 проектов: они не посчитаны.",
      11: "Внутри ещё 11 проектов: они не посчитаны.",
      21: "Внутри ещё 21 проект: они не посчитаны.", 22: "Внутри ещё 22 проекта: они не посчитаны.",
    ]
    for (count, line) in said where BoardText.nested(count) != line {
      throw AppError("Строка о вложенных проектах не та: \(BoardText.nested(count) ?? "нет")")
    }
    let page = BoardPage(
      store: store, board: board, asks: store.terminals.asks, project: harbor, inspect: { _ in })
    let size = NSSize(width: 900, height: 600)
    store.openBoard(harbor)
    try await settled(board)
    guard desk().survey?.nested == nil, BoardText.nested(0) == nil,
      top(of: "Внутри ещё", in: try await drawn(page, size: size)) == nil
    else { throw AppError("Строка о вложенных проектах есть без них") }
    for count in [1, 3, 5] {
      engine.nested = count
      store.refreshBoard(harbor)
      try await until { desk().survey?.nested == count && !desk().reading }
      let line = said[count] ?? ""
      guard BoardText.nested(desk().survey?.nested) == line,
        top(of: line, in: try await drawn(page, size: size)) != nil
      else {
        throw AppError(
          "Разбор не показал вложенные проекты: \(String(describing: desk().survey?.nested))")
      }
      if count == 3 {
        try await render(
          Inventory(store: store, destination: .project("harbor")),
          to: shot("project-board-nested"), appearance: .darkAqua,
          size: NSSize(width: 1160, height: 740))
      }
    }
    engine.nested = nil

    // The whole-project plan: without notes it reads as before; with them they stand above
    // the steps in its sheet.
    func whole() async throws -> TrimPlan {
      store.reviewWhole(harbor)
      try await until { board.sheet?.kind == .whole && board.sheet?.asking == false }
      guard let plan = board.sheet?.plan else { throw AppError("План проекта целиком не пришёл") }
      return plan
    }
    guard try await whole().cautions.isEmpty else {
      throw AppError("План проекта целиком без заметок прочитан с ними")
    }
    board.close()
    let note =
      "Манифест в \(TrimStub.home)/Work/atlas не разбирается: зависимость от этого проекта проверена по его тексту."
    engine.wholeCautions = [note]
    let plan = try await whole()
    let sheet = try await drawn(
      PlanSheet(store: store, board: board), size: NSSize(width: 620, height: 600))
    guard plan.cautions == [note], !plan.steps.isEmpty, plan.token != nil,
      board.sheet.map(board.canConfirm) == true, let caution = top(of: "Манифест в", in: sheet),
      let steps = top(of: "Шаги по порядку", in: sheet), caution < steps
    else { throw AppError("Заметки плана проекта целиком показаны не так: \(plan.cautions)") }
    try await render(
      PlanSheet(store: store, board: board), to: shot("whole-plan-cautions"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 600))
    board.close()
    engine.wholeCautions = nil
    print(
      "The board said how many projects lie nested in the folder, in words that agree with the number, and a whole-project plan's notes stood above its steps."
    )
  }

  /// A view drawn off screen, read back as the text it draws.
  @MainActor static func drawn<V: View>(_ view: V, size: NSSize) async throws -> PDFDocument {
    let host = NSHostingView(rootView: view.environment(\.colorScheme, .dark))
    let window = NSWindow(
      contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.appearance = NSAppearance(named: .darkAqua)
    window.contentView = host
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await Task.sleep(for: .milliseconds(450))
    host.layoutSubtreeIfNeeded()
    guard let document = PDFDocument(data: host.dataWithPDF(inside: host.bounds)) else {
      throw AppError("Вид не отрисовался")
    }
    return document
  }
  /// How far from the top a drawn view shows `text`, `nil` when it does not show it.
  static func top(of text: String, in document: PDFDocument) -> CGFloat? {
    guard let page = document.page(at: 0),
      let found = document.findString(text, withOptions: [.caseInsensitive]).first
    else { return nil }
    return page.bounds(for: .mediaBox).maxY - found.bounds(for: page).maxY
  }
}
