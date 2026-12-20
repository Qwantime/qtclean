import AppKit

/// The quick clean: the ordinary junk of the home folder by group, as the engine's sweep
/// finds it, and what the owner ticked of it. Like the file searches it lives apart from the
/// inventory: a new check does not clear it, it only makes the next look due.
@MainActor
final class Sweep: ObservableObject {
  /// A group's tick: none, some or all of the rows it stands for.
  enum Tick { case empty, part, full }
  /// One line of the card: a group of the last sweep, or one the running sweep counts.
  struct Line: Identifiable {
    let id: String
    let group: SweepGroup?
    /// The size the engine reported for the group while the others are still counted.
    let counted: Int64?
    var title: String { group?.title ?? SweepGroup.title(id) }
    var counting: Bool { group == nil && counted == nil }
  }
  typealias Pick = (group: SweepGroup, row: SweepRow)
  /// What the press that opened the Trash's sheet sends: exactly these rows, and only while
  /// no other look arrived.
  struct Frozen {
    let rows: [Pick]
    let skipped: [String]
    let look: Int
    var ids: [String] { rows.map(\.row.id) }
  }

  @Published private(set) var groups: [SweepGroup]?
  /// The groups the running sweep finished, with their sizes.
  @Published private(set) var counted: [String: Int64] = [:]
  @Published private(set) var sweeping = false
  @Published private(set) var failure: String?
  @Published var ticked: Set<String> = []
  /// The engine's words when it refused a run.
  @Published var refusal: String?
  /// Why the Trash's sheet closed by itself, said once on the card.
  @Published var notice: String?
  /// The sheet that asks before the Trash is emptied.
  @Published var confirming = false
  @Published var frozen: Frozen?
  /// A run is under way: no look starts meanwhile.
  @Published var taking = false
  @Published private(set) var done: SweepDone?
  /// The group the page shows.
  @Published var focus: String?
  /// The list of what stayed after a run is open.
  @Published var unfold = false
  /// Space macOS frees by itself when the disk runs short, read with each sweep.
  @Published private(set) var purgeable: Int64?
  /// The owner let the automatic look into the folders macOS asks about.
  @Published private(set) var asked: Bool
  /// Looks that arrived. The sheet's rows belong to one of them.
  private(set) var looks = 0
  /// Bundle identifiers of the applications that ran at the last look or press, lowercased.
  var live: Set<String> = []
  /// What the owner ticked or unticked by hand, by each row's lasting key.
  var byHand: [String: Bool] = [:]
  /// When the row of each of the owner's unticks was last seen, by its lasting key. Kept in his
  /// defaults, so an untick outlives a relaunch; forgotten after thirty days unseen.
  var unticked: [String: Double] = [:]
  static let unticks = "sweepUnticked"
  /// Rows the owner ticked while they showed «приложение запущено».
  var consented: Set<String> = []
  private var at: Date?
  private var epoch: Int?
  private var work: Task<Void, Never>?
  /// Counts looks begun: a look whose number is no longer the last is dropped.
  private var number = 0
  private var apps: [String: SweepApp?] = [:]
  private let stream: Engine.Stream
  let world: SweepWorld
  private static let leave = "sweepAsked"

  init(stream: @escaping Engine.Stream, world: SweepWorld) {
    self.stream = stream
    self.world = world
    asked = world.memory?.bool(forKey: Self.leave) ?? false
    unticked = world.memory?.dictionary(forKey: Self.unticks) as? [String: Double] ?? [:]
    byHand = unticked.mapValues { _ in false }
  }

