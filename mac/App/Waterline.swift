import SwiftUI

/// The disk as a body of water, in shares of its capacity.
struct Level: Equatable {
  /// Used space: how high the water stands.
  var water: Double
  /// Leftovers QtClean found: the sediment on the bottom.
  var sediment: Double
  /// The top of the sediment that can go right now.
  var ready: Double
  static let dry = Level(water: 0, sediment: 0, ready: 0)

  fileprivate typealias Pairs = AnimatablePair<Double, AnimatablePair<Double, Double>>
  fileprivate var pairs: Pairs {
    get { .init(water, .init(sediment, ready)) }
    set {
      self = Level(
        water: newValue.first, sediment: newValue.second.first, ready: newValue.second.second)
    }
  }
}

/// The cross-section of the disk: water up to the used share with a slow swell on its
/// surface, and the sediment of leftovers on the bottom with its bright top layer.
struct Tank: View, Animatable {
  var level: Level
  var scanning = false
  var nearlyFull = false
  @Environment(\.controlActiveState) private var window
  @Environment(\.accessibilityReduceMotion) private var reduce

  var animatableData: AnimatablePair<Double, AnimatablePair<Double, Double>> {
    get { level.pairs }
    set { level.pairs = newValue }
  }
  var body: some View {
    // The swell costs frames only while the owner can see it: the schedule stops when the
    // window is not key, and the view is gone from the tree on any other page.
    TimelineView(.animation(minimumInterval: 1.0 / 24, paused: reduce || window != .key)) {
      moment in
      Canvas { context, size in
        draw(&context, size, time: moment.date.timeIntervalSinceReferenceDate)
      }
    }
    .background(Theme.trench)
    .clipShape(RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
    .accessibilityHidden(true)
  }

  private func draw(_ context: inout GraphicsContext, _ size: CGSize, time: Double) {
    let width = size.width
    let height = size.height
    let surface = height * (1 - min(max(level.water, 0), 1))
    let bed = height * (1 - min(max(level.sediment, 0), level.water))
    defer {
      // The gauge on the wall of the tank: a mark for every tenth of the disk, longer at
      // the quarters.
      for tenth in 1...9 {
        let y = (height * Double(tenth) / 10).rounded()
        let long = tenth == 5
        context.fill(
          Path(CGRect(x: 0, y: y, width: long ? 14 : 7, height: 1)),
          with: .color(long ? Theme.glint : Theme.rim))
      }
    }
    guard level.water > 0 else { return }

    let far = swell(width, at: surface - 1.5, time: time * 0.7, shift: 2.1)
    context.fill(closed(far, width, height), with: .color(Theme.tide.opacity(0.30)))
    let near = swell(width, at: surface, time: time, shift: 0)
    let body = closed(near, width, height)
    context.fill(
      body,
      with: .linearGradient(
        Gradient(colors: [Theme.tide.opacity(0.78), Theme.tide.opacity(0.26)]),
        startPoint: CGPoint(x: 0, y: surface), endPoint: CGPoint(x: 0, y: height)))

    if scanning && !reduce {
      // The sonar: a soft band of light that crosses the water while a check runs.
      let band = 120.0
      let turn = (time / Theme.Motion.sonar).truncatingRemainder(dividingBy: 1)
      let x = turn * (width + band) - band
      var water = context
      water.clip(to: body)
      water.fill(
        Path(CGRect(x: x, y: 0, width: band, height: height)),
        with: .linearGradient(
          Gradient(colors: [.clear, Theme.current.opacity(0.30), .clear]),
          startPoint: CGPoint(x: x, y: 0), endPoint: CGPoint(x: x + band, y: 0)))
    }
    context.stroke(
      line(near), with: .color(nearlyFull ? Theme.coral : Theme.current),
      style: StrokeStyle(lineWidth: 1.5, lineCap: .round))

    guard level.sediment > 0 else { return }
    let dunes = stride(from: 0.0, through: width + 6, by: 6).map { (x: Double) -> CGPoint in
      let rise: Double = 1.6 * sin(x / 49 + 1.3) + sin(x / 15.5)
      return CGPoint(x: x, y: bed + rise)
    }
    context.fill(
      closed(dunes, width, height),
      with: .linearGradient(
        Gradient(colors: [Theme.sand, Theme.sand.opacity(0.62)]),
        startPoint: CGPoint(x: 0, y: bed), endPoint: CGPoint(x: 0, y: height)))
    if level.ready > 0 {
      // What can go now lies on top. Two points keep it visible when it is a sliver of the disk.
      let depth = max(2, height * level.ready)
      var layer = line(dunes)
      for point in dunes.reversed() { layer.addLine(to: CGPoint(x: point.x, y: point.y + depth)) }
      layer.closeSubpath()
      context.fill(layer, with: .color(Theme.shell))
    }
  }
  /// Two swells of different length that travel against each other.
  private func swell(_ width: Double, at y: Double, time: Double, shift: Double) -> [CGPoint] {
    let turn = 2 * Double.pi * time / Theme.Motion.wave
    return stride(from: 0.0, through: width + 6, by: 6).map { (x: Double) -> CGPoint in
      let long: Double = 2.2 * sin(x / 36 + turn + shift)
      let short: Double = 1.1 * sin(x / 19 - turn * 0.6 + shift * 2)
      return CGPoint(x: x, y: y + long + short)
    }
  }
  private func line(_ points: [CGPoint]) -> Path {
    var path = Path()
    path.addLines(points)
    return path
  }
  private func closed(_ points: [CGPoint], _ width: Double, _ height: Double) -> Path {
    var path = line(points)
    path.addLine(to: CGPoint(x: width + 6, y: height))
    path.addLine(to: CGPoint(x: 0, y: height))
    path.closeSubpath()
    return path
  }
}

/// The waterline as one thin line for the status deck: water, the sediment at its edge and
/// the free space after it.
struct Strand: View, Animatable {
  var level: Level
  var scanning = false
  @Environment(\.controlActiveState) private var window
  @Environment(\.accessibilityReduceMotion) private var reduce

