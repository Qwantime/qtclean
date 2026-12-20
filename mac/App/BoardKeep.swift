import Foundation

/// What stands in for a whole project once it is gone: a snapshot into the archive, an export
/// the owner made, or nothing. Every plan of the whole project is asked with one, and its run
/// sends the same: the engine seals the choice into the plan's token.
extension Board {
  enum Keep: Equatable {
    case archive
    case nothing
    /// A `.qtclean.tar` by its full path.
    case export(String)

    /// `--keep archive`, `--keep none` or `--keep export:<file>`.
    var arguments: [String] {
      switch self {
      case .archive: ["--keep", "archive"]
      case .nothing: ["--keep", "none"]
      case .export(let file): ["--keep", "export:" + file]
      }
    }
    /// The plan's own word for the choice it was made for.
    var word: String {
      switch self {
      case .archive: "archive"
      case .nothing: "none"
      case .export: "export"
      }
    }
    /// The confirmation of the whole project names the choice.
    var confirmation: String {
      switch self {
      case .archive: "Убрать, сохранив снимок"
      case .export: "Убрать: выгрузка проверена"
      case .nothing: "Убрать без снимка"
      }
    }
  }

  /// The owner's choice at the top of the whole-project sheet: the plan is asked again for it.
  func setKeep(_ keep: Keep) {
    guard sheet?.kind == .whole, running == nil, sheet?.receipt == nil else { return }
    if case .export(let file) = keep { sheet?.file = file }
    sheet?.chosen = true
    guard sheet?.keep != keep else { return }
    sheet?.keep = keep
    ask()
  }
  /// Every plan says whether the archive is set up. A choice the owner did not make follows
  /// it: the snapshot when the archive is set up, nothing otherwise. The owner's own choice,
  /// made also while nobody knew, stays his.
  func follow(_ plan: TrimPlan) {
    guard let shown = sheet, shown.kind == .whole, let configured = plan.archive?.configured
    else { return }
    sheet?.configured = configured
    let fitting: Keep = configured ? .archive : .nothing
    guard !shown.chosen, shown.keep != fitting else { return }
    sheet?.keep = fitting
    // The plan on screen may have been asked for this very choice already.
    if shown.keptAsked != fitting { ask() }
  }
}
