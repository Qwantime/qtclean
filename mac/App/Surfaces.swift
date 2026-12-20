import AppKit
import SwiftUI

/// Dresses the window a view sits in: dark controls, menus and sheets in any system
/// appearance, and a title bar of the same water.
private struct WindowDress: NSViewRepresentable {
  final class Probe: NSView {
    override func viewDidMoveToWindow() {
      guard let window else { return }
      window.appearance = NSAppearance(named: .darkAqua)
      window.titlebarAppearsTransparent = true
      window.backgroundColor = Theme.abyss.ns
    }
  }
  func makeNSView(context: Context) -> Probe { Probe() }
  func updateNSView(_ view: Probe, context: Context) {}
}

extension View {
  /// The one look of the app, whatever the system appearance. Every window root wears it.
  func nightWater(_ ground: Color = Theme.deep) -> some View {
    foregroundStyle(Theme.foam).tint(Theme.current).background(ground)
      .background(WindowDress()).environment(\.colorScheme, .dark)
  }
  /// A list row's ground: clear at rest, lifted under the pointer, swell when chosen.
  func rowGround(chosen: Bool = false, radius: CGFloat = Theme.Radius.stone) -> some View {
    modifier(RowGround(chosen: chosen, radius: radius))
  }
  /// A one-point edge inside a capsule. It is stroked wide and clipped: an inset capsule
  /// leaves stray marks at its ends.
  func capsuleEdge(_ color: Color) -> some View {
    overlay(Capsule().stroke(color, lineWidth: 2).clipShape(Capsule()))
  }
  /// A popover filled with raised water, arrow included.
  func popoverGround() -> some View {
    foregroundStyle(Theme.foam).background(Theme.swell.scaleEffect(1.6))
      .environment(\.colorScheme, .dark)
  }
}

private struct RowGround: ViewModifier {
  let chosen: Bool
  let radius: CGFloat
  @State private var hovering = false
  func body(content: Content) -> some View {
    content
      .background(
        chosen ? (hovering ? Theme.crest : Theme.swell) : Theme.swell.opacity(hovering ? 0.55 : 0),
        in: RoundedRectangle(cornerRadius: radius)
      )
      .onHover { hovering = $0 }
      .animation(Theme.Motion.hover, value: hovering)
  }
}

extension Category {
  var tone: Color {
    switch self {
    case .build: Theme.driftwood
    case .docker: Theme.surf
    case .worktrees: Theme.anemone
    case .packages: Theme.algae
    case .agents: Theme.dusk
    case .workspace: Theme.slate
    }
  }
}

/// A hairline between neighbours on one surface.
struct Seam: View {
  var body: some View { Rectangle().fill(Theme.seam).frame(height: 1) }
}

/// The quiet name of a group of rows.
struct SectionLabel: View {
  let text: String
  init(_ text: String) { self.text = text }
  var body: some View {
    Text(text.uppercased()).font(Theme.label).tracking(0.7).foregroundStyle(Theme.mist)
      .lineLimit(1)
  }
}

/// A category mark on a square of its own tint.
struct Tile: View {
  let icon: String
  let tint: Color
  var size: CGFloat = Theme.Size.tile
  var body: some View {
    Image(systemName: icon).font(.system(size: size * 0.46, weight: .medium))
      .foregroundStyle(tint).frame(width: size, height: size)
      .background(tint.opacity(0.15), in: RoundedRectangle(cornerRadius: size * 0.28))
  }
}

/// A measured size: a large rounded figure and a small unit.
struct Sounding: View {
  let bytes: Int64?
  var size: CGFloat = 26
  var tint: Color = Theme.foam
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let parts = Self.parts(bytes)
    HStack(alignment: .firstTextBaseline, spacing: size * 0.14) {
      Text(parts.figure).font(Theme.sounding(size))
        .tracking(size >= 26 ? Theme.tightening : 0)
        .contentTransition(reduce ? .identity : .numericText(value: Double(bytes ?? 0)))
      if !parts.unit.isEmpty {
        // The unit steps down the same scale as the figure.
        Text(parts.unit).font(
          .system(size: size >= 34 ? 16 : size >= 26 ? 13 : 11, weight: .medium)
        )
        .opacity(0.72)
      }
    }
    .foregroundStyle(tint).lineLimit(1).fixedSize()
    .animation(reduce ? nil : Theme.Motion.settle, value: bytes)
    .accessibilityElement(children: .combine)
  }
  /// "12,68 ГБ" as its figure and its unit.
  static func parts(_ bytes: Int64?) -> (figure: String, unit: String) {
    guard let bytes else { return ("—", "") }
    let text = Finding.format(bytes)
    guard let gap = text.rangeOfCharacter(from: .whitespaces, options: .backwards) else {
      return (text, "")
    }
    return (String(text[..<gap.lowerBound]), String(text[gap.upperBound...]))
  }
}

/// The body of every sheet: a title, the content and one row of actions.
struct SheetFrame<Content: View, Actions: View>: View {
  let title: String
  var note: String? = nil
  @ViewBuilder let content: Content
  @ViewBuilder let actions: Actions

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      VStack(alignment: .leading, spacing: Theme.Fathom.one) {
        Text(title).font(Theme.heading)
        if let note {
          Text(note).font(Theme.body).foregroundStyle(Theme.spray)
            .fixedSize(horizontal: false, vertical: true)
        }
      }
      .padding(.horizontal, Theme.Fathom.five).padding(.top, Theme.Fathom.four).padding(
        .bottom, Theme.Fathom.three)
      Seam()
      content.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      Seam()
      HStack(spacing: Theme.Fathom.two) { actions }
        .padding(.horizontal, Theme.Fathom.five).frame(height: 56).background(Theme.abyss)
    }
    .nightWater()
  }
}

/// An empty page or list: what is missing and what to do about it.
struct EmptyNote: View {
  let title: String
  let text: String
  var icon = "tray"
  var body: some View {
    VStack(spacing: Theme.Fathom.two) {
      Image(systemName: icon).font(.system(size: 26, weight: .light)).foregroundStyle(Theme.murk)
      Text(title).font(Theme.lead)
      Text(text).font(Theme.body).foregroundStyle(Theme.mist).multilineTextAlignment(.center)
        .frame(maxWidth: 360)
    }
    .padding(Theme.Fathom.six).frame(maxWidth: .infinity, maxHeight: .infinity)
  }
}
