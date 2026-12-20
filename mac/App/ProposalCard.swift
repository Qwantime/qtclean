import SwiftUI

/// What judges a project's board now: the agent's proposal while there is one and the owner
/// did not hide it, otherwise the quick look.
enum Judgement {
  case agent(AgentProposal, Proposal, stale: Bool)
  case glance(Glance.Card, Proposal?)
  /// What speaks through the rows, the chips and the groups: nothing while the card is stale.
  var proposal: Proposal? {
    switch self {
    case .agent(_, let proposal, let stale): stale ? nil : proposal
    case .glance(let card, let proposal): card.stale == nil ? proposal : nil
    }
  }
}

extension Store {
  func judgement(_ project: Project) -> Judgement? {
    let asks = terminals.asks
    if let given = asks.proposals[project.id], asks.hidden[project.id] != given,
      let desk = board.desks[project.id], desk.survey != nil
    {
      // A proposal holds for the scan of the survey on screen, or another of the same shape.
      let fresh =
        given.scan == desk.scan || (isCurrent(given.scan) && desk.scan.map(isCurrent) == true)
      return .agent(given, Proposal.agent(given, desk: desk), stale: !fresh)
    }
    return glance.cards[project.id].map { .glance($0, glance.proposal(project.id)) }
  }
}

/// The card at the top of the board: the quick look or the agent's proposal, «Принять
/// предложение» for its free rows, and a way to look deeper or to hide it.
struct BoardJudgement: View {
  @ObservedObject var store: Store
  @ObservedObject var board: Board
  let project: Project
  let judgement: Judgement
  let discuss: (TerminalDraft) -> Void
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    switch judgement {
    case .agent(let given, let proposal, let stale):
      ProposalCard(
        title: "Агент предлагает",
        status: stale ? "предложение к прежнему состоянию проекта" : nil,
        text: given.note, accept: accept(proposal, enabled: !stale),
        secondary: ("Скрыть", "agent-hide", { store.terminals.asks.hidden[project.id] = given }))
    case .glance(let card, let proposal):
      VStack(alignment: .leading, spacing: Theme.Fathom.two) {
        if let memory = card.memory {
          ProposalCard(
            title: "Быстрый разбор · " + memory.model + " · \(memory.shownSeconds) с",
            status: card.stale.map { card.asking ? $0 + ", обновляем" : $0 }, busy: card.asking,
            text: memory.answer.summary, look: memory.answer.look,
            accept: proposal.flatMap { accept($0, enabled: card.stale == nil) },
            secondary: (
              "Разобрать глубже", "glance-deeper", { discuss(.deeper(memory.answer.look)) }
            ),
            refresh: (
              "Обновить", !card.asking && store.boardIdle, { store.glance.refresh(project) }
            ))
        } else if card.asking {
          ProposalCard(
            title: "Быстрый разбор" + (card.model.map { " · " + $0 } ?? ""), busy: true,
            text: card.partial, waiting: "Модель смотрит проект…")
        }
        if let failure = card.failure, !card.asking {
          // The board works without the card: one quiet line, and the way to ask again.
          HStack(spacing: Theme.Fathom.three) {
            Label(failure, systemImage: "exclamationmark.triangle").font(Theme.note)
              .foregroundStyle(Theme.mist).lineLimit(2).textSelection(.enabled)
            Button("Повторить") { store.glance.refresh(project) }.buttonStyle(.quiet)
              .disabled(!store.boardIdle).accessibilityIdentifier("glance-again")
          }
        }
      }
    }
  }
  /// «Принять предложение» with what the press adds; «Предложение принято» once its free
  /// rows are all ticked.
  private func accept(_ proposal: Proposal, enabled: Bool) -> ProposalCard.Accept? {
    guard let desk = board.desks[project.id], !proposal.free(in: desk).isEmpty else { return nil }
    let adds = proposal.adds(in: desk)
    let weight = Board.suffix(Self.weight(adds, desk, board, project.id))
    return ProposalCard.Accept(
      title: adds.isEmpty ? "Предложение принято" : "Принять предложение" + weight,
      enabled: enabled && !adds.isEmpty && store.boardIdle, done: adds.isEmpty
    ) {
      withAnimation(reduce ? nil : Theme.Motion.ebb) { board.accept(adds, in: project.id) }
    }
  }
  /// What the rows a press adds weigh: a row inside another of them counts once, in it.
  static func weight(_ ids: [String], _ desk: Board.Desk, _ board: Board, _ project: String)
    -> Board.Weight
  {
    let all = Set(ids)
    return board.weigh(
      ids.filter { id in !desk.ancestors(id).contains(where: all.contains) }, in: project)
  }
}