  var animatableData: AnimatablePair<Double, AnimatablePair<Double, Double>> {
    get { level.pairs }
    set { level.pairs = newValue }
  }
  var body: some View {
    // Still water needs no frames. The schedule runs only for the sonar of a check.
    TimelineView(
      .animation(minimumInterval: 1.0 / 24, paused: !scanning || reduce || window != .key)
    ) { moment in
      Canvas { context, size in
        let width = size.width
        let height = size.height
        let shore = width * min(max(level.water, 0), 1)
        let bank = width * min(max(level.sediment, 0), level.water)
        context.clip(
          to: Path(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: height / 2))
        context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(Theme.trench))
        context.fill(
          Path(CGRect(x: 0, y: 0, width: shore, height: height)),
          with: .linearGradient(
            Gradient(colors: [Theme.tide.opacity(0.55), Theme.tide]), startPoint: .zero,
            endPoint: CGPoint(x: shore, y: 0)))
        context.fill(
          Path(CGRect(x: shore - bank, y: 0, width: bank, height: height)),
          with: .color(Theme.sand))
        if level.ready > 0 {
          let sliver = max(2, width * level.ready)
          context.fill(
            Path(CGRect(x: shore - sliver, y: 0, width: sliver, height: height)),
            with: .color(Theme.shell))
        }
        if scanning && !reduce {
          let band = 44.0
          let time = moment.date.timeIntervalSinceReferenceDate
          let turn = (time / Theme.Motion.sonar).truncatingRemainder(dividingBy: 1)
          let x = turn * (width + band) - band
          context.fill(
            Path(CGRect(x: x, y: 0, width: band, height: height)),
            with: .linearGradient(
              Gradient(colors: [.clear, Theme.current.opacity(0.8), .clear]),
              startPoint: CGPoint(x: x, y: 0), endPoint: CGPoint(x: x + band, y: 0)))
        }
      }
    }
    .frame(height: 6).capsuleEdge(Theme.seam).accessibilityHidden(true)
  }
}

/// The QtClean mark: a waterline with the layers under it. `scripts/icon.swift` draws the
/// same figure for the app icon.
struct Mark: View {
  var size: CGFloat = 24
  var body: some View {
    Canvas { context, box in
      let side = box.width
      let tile = Path(
        roundedRect: CGRect(origin: .zero, size: box), cornerRadius: side * 0.27,
        style: .continuous)
      context.clip(to: tile)
      context.fill(tile, with: .color(Theme.swell))
      let crest = stride(from: 0.0, through: 1.0001, by: 0.05).map { (step: Double) -> CGPoint in
        let lift: Double = 0.075 * sin(step * 2 * Double.pi + 0.6)
        return CGPoint(x: side * step, y: side * (0.40 - lift))
      }
      var water = Path()
      water.addLines(crest)
      water.addLine(to: CGPoint(x: side, y: side))
      water.addLine(to: CGPoint(x: 0, y: side))
      water.closeSubpath()
      context.fill(
        water,
        with: .linearGradient(
          Gradient(colors: [Theme.tide, Theme.tide.opacity(0.55)]),
          startPoint: CGPoint(x: 0, y: side * 0.35), endPoint: CGPoint(x: 0, y: side)))
      var surface = Path()
      surface.addLines(crest)
      context.stroke(
        surface, with: .color(Theme.current),
        style: StrokeStyle(lineWidth: max(1.5, side * 0.075), lineCap: .round))
      context.fill(
        Path(CGRect(x: 0, y: side * 0.80, width: side, height: side * 0.20)),
        with: .color(Theme.sand))
      context.fill(
        Path(CGRect(x: 0, y: side * 0.74, width: side, height: side * 0.06)),
        with: .color(Theme.shell))
    }
    .frame(width: size, height: size)
    .overlay(
      RoundedRectangle(cornerRadius: size * 0.27, style: .continuous).strokeBorder(Theme.rim)
    )
    .accessibilityHidden(true)
  }
}
