import SwiftUI

enum SettingsTab: String, CaseIterable, Identifiable {
  case general = "Общие"
  case agent = "Агент"
  case access = "Доступ"
  case archive = "Архив"
  case usage = "Расход"
  case data = "Данные"
  var id: Self { self }
  var icon: String {
    switch self {
    case .general: "slider.horizontal.3"
    case .agent: "text.bubble"
    case .access: "lock.shield"
    case .archive: "archivebox"
    case .usage: "chart.bar"
    case .data: "arrow.left.arrow.right"
    }
  }
}

/// The settings window: what used to hide in the «Параметры» menu, one tab per subject.
struct SettingsView: View {
  @ObservedObject var store: Store
  @State private var tab: SettingsTab
  @Namespace private var selection
  @Environment(\.accessibilityReduceMotion) private var reduce

  init(store: Store, tab: SettingsTab = .general) {
    self.store = store
    _tab = State(initialValue: tab)
  }
  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: Theme.Fathom.one) {
        ForEach(SettingsTab.allCases) { item in
          let active = item == tab
          Button {
            withAnimation(reduce ? nil : Theme.Motion.glide) { tab = item }
          } label: {
            VStack(spacing: Theme.Fathom.one) {
              Image(systemName: item.icon).font(.system(size: 15, weight: .medium))
                .foregroundStyle(active ? Theme.current : Theme.mist).frame(height: 18)
              Text(item.rawValue).font(Theme.label)
                .foregroundStyle(active ? Theme.foam : Theme.spray)
            }
            .frame(width: 84, height: 50)
            .background {
              if active {
                RoundedRectangle(cornerRadius: Theme.Radius.stone).fill(Theme.swell)
                  .matchedGeometryEffect(id: "tab", in: selection)
              }
            }
            .contentShape(Rectangle())
          }
          .buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
        }
      }
      .padding(.vertical, Theme.Fathom.two).frame(maxWidth: .infinity).background(Theme.abyss)
      Seam()
      ScrollView {
        Group {
          switch tab {
          case .general: GeneralSettings(store: store)
          case .agent: AgentSettings(store: store)
          case .access: AccessSettings()
          case .archive: ArchiveSettings(archive: store.archive)
          case .usage: UsageSettings(ledger: store.soundings.ledger)
          case .data: DataSettings(store: store)
          }
        }
        .padding(Theme.Fathom.six).frame(maxWidth: .infinity, alignment: .topLeading)
      }
    }
    .frame(width: 640, height: 520)
    .nightWater()
  }
}

/// A group of settings under its quiet name.
struct SettingGroup<Content: View>: View {
  let title: String
  @ViewBuilder let content: Content
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      SectionLabel(title).padding(.bottom, Theme.Fathom.two)
      VStack(alignment: .leading, spacing: 0) { content }
        .padding(.horizontal, Theme.Fathom.three).frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.swell.opacity(0.5), in: RoundedRectangle(cornerRadius: Theme.Radius.slab))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.slab).strokeBorder(Theme.seam))
    }
    .padding(.bottom, Theme.Fathom.six)
  }
}

/// One setting: what it is, one line on what it means, and its control.
struct SettingRow<Control: View>: View {
  let title: String
  let note: String
  /// A wide control goes under the text.
  var stacked = false
  @ViewBuilder let control: Control

  var body: some View {
    let text = VStack(alignment: .leading, spacing: Theme.Fathom.half) {
      Text(title).font(Theme.strong)
      Text(note).font(Theme.note).foregroundStyle(Theme.spray)
        .fixedSize(horizontal: false, vertical: true)
    }
    Group {
      if stacked {
        VStack(alignment: .leading, spacing: Theme.Fathom.two) {
          text
          control
        }
      } else {
        HStack(spacing: Theme.Fathom.three) {
          text
          Spacer(minLength: Theme.Fathom.two)
          control
        }
      }
    }
    .padding(.vertical, Theme.Fathom.three).frame(maxWidth: .infinity, alignment: .leading)
  }
}

