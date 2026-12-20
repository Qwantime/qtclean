import SwiftUI

/// What the last run did: what was deleted, what went to the Trash, and what stayed with the
/// engine's reason for each. A run that changed nothing says so, with the reasons open.
struct SweepDoneView: View {
  @ObservedObject var sweep: Sweep
  let done: SweepDone
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.two) {
        Image(systemName: done.nothing ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
          .foregroundStyle(done.nothing ? Theme.amber : Theme.kelp)
        Text(done.lines.joined(separator: " ")).font(Theme.body)
          .fixedSize(horizontal: false, vertical: true)
        Spacer(minLength: Theme.Fathom.two)
        Button {
          sweep.forget()
        } label: {
          Image(systemName: "xmark").font(.system(size: 10, weight: .semibold))
        }
        .buttonStyle(.plain).foregroundStyle(Theme.mist).help("Скрыть итог")
        .accessibilityLabel("Скрыть итог").accessibilityIdentifier("sweep-done-hide")
      }
      if !done.kept.isEmpty {
        Button {
          withAnimation(reduce ? nil : Theme.Motion.ebb) { sweep.unfold.toggle() }
        } label: {
          HStack(spacing: Theme.Fathom.one) {
            Text("Осталось на месте: \(done.kept.count)")
            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
              .rotationEffect(.degrees(sweep.unfold ? 90 : 0))
          }
          .font(Theme.note).foregroundStyle(Theme.amber).contentShape(Rectangle())
        }
        .buttonStyle(.plain).padding(.leading, Theme.Fathom.five)
        .accessibilityLabel("Осталось на месте: \(done.kept.count)")
        .accessibilityIdentifier("sweep-kept")
        if sweep.unfold {
          ForEach(done.kept.indices, id: \.self) { index in
            VStack(alignment: .leading, spacing: 1) {
              Text(done.kept[index].what).font(Theme.path).foregroundStyle(Theme.spray)
                .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
              Text(done.kept[index].reason).font(Theme.note).foregroundStyle(Theme.mist)
                .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.leading, Theme.Fathom.five).transition(.opacity)
          }
        }
      }
    }
    .padding(Theme.Fathom.three)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.stone))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.stone).strokeBorder(Theme.seam))
  }
}

/// Asks before the Trash is emptied: nothing in it can be brought back. The figures are those
/// of the look taken at the press, and «Очистить» sends exactly the rows the sheet was opened
/// for; it is off while the app is busy.
struct TrashSheet: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep

  var body: some View {
    let rows = sweep.frozen?.rows ?? []
    let others = Sweep.bytes(rows) { $0 == .delete }
    let later = Sweep.bytes(rows) { $0 == .trash }
    SheetFrame(title: "Очистить Корзину?", note: sweep.warning) {
      VStack(alignment: .leading, spacing: Theme.Fathom.one) {
        if others > 0 {
          Text("Вместе с ней удаляются кэши и журналы: " + Finding.format(others) + ".")
        }
        if later > 0 {
          Text("Ещё " + Finding.format(later) + " уйдёт в Корзину уже после очистки.")
        }
      }
      .font(Theme.body).foregroundStyle(Theme.spray)
      .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.three)
    } actions: {
      Spacer()
      Button("Отмена") { sweep.cancel() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
        .accessibilityIdentifier("sweep-cancel")
      Button("Очистить") { store.confirmSweep() }.buttonStyle(PillStyle(destructive: true))
        .keyboardShortcut(.defaultAction).disabled(store.busy != nil || sweep.taking)
        .accessibilityIdentifier("sweep-empty")
    }
    .frame(width: 480, height: 250)
  }
}

/// The Trash's sheet, attached once to the window that holds both the card and the page.
struct SweepSheet: ViewModifier {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep

  func body(content: Content) -> some View {
    content.sheet(
      isPresented: Binding(get: { sweep.confirming }, set: { if !$0 { sweep.cancel() } })
    ) { TrashSheet(store: store, sweep: sweep) }
  }
}

/// The deck on the quick clean's page: the disk, what is ticked of what was found, and the
/// same button as the card.
struct SweepDeck<Line: View>: View {
  @ObservedObject var store: Store
  @ObservedObject var sweep: Sweep
  @ViewBuilder let waterline: (Bool) -> Line

  var body: some View {
    HStack(spacing: Theme.Fathom.three) {
      ViewThatFits(in: .horizontal) {
        ForEach([2, 1, 0], id: \.self) { detail in
          HStack(spacing: Theme.Fathom.three) {
            if detail >= 1 {
              waterline(detail >= 2).frame(width: detail >= 2 ? 196 : 64)
              Rectangle().fill(Theme.rim).frame(width: 1, height: 30)
            }
            VStack(alignment: .leading, spacing: 1) {
              Sounding(bytes: sweep.groups == nil ? nil : sweep.picked, size: 26)
              Text("выбрано из " + Finding.format(sweep.found)).font(Theme.note)
                .foregroundStyle(Theme.mist).lineLimit(1)
              if sweep.beyond > 0 {
                Text(QuickClean.beyondLine(sweep.beyond)).font(Theme.note).monospacedDigit()
                  .foregroundStyle(Theme.amber).lineLimit(1)
              }
            }
            .fixedSize()
            Spacer(minLength: 0)
          }
        }
      }
      SweepButton(store: store, sweep: sweep, id: "sweep-free")
    }
  }
}
