import QtbarTerminalKit
import SwiftUI

struct TerminalPanel: View {
  let store: Store
  let project: Project
  let compact: Bool
  @ObservedObject var terminals: ProjectTerminals
  @ObservedObject var asks: AgentAsks
  @Binding var draft: TerminalDraft?
  @State private var expanded = false
  @State private var folded = false
  @State private var history = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  private var workspace: ProjectTerminals.Workspace? {
    guard let current = terminals.current, current.project == project.id else { return nil }
    return current
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: Theme.Fathom.two) {
        Image(systemName: "terminal").font(.system(size: 12, weight: .medium))
          .foregroundStyle(Theme.current)
        Text("Терминал проекта").font(Theme.strong)
        Text("\(AgentClient.name) · \(AgentClient.model) · \(AgentClient.effort)")
          .font(Theme.path).foregroundStyle(Theme.mist).lineLimit(1)
        Spacer()
        if !folded {
          if !compact {
            let docker = project.links.contains {
              store.index.items[$0.findingId]?.group == .docker
            }
            Button(docker ? "Разобрать Docker" : "Разобрать выбор") {
              draft = TerminalDraft(
                text: docker
                  ? "Какие тома Docker связаны с проектом, кто ими пользуется и что можно уменьшить?"
                  : "Что сейчас выбрано, почему это можно очистить и что останется?")
            }
            .buttonStyle(.plain).font(Theme.strong)
            .foregroundStyle(workspace == nil ? Theme.murk : Theme.current)
            .disabled(workspace == nil)
          }
          TerminalCommands(enabled: workspace != nil) { draft = $0 }
          Button {
            history = true
          } label: {
            Image(systemName: "text.bubble")
          }
          .buttonStyle(.icon).help("Сохранённые диалоги проекта")
          .accessibilityLabel("Сохранённые диалоги проекта")
          Button {
            withAnimation(reduce ? nil : Theme.Motion.ebb) { expanded.toggle() }
          } label: {
            Image(
              systemName: expanded
                ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
          }
          .buttonStyle(.icon).help(expanded ? "Уменьшить терминал" : "Развернуть терминал")
          .accessibilityLabel(expanded ? "Уменьшить терминал" : "Развернуть терминал")
        }
        Button {
          withAnimation(reduce ? nil : Theme.Motion.ebb) { folded.toggle() }
        } label: {
          Image(systemName: folded ? "chevron.down" : "chevron.up")
        }
        .buttonStyle(.icon).help(folded ? "Показать терминал" : "Свернуть терминал")
        .accessibilityLabel(folded ? "Показать терминал" : "Свернуть терминал")
      }
      .padding(.leading, Theme.Fathom.three).padding(.trailing, Theme.Fathom.two).frame(height: 32)
      .background(Theme.abyss.opacity(0.6))
      if !folded {
        ZStack(alignment: .topLeading) {
          if let workspace {
            // The screen stays under a notice: it holds the answer the owner came for.
            EmbeddedPane(pane: workspace.pane).id(workspace.socket)
            if let problem = terminals.problem { notice(problem) }
          } else if let problem = terminals.problem {
            VStack(alignment: .leading, spacing: Theme.Fathom.two) {
              Text(problem).font(Theme.body).foregroundStyle(Theme.spray).lineLimit(2)
              Button("Подключить снова") { Task { await terminals.restart(project, store: store) } }
                .buttonStyle(.inline)
            }.padding(Theme.Fathom.three)
          } else {
            HStack {
              ProgressView().controlSize(.small)
              Text("Подключение к проекту…")
            }
            .font(Theme.body).foregroundStyle(Theme.spray).padding(Theme.Fathom.three)
          }
        }.frame(maxWidth: .infinity, alignment: .topLeading)
          .frame(height: expanded ? (compact ? 212 : 345) : (compact ? 84 : 114))
      }
      // The card belongs to the terminal that asked, never to the one that happens to be open.
      if let workspace, let asked = asks.waiting[project.id], asked.desk == workspace.desk {
        ApprovalCard(ask: asked.request, root: project.path) { allow, forConversation in
          asks.answer(
            project.id, id: asked.request.id, allow: allow, forConversation: forConversation)
        }
      }
    }
    .background(Theme.trench, in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .clipShape(RoundedRectangle(cornerRadius: Theme.Radius.slab))
    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.rim))
    .padding(.horizontal, Theme.Fathom.five).padding(.vertical, Theme.Fathom.two)
    .task(id: project.id + (store.report == nil ? "" : "+")) {
      await terminals.activate(project, store: store)
    }
    .sheet(isPresented: $history) {
      DialogHistory(project: project, folder: store.folder)
    }
    .task(id: draft) {
      guard let question = draft else { return }
      folded = false
      for _ in 0..<100 {
        if let pane = workspace?.pane, pane.attached {
          question.deliver(to: pane)
          draft = nil
          return
        }
        do { try await Task.sleep(for: .milliseconds(35)) } catch { return }
      }
    }
    .task(id: workspace?.socket) {
      guard let workspace else { return }
      let started = workspace.dir.appendingPathComponent("desk.started")
      let inbox = store.folder.appendingPathComponent("Proposals")
      var inConversation = false
      var lastChange: Date?
      while !Task.isCancelled {
        if !inConversation, FileManager.default.fileExists(atPath: started.path) {
          inConversation = true
          withAnimation(reduce ? nil : Theme.Motion.ebb) { expanded = true }
        }
        if inConversation {
          if asks.waiting[project.id] != nil && folded { folded = false }
          terminals.collectMoves(workspace, store: store)
          terminals.requestedReview(workspace, project: project, store: store)
          let stamp = try? inbox.resourceValues(forKeys: [.contentModificationDateKey])
            .contentModificationDate
          if stamp != lastChange {
            lastChange = stamp
            store.checkInbox()
          }
        }
        do { try await Task.sleep(for: .milliseconds(inConversation ? 350 : 1000)) } catch {
          return
        }
      }
    }
  }
}
extension TerminalPanel {
  /// The dialog ended or the pane is reconnecting. The last screen stays readable above.
  fileprivate func notice(_ text: String) -> some View {
    VStack {
      Spacer(minLength: 0)
      HStack(spacing: Theme.Fathom.three) {
        Image(systemName: "info.circle").foregroundStyle(Theme.amber)
        Text(text).lineLimit(1)
        Spacer()
        Button("Диалоги") { history = true }
        Button("Новый диалог") { Task { await terminals.restart(project, store: store) } }
      }
      .font(Theme.label).buttonStyle(.inline)
      .padding(.horizontal, Theme.Fathom.three).frame(height: 28)
      .background(Theme.abyss.opacity(0.94))
    }
  }
}
private struct EmbeddedPane: NSViewRepresentable {
  let pane: QtbarPane
  func makeNSView(context: Context) -> NSView { pane.view }
  func updateNSView(_ view: NSView, context: Context) {}
}