  /// A look is due when there was none, the last is ten minutes old, or the inventory
  /// started anew since it. None is due while a look or a run goes.
  func due(_ now: Date = Date(), epoch: Int) -> Bool {
    guard work == nil, !taking else { return false }
    guard let at, self.epoch == epoch else { return true }
    return now.timeIntervalSince(at) >= 600
  }
  /// Starts a look unless one runs; none starts during a run. It changes nothing on the disk.
  @discardableResult func begin(_ scope: [String], epoch: Int) -> Task<Void, Never>? {
    if let work { return work }
    guard !taking else { return nil }
    number += 1
    let mine = number
    sweeping = true
    failure = nil
    counted = [:]
    let task = Task { await self.read(scope, epoch: epoch, mine: mine) }
    work = task
    return task
  }
  func look(_ scope: [String], epoch: Int) async { await begin(scope, epoch: epoch)?.value }
  /// Drops a look in flight: a run is about to change what it would show.
  func halt() {
    work?.cancel()
    work = nil
    number += 1
    sweeping = false
    counted = [:]
  }
  /// The owner's «Проверить»: later looks read the folders macOS asks about too.
  func ask() {
    asked = true
    world.memory?.set(true, forKey: Self.leave)
  }
  private func read(_ scope: [String], epoch: Int, mine: Int) async {
    let result: Result<[SweepGroup], Error>
    do {
      let data = try await stream(["sweep"] + scope, nil) { line in
        Task { @MainActor [weak self] in self?.tally(line, mine: mine) }
      }
      let groups = try JSONDecoder.wire.decode(SweepBoard.self, from: data).groups
      guard !groups.isEmpty else { throw AppError("Ядро не назвало ни одной группы.") }
      result = .success(groups)
    } catch {
      result = .failure(error)
    }
    guard mine == number else { return }
    work = nil
    sweeping = false
    counted = [:]
    switch result {
    case .success(let groups): arrive(groups, epoch: epoch)
    case .failure(let error): failure = error.localizedDescription
    }
  }
  private func tally(_ line: Data, mine: Int) {
    guard mine == number, sweeping,
      let tally = try? JSONDecoder.wire.decode(SweepTally.self, from: line)
    else { return }
    counted[tally.group] = tally.bytes ?? 0
  }
  /// A look that lands closes the Trash's sheet: what it was opened for may be gone.
  private func arrive(_ groups: [SweepGroup], epoch: Int) {
    live = Self.lowered(world.running())
    self.groups = groups
    looks += 1
    if confirming {
      notice = "Список обновился, пока было открыто подтверждение. Проверьте выбор и нажмите ещё раз."
    }
    confirming = false
    frozen = nil
    remember(groups)
    ticked = choice(groups)
    purgeable = world.purgeable()
    at = Date()
    self.epoch = epoch
  }
  static func lowered(_ ids: Set<String>) -> Set<String> { Set(ids.map { $0.lowercased() }) }

  /// The look failed and nothing earlier is known: no figure can be said about what goes now.
  var blind: Bool { groups == nil && failure != nil && !sweeping }
  /// The card's lines: the groups of the last sweep, or, while one runs, every group with
  /// what it reported so far.
  var lines: [Line] {
    if let groups, !sweeping { return groups.map { Line(id: $0.id, group: $0, counted: nil) } }
    let known = SweepGroup.known.map(\.id)
    let ids = known + counted.keys.filter { !known.contains($0) }.sorted()
    return ids.map { Line(id: $0, group: nil, counted: counted[$0]) }
  }
  /// Groups a quiet look left unread.
  var unasked: [String] { (groups ?? []).filter(\.unasked).map(\.title) }

  /// The ticked rows with their groups, in the engine's order.
  var chosen: [Pick] {
    (groups ?? []).flatMap { group in
      group.rows.filter { ticked.contains($0.id) && can($0, in: group) }.map { (group, $0) }
    }
  }
  var take: [String] { chosen.map(\.row.id) }
  /// What the button frees at once: ticked caches, logs and the Trash itself.
  var now: Int64 { Self.bytes(chosen) { $0 != .trash } }
  /// What goes to the Trash: the owner's own files.
  var later: Int64 { Self.bytes(chosen) { $0 == .trash } }
  var picked: Int64 { now + later }
  static func bytes(_ picks: [Pick], _ way: (SweepGroup.Way) -> Bool) -> Int64 {
    picks.filter { $0.group.way.map(way) ?? false }.compactMap(\.row.bytes).reduce(0, +)
  }
  /// Everything the sweep found.
  var found: Int64 { (groups ?? []).compactMap(\.bytes).reduce(0, +) }
  /// What a group shows: the ticked part, or the whole group when nothing in it is ticked.
  /// Nil for a group with nothing in it and for a size the engine did not give.
  func shown(_ group: SweepGroup) -> Int64? {
    if group.rows.isEmpty && group.more == nil && (group.bytes ?? 0) == 0 { return nil }
    let on = group.rows.filter { ticked.contains($0.id) }
    if on.isEmpty { return group.bytes }
    let known = on.compactMap(\.bytes)
    return known.isEmpty ? nil : known.reduce(0, +)
  }
  /// A size, or a dash when there is none.
  static func size(_ bytes: Int64?) -> String { bytes.map(Finding.format) ?? "—" }

