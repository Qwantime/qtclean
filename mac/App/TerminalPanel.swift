import QtbarTerminalKit
import SwiftUI

struct TerminalPanel: View {
  let store: Store
  let project: Project
  let compact: Bool
  @ObservedObject var terminals: ProjectTerminals
  @Binding var draft: String?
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
      HStack(spacing: 9) {
        Image(systemName: "terminal").foregroundStyle(Color(red: 0.55, green: 0.83, blue: 0.92))
        Text("Терминал проекта").font(.headline)
        Text("\(AgentClient.name) · \(AgentClient.model) · \(AgentClient.effort)").font(.caption.monospaced()).foregroundStyle(.white.opacity(0.69))
        Spacer()
        if !folded {
          if !compact {
            let docker = project.links.contains {
              store.index.items[$0.findingId]?.group == .docker
            }
            Button(docker ? "Разобрать Docker" : "Разобрать выбор") {
              draft =
                docker
                ? "Какие тома Docker связаны с проектом, кто ими пользуется и что можно уменьшить?"
                : "Что сейчас выбрано, почему это можно очистить и что останется?"
            }.font(.caption.weight(.medium)).foregroundStyle(.white.opacity(0.86))
              .disabled(workspace == nil)
          }
          Button {
            history = true
          } label: {
            Image(systemName: "text.bubble")
          }
          .help("Сохранённые диалоги проекта")
          Button {
            withAnimation(reduce ? nil : .smooth(duration: 0.2)) { expanded.toggle() }
          } label: {
            Image(
              systemName: expanded
                ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
          }
          .help(expanded ? "Уменьшить терминал" : "Развернуть терминал")
        }
        Button {
          withAnimation(reduce ? nil : .smooth(duration: 0.2)) { folded.toggle() }
        } label: {
          Image(systemName: folded ? "chevron.down" : "chevron.up")
        }
        .help(folded ? "Показать терминал" : "Свернуть терминал")
      }.buttonStyle(.plain).padding(.horizontal, 14).frame(height: 31)
        .background(.white.opacity(0.055))
      if !folded {
        ZStack(alignment: .topLeading) {
          if let workspace {
            // The screen stays under a notice: it holds the answer the owner came for.
            EmbeddedPane(pane: workspace.pane).id(workspace.socket)
            if let problem = terminals.problem { notice(problem) }
          } else if let problem = terminals.problem {
            VStack(alignment: .leading, spacing: 6) {
              Text(problem).font(.callout).lineLimit(2)
              Button("Подключить снова") { Task { await terminals.restart(project, store: store) } }
                .buttonStyle(.link).tint(.cyan)
            }.padding(12)
          } else {
            HStack {
              ProgressView().controlSize(.small)
              Text("Подключение к проекту…")
            }
            .font(.callout).padding(12)
          }
        }.frame(maxWidth: .infinity, alignment: .topLeading)
          .frame(height: expanded ? (compact ? 212 : 345) : (compact ? 84 : 114))
      }
      if let workspace, let ask = terminals.ask { approval(ask, workspace) }
    }.foregroundStyle(.white).background(
      Color(red: 22 / 255, green: 37 / 255, blue: 55 / 255),
      in: RoundedRectangle(cornerRadius: 11)
    ).clipShape(RoundedRectangle(cornerRadius: 11))
      .padding(.horizontal, 20).padding(.bottom, 8)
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
            pane.draft(question)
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
            withAnimation(reduce ? nil : .smooth(duration: 0.24)) { expanded = true }
          }
          if inConversation {
            terminals.pollAsk(workspace)
            if terminals.ask != nil && folded { folded = false }
            terminals.collectMoves(workspace, store: store)
            terminals.requestedReview(workspace, project: project, store: store)
            let stamp = try? inbox.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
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
      HStack(spacing: 10) {
        Image(systemName: "info.circle")
        Text(text).lineLimit(1)
        Spacer()
        Button("Диалоги") { history = true }
        Button("Новый диалог") { Task { await terminals.restart(project, store: store) } }
      }
      .font(.caption.weight(.medium)).buttonStyle(.link).tint(.cyan)
      .padding(.horizontal, 12).frame(height: 28)
      .background(Color(red: 12 / 255, green: 22 / 255, blue: 36 / 255).opacity(0.94))
    }
  }
  /// The exact request, shown until the owner answers. No key answers it by accident.
  fileprivate func approval(_ ask: AgentAsk, _ workspace: ProjectTerminals.Workspace) -> some View {
    let trash = ask.kind == "trash"
    return VStack(alignment: .leading, spacing: 8) {
      Label(
        trash ? "Агент просит убрать в Корзину" : "Агент просит выполнить команду",
        systemImage: trash ? "trash" : "terminal"
      ).font(.callout.weight(.semibold))
      ScrollView {
        Text(ask.detail).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }.frame(maxHeight: 92)
      if let note = ask.note, !note.isEmpty {
        Text(note).font(.caption).foregroundStyle(.white.opacity(0.75))
      }
      if ask.unlock == true {
        Label("Объект под замком. Агент снимет замок для этого переноса.", systemImage: "lock.open")
          .font(.caption).foregroundStyle(.orange)
      }
      ForEach(ask.cautions ?? [], id: \.self) { caution in
        Label(caution, systemImage: "exclamationmark.triangle").font(.caption)
          .foregroundStyle(.orange)
      }
      HStack(spacing: 10) {
        Button("Отклонить") { terminals.answer(workspace, allow: false) }
        Spacer()
        Button("Разрешать до конца диалога") {
          terminals.answer(workspace, allow: true, forConversation: true)
        }
        Button(trash ? "В Корзину" : "Разрешить") { terminals.answer(workspace, allow: true) }
          .buttonStyle(.borderedProminent).tint(Surface.teal)
      }.buttonStyle(.bordered).controlSize(.regular)
    }
    .padding(12).background(Color.orange.opacity(0.14))
    .transition(.opacity.combined(with: .move(edge: .bottom)))
  }
}
private struct EmbeddedPane: NSViewRepresentable {
  let pane: QtbarPane
  func makeNSView(context: Context) -> NSView { pane.view }
  func updateNSView(_ view: NSView, context: Context) {}
}
