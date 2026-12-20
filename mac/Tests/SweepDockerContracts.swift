import AppKit
import SwiftUI

extension NativeContracts {
  /// Docker's build cache is a group of one object without a path: off by default, with a tick
  /// of its own on the card, sent by its id and named in the result. Docker that is not running
  /// says so, with no way to the privacy settings; without Docker there is no group at all.
  @MainActor static func testSweepDocker(
    store: Store, stub: SweepStub, shot: (String) -> URL
  ) async throws {
    let sweep = store.sweep
    func group(_ id: String) -> SweepGroup? { sweep.groups?.first { $0.id == id } }
    func settled() async throws {
      for _ in 0..<500 where store.busy != nil || sweep.sweeping || sweep.taking {
        try await Task.sleep(for: .milliseconds(10))
      }
    }
    struct Take: Decodable { let take: [String] }
    stub.bring(["k_docker"])
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    guard let docker = group("docker"), docker.rows.count == 1, docker.rows[0].path.isEmpty,
      docker.title == "Кэш сборки Docker", docker.icon == Category.docker.icon,
      sweep.cardTick(docker) == .empty, !sweep.ticked.contains("k_docker"),
      SweepPage.way(docker)
        == "Удаляется сразу. Docker соберёт кэш заново при следующей сборке образов: первая сборка после очистки будет дольше."
    else { throw AppError("Кэш сборки Docker показан не так") }
    let beyond = sweep.beyond
    sweep.cardToggle(docker)
    guard sweep.ticked.contains("k_docker"), sweep.cardTick(docker) == .full,
      sweep.beyond == beyond
    else { throw AppError("Галочка Docker на карточке не взяла его строку") }

    // The run sends the row's id, and the result names what Docker gave back.
    sweep.ticked = []
    sweep.toggle(docker.rows[0])
    store.freeSweep()
    try await settled()
    let took = try JSONDecoder().decode(Take.self, from: Data(stub.inputs.last!.utf8)).take
    guard took == ["k_docker"],
      sweep.done?.lines.contains("Кэш сборки Docker: удалено 13,8 ГБ.") == true,
      store.history.first?.name == "Кэш сборки Docker"
    else { throw AppError("Очистка кэша Docker прошла не так: \(sweep.done?.lines ?? [])") }

    // Docker that does not run: the sentence, no settings, no tick.
    stub.dockerStopped = true
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    guard let stopped = group("docker"), stopped.rows.isEmpty, stopped.closed == "не измерен",
      sweep.cardTick(stopped) == nil,
      sweep.denials.contains(where: { $0.sentence == SweepStub.dockerStopping && !$0.privacy })
    else { throw AppError("Незапущенный Docker показан не так: \(sweep.denials)") }
    // Without Docker the group is not there.
    stub.dockerStopped = false
    stub.dockerAbsent = true
    await sweep.look(store.sweepScope(), epoch: store.epoch)
    guard group("docker") == nil, sweep.groups?.count == 10 else {
      throw AppError("Группа Docker осталась без Docker")
    }
    stub.dockerAbsent = false
  }
}
