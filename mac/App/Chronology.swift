import SwiftUI

struct Assessment: Codable {
  enum State: String, Codable, CaseIterable, Identifiable {
    case current, superseded, review
    var id: Self { self }
    var title: String {
      switch self {
      case .current: "Актуальные"
      case .superseded: "Устаревшие"
      case .review: "На проверку"
      }
    }
    var label: String {
      switch self {
      case .current: "Актуально"
      case .superseded: "Устарело"
      case .review: "На проверку"
      }
    }
    var icon: String {
      switch self {
      case .current: "checkmark.circle"
      case .superseded: "clock.arrow.circlepath"
      case .review: "magnifyingglass"
      }
    }
    var tint: Color {
      switch self {
      case .current: Theme.kelp
      case .superseded: Theme.amber
      case .review: Theme.spray
      }
    }
  }
  let state: State
  let at: Double?
  let reason: String
  static func date(_ time: Double?) -> String {
    guard let time, time > 0 else { return "Дата неизвестна" }
    return Date(timeIntervalSince1970: time).formatted(
      .dateTime.day().month(.abbreviated).year().locale(Locale(identifier: "ru_RU")))
  }
}
extension Date {
  /// A day and a time in the language of the interface.
  var stamp: String {
    formatted(
      Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: "ru_RU")))
  }
}
enum InventoryOrder: String, CaseIterable, Identifiable {
  case oldest, newest, largest
  var id: Self { self }
  var label: String {
    switch self {
    case .oldest: "Сначала старые"
    case .newest: "Сначала новые"
    case .largest: "По размеру"
    }
  }
  func before(
    _ a: Double?, _ b: Double?, _ bytesA: Int64?, _ bytesB: Int64?, _ idA: String, _ idB: String
  ) -> Bool {
    if self != .largest, a != b {
      guard let a else { return false }
      guard let b else { return true }
      return self == .oldest ? a < b : a > b
    }
    if bytesA != bytesB { return (bytesA ?? -1) > (bytesB ?? -1) }
    return idA < idB
  }
}
struct OrderPicker: View {
  @Binding var order: InventoryOrder
  var body: some View {
    Menu {
      Picker("Сортировка", selection: $order) {
        ForEach(InventoryOrder.allCases) { Text($0.label).tag($0) }
      }
    } label: {
      Label(order.label, systemImage: "arrow.up.arrow.down")
    }.quietMenu().accessibilityLabel("Сортировка · " + order.label)
  }
}
struct StatusLabel: View {
  let assessment: Assessment
  var body: some View {
    Label(assessment.state.label, systemImage: assessment.state.icon).font(Theme.label)
      .foregroundStyle(assessment.state.tint).lineLimit(1).help(assessment.reason)
  }
}
