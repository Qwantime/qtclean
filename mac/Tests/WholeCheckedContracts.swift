import AppKit
import PDFKit
import SwiftUI

extension NativeContracts {
  /// What a whole-project plan says of other projects' manifests: one quiet line of how many
  /// were searched, drawn below the cautions and above the steps, in words that agree with the
  /// number, with what the search missed; none when the plan does not say. Five long cautions
  /// wrap and scroll inside the sheet while its confirmation stays on screen. A step measured
  /// only in part is a size at least that large, and so is the sheet's total.
  @MainActor static func testWholeChecked(folder: URL) async throws {
    let fm = FileManager.default
    let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? fm.removeItem(at: temp) }
    let engine = TrimStub()
    let store = engine.store(temp)
    let board = store.board
    let harbor = store.index.projects.first { $0.id == "harbor" }!
    func shot(_ name: String) -> URL { folder.appendingPathComponent(name + ".png") }
    let tall = NSSize(width: 900, height: 1000)
    store.openBoard(harbor)
    try await settled(board)
    func whole() async throws -> TrimPlan {
      board.close()
      store.reviewWhole(harbor)
      try await until { board.sheet?.kind == .whole && board.sheet?.asking == false }
      guard let plan = board.sheet?.plan else { throw AppError("План проекта целиком не пришёл") }
      return plan
    }
    func sheet(_ size: NSSize) async throws -> PDFDocument {
      try await drawn(PlanSheet(store: store, board: board), size: size)
    }

    // The words agree with the number, and say what the search missed.
    let said: [(Int, Bool, Int, String)] = [
      (1, false, 0, "Зависимости: просмотрен 1 манифест других проектов."),
      (3, true, 0, "Зависимости: просмотрено 3 манифеста других проектов; опись охватила не все папки."),
      (530, true, 2, "Зависимости: просмотрено 530 манифестов других проектов; опись охватила не все папки; не прочитано: 2."),
      (530, false, 1, "Зависимости: просмотрено 530 манифестов других проектов; не прочитано: 1."),
      (11, false, 0, "Зависимости: просмотрено 11 манифестов других проектов."),
      (21, false, 0, "Зависимости: просмотрен 21 манифест других проектов."),
    ]
    for (count, partial, unread, line) in said {
      let checked = TrimPlan.Checked(manifests: count, unread: unread, partial: partial)
      guard PlanSheet.checked(checked) == line else {
        throw AppError("Строка о манифестах не та: \(PlanSheet.checked(checked) ?? "нет")")
      }
    }
    guard PlanSheet.checked(nil) == nil else { throw AppError("Строка о манифестах без поля") }

    // Drawn in the sheet: below the cautions, above the steps, once per plan that says it.
    let note =
      "Манифест \(TrimStub.home)/Work/atlas/package.json упоминает путь этого проекта."
    engine.wholeCautions = [note]
    for (count, partial, unread, line) in said.prefix(4) {
      engine.wholeChecked = ["manifests": count, "unread": unread, "partial": partial]
      let plan = try await whole()
      let text = try await sheet(tall)
      guard plan.checked?.manifests == count,
        let caution = top(of: "упоминает путь этого проекта", in: text),
        let checked = top(of: line, in: text), let steps = top(of: "Шаги по порядку", in: text),
        caution < checked, checked < steps
      else { throw AppError("Строка о манифестах не нарисована между заметками и шагами: \(line)") }
    }
    engine.wholeChecked = nil
    _ = try await whole()
    guard top(of: "Зависимости:", in: try await sheet(tall)) == nil else {
      throw AppError("Строка о манифестах нарисована без поля в плане")
    }

    // Five long cautions wrap above the steps; on the narrow sheet they scroll inside it and
    // the confirmation stays on screen and pressable.
    engine.wholeCautions = (1...5).map { n in
      "Путь этого проекта упомянут в \(TrimStub.home)/Work/atlas-\(n)/package.json: "
        + "«\"harbor-sdk\": \"file:../harbor/packages/sdk\"». Манифест разобран как текст, "
        + "поэтому зависимость не доказана, но проверьте её сами."
    }
    engine.wholeChecked = ["manifests": 530, "unread": 0, "partial": true]
    let plan = try await whole()
    let text = try await sheet(tall)
    guard plan.cautions.count == 5, plan.cautions.allSatisfy({ $0.count >= 190 }),
      let last = top(of: "atlas-5", in: text), let steps = top(of: "Шаги по порядку", in: text),
      last < steps
    else { throw AppError("Пять длинных заметок не встали над шагами") }
    try await render(
      PlanSheet(store: store, board: board), to: shot("whole-plan-cautions-five"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 600))
    try await render(
      PlanSheet(store: store, board: board), to: shot("whole-plan-cautions-five-narrow"),
      appearance: .darkAqua, size: NSSize(width: 560, height: 460))
    try await render(
      PlanSheet(store: store, board: board), to: shot("whole-plan-cautions-five-tall"),
      appearance: .darkAqua, size: NSSize(width: 620, height: 1000))
    let narrow = NSSize(width: 560, height: 460)
    let window = NSWindow(
      contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: narrow),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    let host = NSHostingView(rootView: PlanSheet(store: store, board: board))
    window.contentView = host
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    try await until { scrolls(in: host)?.documentView != nil }
    host.layoutSubtreeIfNeeded()
    // The confirmation is drawn inside the narrow sheet and may be pressed, while the plan
    // above it is taller than its place and scrolls.
    guard let shown = board.sheet else { throw AppError("Лист плана закрылся") }
    let title = PlanSheet.confirmation(shown)
    guard let scroll = scrolls(in: host), let content = scroll.documentView,
      content.frame.height > scroll.contentView.bounds.height,
      top(of: title, in: try await drawn(PlanSheet(store: store, board: board), size: narrow))
        != nil, board.sheet.map(board.canConfirm) == true, store.busy == nil
    else { throw AppError("Длинные заметки вытолкнули подтверждение из узкого листа") }