/// One judgement on the board: who made it, what it says, its free rows to accept, and what
/// the owner may look at himself.
struct ProposalCard: View {
  struct Accept {
    let title: String
    let enabled: Bool
    /// Every free row of it is ticked.
    let done: Bool
    let action: () -> Void
  }
  let title: String
  var status: String? = nil
  var busy = false
  var text: String? = nil
  /// Said while nothing of the answer has arrived.
  var waiting: String? = nil
  var look: [String] = []
  var accept: Accept? = nil
  var secondary: (title: String, id: String, action: () -> Void)? = nil
  var refresh: (title: String, enabled: Bool, action: () -> Void)? = nil

  var body: some View {
    VStack(alignment: .leading, spacing: Theme.Fathom.two) {
      HStack(spacing: Theme.Fathom.two) {
        Image(systemName: "sparkles").font(.system(size: 12, weight: .medium))
          .foregroundStyle(Theme.current).accessibilityHidden(true)
        Text(title).font(Theme.strong).lineLimit(1)
        if let status {
          Text(status).font(Theme.note).foregroundStyle(Theme.amber).lineLimit(1)
        }
        if busy { ProgressView().controlSize(.small) }
        Spacer(minLength: Theme.Fathom.two)
        if let refresh {
          Button(refresh.title, action: refresh.action).buttonStyle(.quiet)
            .disabled(!refresh.enabled).accessibilityIdentifier("glance-refresh")
        }
      }
      if let text, !text.isEmpty {
        Text(text.glued).font(Theme.body).fixedSize(horizontal: false, vertical: true)
          .textSelection(.enabled)
      } else if let waiting {
        Text(waiting).font(Theme.body).foregroundStyle(Theme.mist)
      }
      if accept != nil || secondary != nil {
        HStack(spacing: Theme.Fathom.two) {
          if let accept {
            InventoryControl(
              kind: .proposal(accept.done),
              title: accept.title, identifier: "proposal-accept", enabled: accept.enabled,
              action: accept.action
            )
            .fixedSize()
          }
          if let secondary {
            Button(secondary.title, action: secondary.action).buttonStyle(.quiet)
              .accessibilityIdentifier(secondary.id)
          }
        }
        .padding(.top, Theme.Fathom.one)
      }
      if !look.isEmpty {
        VStack(alignment: .leading, spacing: Theme.Fathom.half) {
          Text("Посмотреть самому:").font(Theme.note).foregroundStyle(Theme.mist)
          ForEach(Array(look.enumerated()), id: \.offset) { _, item in
            HStack(alignment: .firstTextBaseline, spacing: Theme.Fathom.one) {
              Text("·")
              Text(item.glued).fixedSize(horizontal: false, vertical: true)
            }
            .font(Theme.note).foregroundStyle(Theme.spray)
          }
        }
        .padding(.top, Theme.Fathom.one)
      }
    }
    .padding(Theme.Fathom.three).frame(maxWidth: .infinity, alignment: .leading)
    .background(Theme.swell.opacity(0.55), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
  }
}

extension String {
  /// The model's text with each number kept on one line with its unit: «81 ГБ», «3 дня».
  var glued: String {
    replacingOccurrences(
      of: #"(\d) (?=[А-Яа-яЁё%])"#, with: "$1\u{00A0}", options: .regularExpression)
  }
}
