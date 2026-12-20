import AppKit
import QtbarTerminalKit
import SwiftUI

/// A draft for a project's terminal: the text put into its line, in place of what was typed
/// there when `replace`, and sent at once when `send`.
struct TerminalDraft: Equatable {
  let text: String
  var send = false
  var replace = false
  /// Each draft is its own, also when its text repeats.
  let id = UUID()

  /// «Разобрать глубже» of the quick look: what it left to the owner, for the command `deep`,
  /// each item one line of at most 200 characters, joined into one.
  static func deeper(_ look: [String]) -> TerminalDraft {
    let items = look.map { $0.plain(200) }.filter { !$0.isEmpty }
    let head = "Разбери глубже то, что быстрый разбор оставил мне, по готовой команде deep"
    return TerminalDraft(
      text: items.isEmpty ? head + "." : head + ": " + items.joined(separator: "; "))
  }
  /// Puts the draft into the pane's line, clearing the line first when it replaces it, and,
  /// when it is to be sent, presses Return.
  @MainActor func deliver(to pane: QtbarPane) {
    // Ctrl-A goes to the start of the line, Ctrl-K takes everything after it.
    if replace {
      press(pane, "\u{01}", plain: "a", code: 0, control: true)
      press(pane, "\u{0B}", plain: "k", code: 40, control: true)
    }
    pane.draft(text)
    if send { press(pane, "\r", plain: "\r", code: 36, control: false) }
  }
  @MainActor private func press(
    _ pane: QtbarPane, _ typed: String, plain: String, code: UInt16, control: Bool
  ) {
    guard
      let key = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: control ? [.control] : [], timestamp: 0,
        windowNumber: pane.view.window?.windowNumber ?? 0, context: nil, characters: typed,
        charactersIgnoringModifiers: plain, isARepeat: false, keyCode: code)
    else { return }
    pane.view.keyDown(with: key)
  }
}

/// The ready-made commands of the agent, one press each: the draft names the command's
/// playbook and goes to the agent at once.
enum TerminalCommand: String, CaseIterable, Identifiable {
  case squeeze, code, worktrees, history, backups, deep
  var id: String { rawValue }
  var title: String {
    switch self {
    case .squeeze: "Сжать проект"
    case .code: "Оставить только код"
    case .worktrees: "Рабочие копии Git"
    case .history: "История Git"
    case .backups: "Резервные копии"
    case .deep: "Разобрать глубже"
    }
  }
  var draft: String {
    switch self {
    case .squeeze: "Сожми этот проект по готовой команде squeeze."
    case .code: "Оставь в проекте только код по готовой команде code-only."
    case .worktrees: "Убери рабочие копии Git, кроме основной, по готовой команде worktrees."
    case .history:
      "Разбери историю Git этого проекта по готовой команде history: что даст сжатие и что даст обрезка."
    case .backups: "Найди лишние резервные копии по готовой команде backups."
    case .deep: "Разбери глубже то, что быстрый разбор оставил мне, по готовой команде deep."
    }
  }
  /// The command in place of whatever was typed, sent at once.
  var order: TerminalDraft { TerminalDraft(text: draft, send: true, replace: true) }
}

/// «Команды» in the terminal's header, beside «Разобрать выбор».
struct TerminalCommands: View {
  let enabled: Bool
  let put: (TerminalDraft) -> Void

  var body: some View {
    Menu {
      ForEach(TerminalCommand.allCases) { command in
        Button(command.title) { put(command.order) }
          .accessibilityIdentifier("terminal-command-" + command.rawValue)
      }
    } label: {
      Text("Команды").font(Theme.strong)
    }
    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
    .tint(enabled ? Theme.current : Theme.murk).disabled(!enabled)
    .help("Готовые команды агента: каждая уходит в терминал сразу")
    .accessibilityLabel("Готовые команды агента").accessibilityIdentifier("terminal-commands")
  }
}