    // A step measured only in part is at least that large, and so is the total.
    engine.folderPartial = true
    let partly = try await whole()
    let size = Board.text(Board.Weight(bytes: 46_200_000_000, partial: true))
    let total = PlanSheet.totals(partly.cuts, weight: partly.weight)
    let drawnPartly = try await sheet(tall)
    guard partly.steps.last?.partial == true, size == "≥ " + Wording.size(46_200_000_000),
      partly.weight.partial, total.contains("≥ "), top(of: size, in: drawnPartly) != nil,
      top(of: total, in: drawnPartly) != nil
    else { throw AppError("Размер, измеренный не целиком, показан не нижней границей: \(total)") }
    board.close()
    (engine.folderPartial, engine.wholeCautions, engine.wholeChecked) = (false, nil, nil)
    try await testRetireCard(folder: folder)
    print(
      "A whole plan said in one quiet line how many manifests of other projects it searched and what the search missed, between its notes and its steps; five long notes scrolled inside the narrow sheet with its confirmation on screen; a step measured in part and the total read as at least that large."
    )
  }

  /// The agent's request to remove a whole project: the count of its steps weighs at least
  /// what it says when a step was measured only in part; how far other projects were searched
  /// is one quiet line between the cautions and the plan; five long cautions wrap and scroll
  /// with the plan while the answers stay in reach.
  @MainActor static func testRetireCard(folder: URL) async throws {
    func ask(cautions: [String], partial: Bool) throws -> AgentAsk {
      var folder: [String: Any] = [
        "kind": "folder", "name": "atlas", "path": "/Users/dev/Work/atlas",
        "bytes": 12_200_000_000, "effect": "В Корзину",
      ]
      if partial { folder["partial"] = true }
      let body: [String: Any] = [
        "id": "r", "kind": "retire", "tool": "retire",
        "detail":
          "1. Снимок проекта в архив.\n2. Удалить том atlas_search.\n3. Папку ~/Work/atlas в Корзину.",
        "items": [
          ["kind": "snapshot", "path": "/Users/dev/Backups/QtClean", "effect": "Снимок в архив"],
          [
            "kind": "volume", "name": "atlas_search", "bytes": 9_400_000_000,
            "effect": "Удалить том",
          ],
          folder,
        ],
        "stays": [[String: Any]](), "cautions": cautions,
        "checked": ["manifests": 530, "unread": 0, "partial": true],
      ]
      return try JSONDecoder().decode(
        AgentAsk.self, from: try JSONSerialization.data(withJSONObject: body))
    }
    let whole = Wording.size(21_600_000_000)
    let one = ["Манифест /Users/dev/Work/harbor/package.json упоминает путь этого проекта."]
    guard ApprovalCard.plan(try ask(cautions: one, partial: false).items ?? [])
      == "Шагов в плане: 3 · " + whole,
      ApprovalCard.plan(try ask(cautions: one, partial: true).items ?? [])
        == "Шагов в плане: 3 · ≥ " + whole
    else { throw AppError("Итог плана в карточке агента не стал нижней границей") }

    // One caution: it, the quiet line and the plan stand in that order.
    let short = try ask(cautions: one, partial: true)
    let line = PlanSheet.checked(short.checked) ?? ""
    let card = ApprovalCard(ask: short) { _, _ in }.frame(maxHeight: .infinity, alignment: .top)
      .nightWater(Theme.trench)
    let text = try await drawn(card, size: NSSize(width: 720, height: 380))
    guard short.checked?.manifests == 530, let caution = top(of: "упоминает путь", in: text),
      let checked = top(of: line, in: text), let plan = top(of: "1. Снимок проекта", in: text),
      caution < checked, checked < plan
    else { throw AppError("Строка о манифестах в карточке агента не на месте: \(line)") }

    // Five long cautions wrap and scroll with the plan; the answers are drawn in the card.
    let five = try ask(
      cautions: (1...5).map { n in
        "Путь этого проекта упомянут в /Users/dev/Work/harbor-\(n)/package.json: "
          + "«\"atlas-client\": \"file:../atlas/client\"». Манифест разобран как текст, "
          + "поэтому зависимость не доказана, но проверьте её сами."
      }, partial: true)
    let widths = [("approval-retire-cautions", 720.0), ("approval-retire-cautions-narrow", 494.0)]
    for (name, width) in widths {
      let card = ApprovalCard(ask: five) { _, _ in }.frame(maxHeight: .infinity, alignment: .top)
        .nightWater(Theme.trench)
      let size = NSSize(width: width, height: 380)
      try await render(
        card, to: folder.appendingPathComponent(name + ".png"), appearance: .darkAqua, size: size)
      let text = try await drawn(card, size: size)
      guard top(of: "harbor-1/package.json", in: text) != nil,
        top(of: "Убрать проект", in: text) != nil, top(of: "Отклонить", in: text) != nil
      else { throw AppError("Длинные заметки вытолкнули ответы из карточки агента: \(name)") }
    }
    print(
      "The agent's request to remove a whole project weighed at least its sum when a step was measured in part, said how far other projects were searched between its notes and its plan, and kept its answers in reach under five long notes."
    )
  }

  /// The first scroll view inside a view.
  @MainActor static func scrolls(in view: NSView) -> NSScrollView? {
    if let scroll = view as? NSScrollView { return scroll }
    for child in view.subviews { if let found = scrolls(in: child) { return found } }
    return nil
  }
}
