import AppKit
import SwiftUI

/// AppKit supplies checkbox tracking, Space activation, focus rings and VoiceOver. The
/// control draws itself in the theme.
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
  /// A checkbox that stands for some of a group: drawn with a dash.
  var mixed = false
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
  func makeNSView(context: Context) -> ThemedButton {
    let button = ThemedButton()
    button.target = context.coordinator
    button.action = #selector(Coordinator.press)
    button.isBordered = false
    button.setContentHuggingPriority(.required, for: .horizontal)
    button.setContentCompressionResistancePriority(.required, for: .horizontal)
    if case .checkbox = control.kind {
      button.setButtonType(.switch)
    } else {
      button.setButtonType(.momentaryPushIn)
    }
    return button
  }
  func updateNSView(_ button: ThemedButton, context: Context) {
    context.coordinator.action = control.action
    button.identifier = NSUserInterfaceItemIdentifier(control.identifier)
    button.setAccessibilityIdentifier(control.identifier)
    button.setAccessibilityLabel(control.title)
    button.isEnabled = context.environment.isEnabled && control.enabled
    button.kind = control.kind
    if case .checkbox(let selected) = control.kind {
      button.title = ""
      button.allowsMixedState = control.mixed
      button.state = control.mixed ? .mixed : selected ? .on : .off
    } else {
      button.title = control.title
    }
    button.invalidateIntrinsicContentSize()
    button.needsDisplay = true
  }
  func sizeThatFits(_ proposal: ProposedViewSize, nsView: ThemedButton, context: Context)
    -> CGSize?
  {
    let size = nsView.intrinsicContentSize
    if case .ask = control.kind {
      return CGSize(width: proposal.width ?? size.width, height: size.height)
    }
    return size
  }
}

/// One NSButton that paints the checkbox, the primary pill and the two quieter buttons.
final class ThemedButton: NSButton {
  var kind = InventoryControl.Kind.checkbox(false)
  private var hovering = false
  private var tracking: NSTrackingArea?

  private var symbol: String? {
    switch kind {
    case .checkbox: nil
    case .confirmation: "trash"
    case .proposal(let chosen): chosen ? "checkmark.circle.fill" : "checklist"
    case .ask: "arrow.up.circle.fill"
    }
  }
  private var height: CGFloat {
    if case .confirmation = kind { return Theme.Size.pill }
    return Theme.Size.control
  }
  private var label: NSAttributedString {
    NSAttributedString(
      string: title,
      // The same face as `Theme.action`.
      attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: ink])
  }
  private var ink: NSColor {
    guard isEnabled else { return Theme.murk.ns }
    switch kind {
    case .confirmation(let destructive): return (destructive ? Theme.abyss : Theme.foam).ns
    case .ask: return Theme.current.ns
    default: return Theme.foam.ns
    }
  }
  private var ground: NSColor {
    switch kind {
    case .checkbox: return .clear
    case .confirmation(let destructive):
      guard isEnabled else { return Theme.swell.opacity(0.6).ns }
      return (destructive ? Theme.coral : Theme.tide).ns
    case .proposal, .ask:
      return (hovering && isEnabled ? Theme.crest : Theme.swell).ns
    }
  }
  override var intrinsicContentSize: NSSize {
    if case .checkbox = kind { return NSSize(width: 18, height: 18) }
    let pad: CGFloat = { if case .confirmation = kind { return 16 } else { return 12 } }()
    return NSSize(width: (pad * 2 + 19 + label.size().width).rounded(.up), height: height)
  }
  override var isHighlighted: Bool { didSet { needsDisplay = true } }
  override var focusRingMaskBounds: NSRect { bounds }
  override func drawFocusRingMask() { outline.fill() }
  private var outline: NSBezierPath {
    if case .checkbox = kind {
      return NSBezierPath(
        roundedRect: bounds.insetBy(dx: 1, dy: 1), xRadius: Theme.Radius.pebble,
        yRadius: Theme.Radius.pebble)
    }
    let radius: CGFloat = {
      if case .confirmation = kind { return bounds.height / 2 } else { return Theme.Radius.stone }
    }()
    return NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius)
  }

  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    if let tracking { removeTrackingArea(tracking) }
    let area = NSTrackingArea(
      rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
      owner: self)
    addTrackingArea(area)
    tracking = area
  }
  override func mouseEntered(with event: NSEvent) {
    hovering = true
    needsDisplay = true
  }
  override func mouseExited(with event: NSEvent) {
    hovering = false
    needsDisplay = true
  }

  override func draw(_ dirtyRect: NSRect) {
    if isHighlighted, let context = NSGraphicsContext.current?.cgContext {
      // The press: the whole control sinks a little.
      context.translateBy(x: bounds.midX, y: bounds.midY)
      context.scaleBy(x: Theme.Motion.press, y: Theme.Motion.press)
      context.translateBy(x: -bounds.midX, y: -bounds.midY)
    }
    if case .checkbox = kind { return drawCheckbox() }
    ground.setFill()
    outline.fill()
    if hovering, isEnabled, case .confirmation = kind {
      Theme.sheen.ns.setFill()
      outline.fill()
    }
    // A one-point edge inside the shape: the stroke is clipped to it.
    (isEnabled ? Theme.glint : Theme.seam).ns.setStroke()
    let edge = outline
    NSGraphicsContext.saveGraphicsState()
    edge.addClip()
    edge.lineWidth = 2
    edge.stroke()
    NSGraphicsContext.restoreGraphicsState()

    let text = label
    let size = text.size()
    let glyph = symbol.flatMap {
      NSImage(systemSymbolName: $0, accessibilityDescription: nil)?.withSymbolConfiguration(
        NSImage.SymbolConfiguration(pointSize: 12, weight: .semibold).applying(
          .init(hierarchicalColor: ink)))
    }
    let glyphWidth: CGFloat = glyph == nil ? 0 : 19
    var x = ((bounds.width - glyphWidth - size.width) / 2).rounded()
    if let glyph {
      let box = glyph.size
      glyph.draw(
        in: NSRect(
          x: x, y: ((bounds.height - box.height) / 2).rounded(), width: box.width,
          height: box.height))
      x += glyphWidth
    }
    text.draw(at: NSPoint(x: x, y: ((bounds.height - size.height) / 2).rounded()))
  }
  private func drawCheckbox() {
    let box = outline
    if state != .off {
      (isEnabled ? Theme.tide : Theme.swell).ns.setFill()
      box.fill()
      let mark = NSBezierPath()
      if state == .mixed {
        mark.move(to: NSPoint(x: bounds.minX + 5, y: bounds.midY))
        mark.line(to: NSPoint(x: bounds.maxX - 5, y: bounds.midY))
      } else {
        mark.move(to: NSPoint(x: bounds.minX + 5, y: bounds.midY))
        mark.line(to: NSPoint(x: bounds.minX + 7.8, y: bounds.midY + (isFlipped ? 3 : -3)))
        mark.line(to: NSPoint(x: bounds.maxX - 4.8, y: bounds.midY + (isFlipped ? -3.4 : 3.4)))
      }
      mark.lineWidth = 1.8
      mark.lineCapStyle = .round
      mark.lineJoinStyle = .round
      (isEnabled ? Theme.foam : Theme.murk).ns.setStroke()
      mark.stroke()
    } else {
      (hovering && isEnabled ? Theme.swell : Theme.trench).ns.setFill()
      box.fill()
    }
    (state != .off ? Theme.glint : isEnabled ? Theme.murk : Theme.rim).ns.setStroke()
    box.lineWidth = 1
    box.stroke()
  }
}