  /// The row's application runs, by the bundle identifier the engine gave.
  func running(_ row: SweepRow) -> Bool {
    row.bundle.map { live.contains($0.lowercased()) } ?? false
  }
  /// The quiet word a row carries before its path: why it stays, or what its application is
  /// doing. «Не установлено» is said only of an application's cache, never of macOS's own.
  func note(_ row: SweepRow, in group: SweepGroup) -> String? {
    if row.unasked { return "не проверялось" }
    if !row.free { return row.reason ?? "Ядро оставляет этот объект на месте." }
    if running(row) { return "приложение запущено" }
    guard group.id == "apps", let bundle = row.bundle,
      !bundle.lowercased().hasPrefix("com.apple."), owner(row) == nil
    else { return nil }
    return "приложение не установлено"
  }
  /// The installed application with this bundle identifier, asked of the system once.
  func app(_ bundle: String) -> SweepApp? {
    if let known = apps[bundle] { return known }
    let found = world.app(bundle)
    apps[bundle] = .some(found)
    return found
  }
  /// The application a row belongs to: the one of its bundle identifier, or the installed one
  /// a helper's identifier continues (`com.example.editor.ShipIt`), with the helper's word.
  func owner(_ row: SweepRow) -> (app: SweepApp, helper: String?)? {
    guard let bundle = row.bundle else { return nil }
    if let app = app(bundle) { return (app, nil) }
    var parts = bundle.split(separator: ".").map(String.init)
    let helper = parts.last
    while parts.count > 3 {
      parts.removeLast()
      if let app = app(parts.joined(separator: ".")) { return (app, helper) }
    }
    return nil
  }
  /// A row named after its application, a helper with the helper's word.
  func named(_ row: SweepRow) -> String? {
    guard let owner = owner(row) else { return nil }
    return owner.helper.map { owner.app.name + " · " + $0 } ?? owner.app.name
  }
  /// Each sentence of a place the engine could not read, with the groups it concerns and
  /// whether Full Disk Access would open it.
  var denials: [(groups: [String], sentence: String, privacy: Bool)] {
    var said: [(groups: [String], sentence: String, privacy: Bool)] = []
    for group in groups ?? [] {
      guard let sentence = group.denied else { continue }
      if let at = said.firstIndex(where: { $0.sentence == sentence && $0.privacy == group.privacy }) {
        said[at].groups.append(group.title)
      } else {
        said.append(([group.title], sentence, group.privacy))
      }
    }
    return said
  }

  /// The Trash's row when it is ticked: emptying cannot be undone and asks first.
  var emptying: SweepRow? { chosen.first { $0.group.way == .empty }?.row }
  /// The sheet's words, from the rows it was opened for.
  var warning: String {
    guard let row = frozen?.rows.first(where: { $0.group.way == .empty })?.row ?? emptying
    else { return "" }
    let count = Int(row.name) ?? 0
    return "Корзина будет очищена: " + Self.size(row.bytes) + ", \(count) "
      + numberWord(count, "объект", "объекта", "объектов") + ". Вернуть их будет нельзя."
  }
  func cancel() {
    confirming = false
    frozen = nil
  }

  /// Sends the ids on stdin of `sweep-apply`. The engine sweeps again and takes only its own
  /// free rows among them.
  func apply(_ ids: [String], scope: [String]) async throws -> SweepReceipt {
    let input = try JSONEncoder().encode(SweepTake(take: ids))
    let data = try await stream(["sweep-apply"] + scope, input) { _ in }
    return try JSONDecoder.wire.decode(SweepReceipt.self, from: data)
  }
  /// Words the receipt against the rows that were sent. The next look starts from the plain
  /// default again.
  func finish(_ receipt: SweepReceipt?, chosen: [Pick], skipped: [String]) {
    let freed =
      receipt.map {
        $0.freed ?? $0.deleted.compactMap(\.bytes).reduce(0, +) + ($0.emptied?.bytes ?? 0)
      } ?? 0
    let moved = Set(receipt?.moved.map(\.source) ?? [])
    // Nothing went: no byte was freed and nothing was moved.
    let nothing = freed == 0 && moved.isEmpty
    let paths = Dictionary(chosen.map { ($0.row.id, $0.row.path) }) { first, _ in first }
    done = SweepDone(
      freed: freed,
      gained: receipt?.gained,
      trashed: chosen.filter { moved.contains($0.row.path) }.compactMap(\.row.bytes).reduce(0, +),
      kept: (receipt?.kept ?? []).map { kept in
        let path = kept.path ?? kept.id.flatMap { paths[$0] }
        return SweepDone.Kept(
          what: path.map { ($0 as NSString).abbreviatingWithTildeInPath }
            ?? "Строка, которой больше нет", reason: kept.reason)
      }, skipped: skipped,
      docker: chosen.first { $0.group.id == "docker" }.flatMap { pick in
        receipt?.deleted.first { $0.id == pick.row.id }?.bytes
      }, nothing: nothing)
    refusal = nil
    unfold = nothing
    guard let receipt else { return }
    ticked = []
    // Only the hand ticks of rows that are gone are dropped: every untick stays.
    let deleted = Set(receipt.deleted.compactMap(\.path))
    let gone = Set(receipt.deleted.compactMap(\.id))
    let emptied = (receipt.emptied?.count ?? 0) > 0
    for pick in chosen
    where deleted.contains(pick.row.path) || gone.contains(pick.row.id)
      || moved.contains(pick.row.path)
      || (pick.group.way == .empty && emptied)
    {
      let key = Self.key(pick.row, in: pick.group)
      if byHand[key] == true { byHand[key] = nil }
      consented.remove(key)
    }
  }
  func forget() { done = nil }
}
