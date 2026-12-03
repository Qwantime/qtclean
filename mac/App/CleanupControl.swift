import AppKit
import SwiftUI

/// AppKit supplies checkbox tracking, Space activation, focus rings and VoiceOver.
struct CleanupControl: NSViewRepresentable {
  enum Kind {
    case checkbox(Bool)
    case confirmation(destructive: Bool)
  }
  let kind: Kind
  let title: String
  let identifier: String
  let enabled: Bool
  let action: () -> Void
  final class Coordinator: NSObject {
    var action: () -> Void
    init(_ action: @escaping () -> Void) { self.action = action }
    @objc func press() { action() }
  }
  func makeCoordinator() -> Coordinator { Coordinator(action) }
  func makeNSView(context: Context) -> NSButton {
    let button = NSButton()
    button.target = context.coordinator
    button.action = #selector(Coordinator.press)
    button.setContentHuggingPriority(.required, for: .horizontal)
    button.setContentCompressionResistancePriority(.required, for: .horizontal)
    switch kind {
    case .checkbox:
      button.setButtonType(.switch)
      button.controlSize = .regular
      button.title = ""
    case .confirmation:
      button.setButtonType(.momentaryPushIn)
      button.bezelStyle = .rounded
      button.controlSize = .large
      button.image = NSImage(systemSymbolName: "trash", accessibilityDescription: nil)
      button.imagePosition = .imageLeading
    }
    return button
  }
  func updateNSView(_ button: NSButton, context: Context) {
    context.coordinator.action = action
    button.identifier = NSUserInterfaceItemIdentifier(identifier)
    button.setAccessibilityIdentifier(identifier)
    button.setAccessibilityLabel(title)
    button.isEnabled = enabled
    switch kind {
    case .checkbox(let selected):
      button.state = selected ? .on : .off
    case .confirmation(let destructive):
      button.title = title
      button.bezelColor = destructive ? .systemRed : .systemTeal
    }
  }
  func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSButton, context: Context) -> CGSize? {
    nsView.fittingSize
  }
}
