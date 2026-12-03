import AppKit
import SwiftUI

/// AppKit supplies checkbox tracking, Space activation, focus rings and VoiceOver.
struct InventoryControl: View {
  enum Kind {
    case checkbox(Bool)
    case confirmation(destructive: Bool)
    case proposal(Bool)
    case ask
  }
  let kind: Kind
  let title: String
  let identifier: String
  let enabled: Bool
  let action: () -> Void
  var body: some View { NativeInventoryControl(control: self).disabled(!enabled) }
}

private struct NativeInventoryControl: NSViewRepresentable {
  let control: InventoryControl
  final class Coordinator: NSObject {
    var action: () -> Void
    init(_ action: @escaping () -> Void) { self.action = action }
    @objc func press() { action() }
  }
  func makeCoordinator() -> Coordinator { Coordinator(control.action) }
  func makeNSView(context: Context) -> NSButton {
    let button = NSButton()
    button.target = context.coordinator
    button.action = #selector(Coordinator.press)
    button.setContentHuggingPriority(.required, for: .horizontal)
    button.setContentCompressionResistancePriority(.required, for: .horizontal)
    switch control.kind {
    case .checkbox:
      button.setButtonType(.switch)
      button.controlSize = .regular
      button.title = ""
    case .confirmation, .ask, .proposal:
      button.setButtonType(.momentaryPushIn)
      button.bezelStyle = .rounded
      button.controlSize = .large
      button.imagePosition = .imageLeading
    }
    return button
  }
  func updateNSView(_ button: NSButton, context: Context) {
    context.coordinator.action = control.action
    button.identifier = NSUserInterfaceItemIdentifier(control.identifier)
    button.setAccessibilityIdentifier(control.identifier)
    button.setAccessibilityLabel(control.title)
    button.isEnabled = context.environment.isEnabled && control.enabled
    switch control.kind {
    case .checkbox(let selected):
      button.state = selected ? .on : .off
    case .confirmation(let destructive):
      button.title = control.title
      button.image = NSImage(systemSymbolName: "trash", accessibilityDescription: nil)
      button.bezelColor = button.isEnabled ? (destructive ? .systemRed : .systemTeal) : nil
    case .proposal(let selected):
      button.title = control.title
      button.image = NSImage(
        systemSymbolName: selected ? "checkmark.circle.fill" : "checklist",
        accessibilityDescription: nil)
      button.bezelColor = button.isEnabled ? .systemTeal : nil
    case .ask:
      button.title = control.title
      button.image = NSImage(
        systemSymbolName: "arrow.up.circle.fill", accessibilityDescription: nil)
      button.bezelColor = button.isEnabled ? .systemTeal : nil
    }
  }
  func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSButton, context: Context) -> CGSize? {
    let size = nsView.fittingSize
    if case .ask = control.kind {
      return CGSize(width: proposal.width ?? size.width, height: size.height)
    }
    return size
  }
}