private struct GeneralSettings: View {
  @ObservedObject var store: Store
  var body: some View {
    SettingGroup(title: "Папки проектов") {
      if store.roots.isEmpty {
        Text("Проверяются стандартные папки. Добавьте свои, чтобы ограничить проверку ими.")
          .font(Theme.note).foregroundStyle(Theme.spray).padding(.vertical, Theme.Fathom.three)
      }
      ForEach(store.roots, id: \.self) { root in
        HStack(spacing: Theme.Fathom.two) {
          Image(systemName: "folder").font(.system(size: 12)).foregroundStyle(Theme.mist)
          Text((root as NSString).abbreviatingWithTildeInPath).font(Theme.path).lineLimit(1)
            .truncationMode(.middle)
          Spacer()
          Button {
            store.removeRoot(root)
          } label: {
            Image(systemName: "minus.circle")
          }
          .buttonStyle(.icon).help("Убрать из проверки")
          .accessibilityLabel("Убрать папку " + root)
        }
        .frame(height: 36)
        Seam()
      }
      HStack(spacing: Theme.Fathom.two) {
        Button("Добавить папку…") { store.addRoots() }.buttonStyle(.quiet)
        if !store.roots.isEmpty {
          Button("Вернуть стандартные") { store.defaultScope() }.buttonStyle(.quiet)
        }
      }
      .padding(.vertical, Theme.Fathom.three)
    }
    SettingGroup(title: "Правила") {
      SettingRow(
        title: "Каталог правил",
        note: store.rules.map { ($0 as NSString).abbreviatingWithTildeInPath }
          ?? "Встроенные правила QtClean."
      ) {
        if store.rules != nil {
          Button("Встроенные") { store.defaultCatalog() }.buttonStyle(.quiet)
        }
        Button("Подключить каталог…") { store.catalog() }.buttonStyle(.quiet)
      }
    }
    SettingGroup(title: "Обновление") {
      SettingRow(
        title: "Обновлять отчёт автоматически",
        note: "Проверка повторяется сама, пока приложение открыто."
      ) {
        Toggle("Обновлять отчёт автоматически", isOn: $store.autoRefresh).labelsHidden()
          .toggleStyle(.switch).tint(Theme.kelp).controlSize(.small)
      }
      Seam()
      SettingRow(title: "Интервал", note: "Как часто повторять проверку.") {
        HStack(spacing: Theme.Fathom.one) {
          Button {
            store.refreshMinutes = max(1, store.refreshMinutes - 1)
          } label: {
            Image(systemName: "minus")
          }
          .buttonStyle(.icon).disabled(store.refreshMinutes <= 1)
          .accessibilityLabel("Короче на минуту")
          Text("\(store.refreshMinutes) мин").font(Theme.sounding(13)).frame(minWidth: 56)
          Button {
            store.refreshMinutes = min(120, store.refreshMinutes + 1)
          } label: {
            Image(systemName: "plus")
          }
          .buttonStyle(.icon).disabled(store.refreshMinutes >= 120)
          .accessibilityLabel("Длиннее на минуту")
        }
        .disabled(!store.autoRefresh).opacity(store.autoRefresh ? 1 : 0.45)
      }
    }
  }
}

private struct AccessSettings: View {
  @State private var granted = DiskAccess.granted
  var body: some View {
    SettingGroup(title: "Полный доступ к диску") {
      SettingRow(
        title: granted ? "Выдан" : "Не выдан",
        note:
          "С ним ядро и команды агента читают Загрузки, данные других приложений и Корзину без запроса на каждую папку. macOS включает его только в Системных настройках."
      ) {
        Circle().fill(granted ? Theme.kelp : Theme.amber).frame(width: 8, height: 8)
        Button(granted ? "Открыть настройки" : "Выдать доступ…") { DiskAccess.openSettings() }
          .buttonStyle(.quiet)
      }
    }
    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification))
    { _ in granted = DiskAccess.granted }
  }
}
