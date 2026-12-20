import SwiftUI

extension Store {
  /// The headless client reads these settings on every request. An open terminal keeps its
  /// agent, so the open project's terminal starts again with the new one.
  func chooseAgent(_ provider: AgentProvider, model: String?) {
    let defaults = UserDefaults.standard
    defaults.set(provider.rawValue, forKey: "agentProvider")
    defaults.set(model, forKey: "agentModel")
    objectWillChange.send()
    restartOpenTerminal()
  }
  /// Access reaches an open conversation through its desk file. Effort is fixed at launch.
  func tuneAgent(_ key: String, _ value: String, restart: Bool) {
    UserDefaults.standard.set(value, forKey: key)
    objectWillChange.send()
    if restart { restartOpenTerminal() }
  }
  private func restartOpenTerminal() {
    guard let open = terminals.current,
      let project = index.projects.first(where: { $0.id == open.project })
    else { return }
    Task { await terminals.restart(project, store: self) }
  }
}

struct AgentSettings: View {
  @ObservedObject var store: Store

  /// Claude's models by name, strongest first, then Codex.
  private var models: [(String, String)] {
    ["fable", "opus", "sonnet", "haiku"].map { ("claude/" + $0, $0) }
      + [("codex/" + AgentProvider.codex.defaultModel, "Codex")]
  }
  private var accessNote: String {
    switch AgentClient.access {
    case "read": "Агент смотрит и объясняет. Изменить или убрать он ничего не может."
    case "full": "Агент выполняет изменения сразу, не спрашивая."
    default: "Каждое изменение ждёт вашего ответа в терминале проекта."
    }
  }
  var body: some View {
    SettingGroup(title: "Агент") {
      SettingRow(
        title: "Модель",
        note:
          "Кто отвечает на вопросы и выполняет поручения. Через вашу подписку: модели Claude в Claude Code или Codex CLI (\(AgentProvider.codex.defaultModel)).",
        stacked: true
      ) {
        Segments(
          label: "Модель агента", options: models,
          selection: Binding(
            get: { AgentClient.provider.rawValue + "/" + AgentClient.model },
            set: { choice in
              let model = String(choice.split(separator: "/", maxSplits: 1).last ?? "")
              if choice.hasPrefix("codex/") {
                store.chooseAgent(.codex, model: nil)
              } else {
                store.chooseAgent(.claude, model: model)
              }
            }), stretch: true)
      }
      Seam()
      SettingRow(
        title: "Усилие",
        note:
          "Сколько модель рассуждает перед ответом. Выше: точнее и медленнее. Терминал открытого проекта начнёт новый диалог.",
        stacked: true
      ) {
        Segments(
          label: "Усилие агента",
          options: ["low", "medium", "high", "xhigh"].map { ($0, $0) },
          selection: Binding(
            get: { AgentClient.effort },
            set: { store.tuneAgent("agentEffort", $0, restart: true) }), stretch: true)
      }
      Seam()
      SettingRow(title: "Доступ", note: accessNote, stacked: true) {
        Segments(
          label: "Доступ агента",
          options: [
            ("read", "Только чтение"), ("ask", "С подтверждением"), ("full", "Без подтверждений"),
          ],
          selection: Binding(
            get: { AgentClient.access },
            set: { store.tuneAgent("agentAccess", $0, restart: false) }), stretch: true)
      }
      Seam()
      SettingRow(
        title: "Предлагать разбор при открытии проекта",
        note: "Один запрос к выбранной модели на проект, пока проект не изменился."
      ) {
        Toggle(
          "Предлагать разбор при открытии проекта",
          isOn: Binding(
            get: { Glance.on },
            set: {
              UserDefaults.standard.set($0, forKey: Glance.setting)
              store.glance.switched()
              store.objectWillChange.send()
            })
        )
        .labelsHidden().toggleStyle(.switch).tint(Theme.kelp).controlSize(.small)
        .accessibilityIdentifier("settings-glance")
      }
    }
  }
}
