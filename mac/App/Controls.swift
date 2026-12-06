import SwiftUI

/// The one primary action of a place: a filled pill.
struct PillStyle: ButtonStyle {
  var destructive = false
  func makeBody(configuration: Configuration) -> some View {
    Face(configuration: configuration, destructive: destructive)
  }
  private struct Face: View {
    let configuration: Configuration
    let destructive: Bool
    @Environment(\.isEnabled) private var enabled
    @State private var hovering = false
    var body: some View {
      configuration.label.font(Theme.action).lineLimit(1)
        .foregroundStyle(enabled ? (destructive ? Theme.abyss : Theme.foam) : Theme.murk)
        .padding(.horizontal, Theme.Fathom.four).frame(height: Theme.Size.pill)
        .background(
          enabled ? (destructive ? Theme.coral : Theme.tide) : Theme.swell.opacity(0.6),
          in: Capsule()
        )
        .overlay(Capsule().fill(Theme.sheen.opacity(hovering && enabled ? 1 : 0)))
        .capsuleEdge(enabled ? Theme.glint : Theme.seam)
        .scaleEffect(configuration.isPressed ? Theme.Motion.press : 1)
        .onHover { hovering = $0 }
        .animation(Theme.Motion.hover, value: hovering)
        .animation(Theme.Motion.hover, value: configuration.isPressed)
    }
  }
}

/// A secondary action: raised water with a thin edge.
struct QuietStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }
  private struct Face: View {
    let configuration: Configuration
    @Environment(\.isEnabled) private var enabled
    @State private var hovering = false
    var body: some View {
      configuration.label.font(Theme.strong).lineLimit(1)
        .foregroundStyle(enabled ? Theme.foam : Theme.murk)
        .padding(.horizontal, Theme.Fathom.three).frame(height: Theme.Size.control)
        .background(
          hovering && enabled ? Theme.crest : Theme.swell,
          in: RoundedRectangle(cornerRadius: Theme.Radius.stone)
        )
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.rim))
        .scaleEffect(configuration.isPressed ? Theme.Motion.press : 1)
        .onHover { hovering = $0 }
        .animation(Theme.Motion.hover, value: hovering)
        .animation(Theme.Motion.hover, value: configuration.isPressed)
    }
  }
}

/// A symbol that acts: no ground until the pointer finds it.
struct IconStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }
  private struct Face: View {
    let configuration: Configuration
    @Environment(\.isEnabled) private var enabled
    @State private var hovering = false
    var body: some View {
      configuration.label.font(.system(size: 13, weight: .medium))
        .foregroundStyle(enabled ? (hovering ? Theme.foam : Theme.spray) : Theme.murk)
        .frame(width: Theme.Size.control, height: Theme.Size.control)
        .background(
          Theme.crest.opacity(hovering && enabled ? 1 : 0),
          in: RoundedRectangle(cornerRadius: Theme.Radius.stone)
        )
        .contentShape(Rectangle())
        .scaleEffect(configuration.isPressed ? Theme.Motion.press : 1)
        .onHover { hovering = $0 }
        .animation(Theme.Motion.hover, value: hovering)
    }
  }
}

/// An action inside a sentence or a list: the accent colour and nothing else.
struct InlineStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }
  private struct Face: View {
    let configuration: Configuration
    @Environment(\.isEnabled) private var enabled
    @State private var hovering = false
    var body: some View {
      configuration.label.foregroundStyle(enabled ? Theme.current : Theme.murk)
        .opacity(configuration.isPressed ? 0.6 : hovering ? 0.8 : 1)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .animation(Theme.Motion.hover, value: hovering)
    }
  }
}

extension ButtonStyle where Self == InlineStyle {
  static var inline: InlineStyle { InlineStyle() }
}
extension ButtonStyle where Self == PillStyle {
  static var pill: PillStyle { PillStyle() }
}
extension ButtonStyle where Self == QuietStyle {
  static var quiet: QuietStyle { QuietStyle() }
}
extension ButtonStyle where Self == IconStyle {
  static var icon: IconStyle { IconStyle() }
}

/// A choice between a few peers, set into the surface like a field.
struct Segments<Value: Hashable>: View {
  let label: String
  let options: [(Value, String)]
  @Binding var selection: Value
  var stretch = false
  @Namespace private var thumb
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    HStack(spacing: Theme.Fathom.half) {
      ForEach(options, id: \.0) { value, title in
        let active = value == selection
        Button {
          withAnimation(reduce ? nil : Theme.Motion.glide) { selection = value }
        } label: {
          Text(title).font(Theme.strong).lineLimit(1)
            .foregroundStyle(active ? Theme.foam : Theme.spray)
            .padding(.horizontal, Theme.Fathom.three).frame(height: 24)
            .frame(maxWidth: stretch ? .infinity : nil)
            .background {
              if active {
                // The thumb's corner is the track's corner less the gap between them.
                RoundedRectangle(cornerRadius: Theme.Radius.stone - Theme.Fathom.half)
                  .fill(Theme.swell)
                  .overlay(
                    RoundedRectangle(cornerRadius: Theme.Radius.stone - Theme.Fathom.half)
                      .strokeBorder(Theme.rim)
                  )
                  .matchedGeometryEffect(id: "thumb", in: thumb)
              }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
      }
    }
    .padding(Theme.Fathom.half)
    .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
    .accessibilityElement(children: .contain).accessibilityLabel(label)
  }
}

/// A search field set into the surface.
struct SearchInset: View {
  let hint: String
  @Binding var text: String

  var body: some View {
    HStack(spacing: Theme.Fathom.two) {
      Image(systemName: "magnifyingglass").font(.system(size: 12, weight: .medium))
        .foregroundStyle(Theme.mist)
      TextField("", text: $text, prompt: Text(hint).foregroundStyle(Theme.mist))
        .textFieldStyle(.plain).font(Theme.body).accessibilityLabel(hint)
      if !text.isEmpty {
        Button {
          text = ""
        } label: {
          Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.mist)
        }
        .buttonStyle(.plain).accessibilityLabel("Очистить поиск")
      }
    }
    .padding(.horizontal, Theme.Fathom.two).frame(height: Theme.Size.control)
    .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
  }
}

extension View {
  /// A menu trigger that sits in the surface like the other quiet controls.
  func quietMenu() -> some View {
    menuStyle(.borderlessButton).fixedSize().font(Theme.strong).tint(Theme.foam)
      .padding(.horizontal, Theme.Fathom.three).frame(height: Theme.Size.control)
      .background(Theme.swell, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
      .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.rim))
  }
}
