import AppKit
import SwiftUI

/// Deep water at night. Every colour, type style, radius, spacing step and curve of the app
/// and its widget is named here, and views use these names only.
enum Theme {
  // Depths. One hue; lightness rises toward the surface.
  /// Sidebar and status deck.
  static let abyss = Color(hex: 0x0E1530)
  /// Insets that receive content: search fields, the terminal, the empty part of the disk.
  static let trench = Color(hex: 0x16213F)
  /// The content base.
  static let deep = Color(hex: 0x1F2E55)
  /// Rows that are selected or raised.
  static let swell = Color(hex: 0x293B69)
  /// Hover and pressed controls.
  static let crest = Color(hex: 0x34497D)

  // Light on the water: primary text and its quieter tiers.
  static let foam = Color(hex: 0xEAF2FF)
  static let spray = foam.opacity(0.72)
  /// Metadata and section labels. Readable on abyss, trench and deep; rows on swell use spray.
  static let mist = foam.opacity(0.56)
  /// Disabled text and decoration.
  static let murk = foam.opacity(0.30)

  // Edges. Depth comes from tint and thin light, never from a shadow.
  static let seam = Color.white.opacity(0.06)
  static let rim = Color.white.opacity(0.10)
  static let glint = Color.white.opacity(0.18)
  /// The light a pointer brings to a filled control.
  static let sheen = Color.white.opacity(0.08)

  // Signals.
  /// The single accent: focus, links, live state, the agent.
  static let current = Color(hex: 0x4CC2FF)
  /// The fill of the one primary button and of what is chosen for it.
  static let tide = Color(hex: 0x2E62D9)
  /// Success and switches that are on.
  static let kelp = Color(hex: 0x3DD68C)
  static let amber = Color(hex: 0xFFB454)
  /// Destructive actions and a disk that is nearly full.
  static let coral = Color(hex: 0xFF6B6B)
  /// The sediment: leftovers QtClean found.
  static let sand = Color(hex: 0xE0B36A)
  /// The top layer of the sediment that can go right now.
  static let shell = Color(hex: 0xF7DFA8)

  // Category tiles keep a hue of their own, washed out to sit in the water.
  /// Builds.
  static let driftwood = Color(hex: 0xE2A96B)
  /// Docker.
  static let surf = Color(hex: 0x6FAEF7)
  /// Worktrees.
  static let anemone = Color(hex: 0xA996EC)
  /// Packages.
  static let algae = Color(hex: 0x5CCBC0)
  /// Agents.
  static let dusk = Color(hex: 0x8E9DF5)
  /// Project folders.
  static let slate = Color(hex: 0x9FB2D6)

  /// The sixteen colours of the embedded terminal in ANSI order: the trench, the signals,
  /// then their lighter twins.
  static let ansi = [
    trench, coral, kelp, amber, surf, anemone, current, Color(hex: 0xC9D6EA),
    Color(hex: 0x7F8FB0), Color(hex: 0xFF9A9A), Color(hex: 0x7BE8B2), shell, Color(hex: 0xA4C9FF),
    Color(hex: 0xC9BBF7), Color(hex: 0x9ADFFF), foam,
  ]

  // Type. 11 · 13 · 16 · 20 · 26 · 34. Rounded for numerals and page titles.
  /// A measured figure: sizes, counts, money. Tabular digits keep columns still.
  static func sounding(_ size: CGFloat, _ weight: Font.Weight = .semibold) -> Font {
    .system(size: size, weight: weight, design: .rounded).monospacedDigit()
  }
  static let title = Font.system(size: 26, weight: .semibold, design: .rounded)
  static let heading = Font.system(size: 20, weight: .semibold, design: .rounded)
  static let lead = Font.system(size: 16, weight: .medium)
  static let body = Font.system(size: 13)
  static let strong = Font.system(size: 13, weight: .medium)
  /// The label of a button that acts.
  static let action = Font.system(size: 13, weight: .semibold)
  /// The name of the app beside its mark.
  static let brand = Font.system(size: 16, weight: .semibold, design: .rounded)
  static let note = Font.system(size: 11)
  static let label = Font.system(size: 11, weight: .medium)
  static let path = Font.system(size: 11, design: .monospaced)
  /// Large rounded type sits tighter.
  static let tightening: CGFloat = -0.4

  enum Radius {
    /// Checkboxes and marks.
    static let pebble: CGFloat = 5
    /// Rows, fields and small controls.
    static let stone: CGFloat = 8
    /// Panels inside a page.
    static let slab: CGFloat = 12
  }

  /// Spacing on a four-point lead line.
  enum Fathom {
    static let half: CGFloat = 2
    static let one: CGFloat = 4
    static let two: CGFloat = 8
    static let three: CGFloat = 12
    static let four: CGFloat = 16
    /// The gutter of a page.
    static let five: CGFloat = 20
    static let six: CGFloat = 24
  }

  enum Size {
    static let sidebar: CGFloat = 232
    static let narrowSidebar: CGFloat = 196
    static let bar: CGFloat = 44
    static let deck: CGFloat = 64
    static let row: CGFloat = 44
    static let control: CGFloat = 28
    static let pill: CGFloat = 32
    static let tile: CGFloat = 28
  }

  enum Motion {
    /// Quick start, soft landing: hover, rows and panels.
    static func surface(_ seconds: Double) -> Animation {
      .timingCurve(0.23, 1, 0.32, 1, duration: seconds)
    }
    static let hover = surface(0.12)
    /// Rows leaving after a cleanup, panels folding.
    static let ebb = surface(0.22)
    /// Navigation and the sliding sidebar selection.
    static let glide = Animation.smooth(duration: 0.25)
    /// The water level finding its new height.
    static let settle = Animation.spring(response: 0.6, dampingFraction: 0.86)
    static let press: CGFloat = 0.97
    /// Seconds for one swell to cross its own length.
    static let wave: Double = 7
    /// Seconds for the sonar to cross the waterline.
    static let sonar: Double = 2.4
    /// The live dot of a running check breathes by opacity alone.
    static let breath = Animation.easeInOut(duration: 0.9).repeatForever(autoreverses: true)
    /// The tick of a quiet refresh: one ring leaves the dot for every pass of the sonar.
    static let ping = Animation.easeOut(duration: sonar).repeatForever(autoreverses: false)
  }
}

extension Color {
  init(hex: UInt32) {
    self.init(
      .sRGB, red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255,
      blue: Double(hex & 0xFF) / 255)
  }
  /// The same colour for AppKit drawing.
  var ns: NSColor { NSColor(self) }
  /// `#RRGGBB` for the terminal, which takes its theme as text.
  var web: String {
    let c = ns.usingColorSpace(.sRGB) ?? .black
    return String(
      format: "#%02X%02X%02X", Int((c.redComponent * 255).rounded()),
      Int((c.greenComponent * 255).rounded()), Int((c.blueComponent * 255).rounded()))
  }
}
