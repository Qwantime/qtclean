//! The plan and the run when the snapshot is not taken: without one every Docker object
//! stays, and an export stands in for it only as it was made.
use super::*;
use crate::{
    projects::whole::{keep::Reading, plan::Act},
    vault::Fingerprint,
};

const NO_SNAPSHOT: &str = "Без снимка объекты Docker остаются на месте.";

#[test]
fn without_a_snapshot_every_docker_object_stays_and_the_rest_goes_to_the_trash() {
    let plan = composed(|f| f.keep = Keeping::Nothing);
    let kinds: Vec<Kind> = plan.steps.iter().map(|step| step.kind).collect();
    let order = [
        Kind::Worktree,
        Kind::Leftover,
        Kind::SessionLog,
        Kind::Folder,
    ];
    assert_eq!(kinds, order);
    assert!(plan.blockers.is_empty() && plan.token().is_some());
    let kept = [
        (Kind::Container, "atlas-db-1", NO_SNAPSHOT),
        (Kind::Volume, "atlas_pg", NO_SNAPSHOT),
        (Kind::Image, "atlas-web:latest", NO_SNAPSHOT),
        (Kind::Network, "atlas_default", NO_SNAPSHOT),
        (
            Kind::Image,
            "postgres:16",
            "из него создан также контейнер вне проекта: other-db-1",
        ),
        (
            Kind::Leftover,
            "/Users/me/Library/Application Support/atlas",
            "Объект использует работающий процесс.",
        ),
    ];
    assert_eq!(stays(&plan), kept);
    let document = serde_json::to_value(&plan).unwrap();
    assert_eq!(document["keep"], "none");
    assert_eq!(document["export"], Value::Null);
    assert_eq!(document["archive"]["volumes"], json!([]));
    // The build folders are still named: an export of the project leaves them out.
    assert_eq!(document["archive"]["excluded"][0]["bytes"], 900_000_000);

    // The text says first that nothing is saved and how the folder comes back.
    let text = plan.describe();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "Ничего не сохраняется: снимка нет. Папка проекта, рабочие копии Git, остатки и журналы \
         уходят в Корзину и возвращаются оттуда, пока Корзина не очищена. Объекты Docker \
         остаются на месте."
    );
    // A linked checkout goes to the Trash as a folder, not out through Git.
    let checkout = &plan.steps[0];
    assert!(checkout.trash && checkout.effect.starts_with("В Корзину: рабочая копия Git"));
    assert!(matches!(plan.acts[0], Act::Checkout { .. }));
    // One that is not clean or not merged goes the same way, and blocks nothing.
    let dirty = composed(|f| {
        f.worktrees[0].linked.ticket = None;
        f.keep = Keeping::Nothing;
    });
    assert!(dirty.blockers.is_empty() && dirty.steps[0].trash);
    assert!(lines[1].starts_with("Удалить проект atlas целиком · 1,24 ГБ · рабочих копий 1"));
    assert_eq!(
        lines[2],
        "Git: изменённых файлов 1, неотслеживаемых 0, коммитов только на этом Mac 2, stash 0. \
         Снимка нет: всё это уйдёт в Корзину вместе с папкой."
    );
    assert!(!text.contains("Вне снимка"), "{text}");

    // What blocked only because a snapshot could not hold it blocks nothing here; what stands
    // in the way of the folder itself still does.
    let only_for_a_snapshot: [Change; 6] = [
        Box::new(|f| estate(f).members[0].bytes = Some(1_000_000)),
        Box::new(|f| estate(f).members[0].bytes = None),
        Box::new(|f| estate(f).members[0].transient = true),
        Box::new(|f| f.archive = Readiness::default()),
        Box::new(|f| f.archive.reachable = false),
        Box::new(|f| f.docker = Docker::Stopped { listed: true }),
    ];
    for change in only_for_a_snapshot {
        let plan = composed(|f| {
            change(f);
            f.keep = Keeping::Nothing;
        });
        assert!(plan.blockers.is_empty(), "{}", plan.describe());
    }
    let stopped = composed(|f| {
        f.docker = Docker::Stopped { listed: true };
        f.keep = Keeping::Nothing;
    });
    assert_eq!(stopped.stays[0].kind, Kind::Docker);
    let busy = composed(|f| {
        f.busy = true;
        f.keep = Keeping::Nothing;
    });
    assert!(busy.blockers[0].reason.contains("Процесс использует"));
}

#[test]
fn an_export_stands_in_for_the_snapshot_and_a_volume_it_does_not_hold_stays() {
    let plan = composed(|f| {
        estate(f).members[0].running = false;
        exported(f, &["atlas_pg"]);
    });
    assert!(plan.blockers.is_empty(), "{}", plan.describe());
    let kinds: Vec<Kind> = plan.steps.iter().map(|step| step.kind).collect();
    let order = [
        Kind::Export,
        Kind::Container,
        Kind::Volume,
        Kind::Image,
        Kind::Network,
        Kind::Worktree,
        Kind::Leftover,
        Kind::SessionLog,
        Kind::Folder,
    ];
    assert_eq!(kinds, order);
    let document = serde_json::to_value(&plan).unwrap();
    assert_eq!(document["keep"], "export");
    let export = json!({"file": EXPORT, "taken_at": 1_800_000_000_u64,
        "volumes": ["atlas_pg"], "excluded": [format!("{ROOT}/node_modules")],
        "sha256": "c".repeat(64)});
    assert_eq!(document["export"], export);
    let first = &document["steps"][0];
    assert_eq!(
        pick(first, &["kind", "path", "trash"]),
        json!(["export", EXPORT, false])
    );
    assert_eq!(document["archive"]["volumes"], json!([]));
    let text = plan.describe();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1],
        "Git: изменённых файлов 1, неотслеживаемых 0, коммитов только на этом Mac 2, stash 0. \
         Всё это есть в выгрузке."
    );
    assert_eq!(lines[2], "Вне выгрузки: node_modules.");
    assert_eq!(
        lines[3],
        "Зависимости: просмотрено 0 манифестов других проектов."
    );
    assert!(
        lines[4].starts_with(&format!("1. Выгрузка {EXPORT}: Заменяет снимок.")),
        "{text}"
    );
    assert!(lines[6].contains("Его копия — в выгрузке,"), "{text}");

    // A volume the export does not hold stays, as it would without a snapshot, and then a
    // running container blocks nothing.
    let plan = composed(|f| exported(f, &[]));
    assert!(plan.blockers.is_empty(), "{}", plan.describe());
    assert!(!plan.steps.iter().any(|step| step.kind == Kind::Volume));
    let volume = (
        Kind::Volume,
        "atlas_pg",
        "Тома нет в выгрузке, поэтому он остаётся на месте.",
    );
    assert_eq!(stays(&plan)[0], volume);
    // A Docker engine that is not running keeps all its objects, as without a snapshot.
    let stopped = composed(|f| {
        exported(f, &["atlas_pg"]);
        f.docker = Docker::Stopped { listed: true };
    });
    assert!(stopped.blockers.is_empty() && stopped.stays[0].kind == Kind::Docker);
}

/// A container's own files are in neither a snapshot nor an export: each says so in its own
/// words, and the archive's words are as they were.
#[test]
fn a_container_with_files_of_its_own_blocks_a_snapshot_and_an_export_alike() {
    let heavy = |f: &mut Facts| {
        estate(f).members[0].running = false;
        estate(f).members[0].bytes = Some(1_000_000);
    };
    let archived = composed(heavy);
    assert_eq!(
        archived.blockers[0].reason,
        "Контейнер atlas-db-1 хранит больше мегабайта своих файлов вне томов: в снимок они не \
         попадут и пропадут вместе с ним."
    );
    let exported_plan = composed(|f| {
        heavy(f);
        exported(f, &["atlas_pg"]);
    });
    assert_eq!(
        exported_plan.blockers[0].reason,
        "Контейнер atlas-db-1 хранит больше мегабайта своих файлов вне томов: в выгрузке их \
         нет, и они пропадут вместе с ним."
    );
}

#[test]
fn an_export_that_cannot_stand_in_blocks_and_says_what_lifts_it() {
    let lift = |plan: &Plan| plan.blockers[0].lift.clone();
    let changed = "Проект изменился после выгрузки.";
    let obstacles: [(&str, Change); 10] = [
        (
            "Файл выгрузки /Users/me/Exports/gone.qtclean.tar не найден.",
            Box::new(|f| {
                exported(f, &[]);
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.manifest =
                    Err("Файл выгрузки /Users/me/Exports/gone.qtclean.tar не найден.".into());
            }),
        ),
        (
            "сделана из другой папки: /Users/me/Work/notes",
            Box::new(|f| {
                exported(f, &[]);
                manifest(f).root = "/Users/me/Work/notes".into();
            }),
        ),
        (
            changed,
            Box::new(|f| {
                exported(f, &[]);
                manifest(f).stamp = "1:2:4".into();
            }),
        ),
        (
            changed,
            Box::new(|f| {
                exported(f, &[]);
                manifest(f).git.refs = Some("moved".into());
            }),
        ),
        (
            changed,
            Box::new(|f| {
                exported(f, &[]);
                manifest(f).git.tree = None;
            }),
        ),
        (
            "Проект изменился после выгрузки: src/main.rs изменён позже неё.",
            Box::new(|f| {
                exported(f, &[]);
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.changed = Some(Path::new(ROOT).join("src/main.rs"));
            }),
        ),
        (
            "Выгрузка обошла data, а сборка или установка её не вернёт.",
            Box::new(|f| {
                exported(f, &[]);
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.missed = vec![Path::new(ROOT).join("data")];
            }),
        ),
        (
            "Рядом с файлом выгрузки нет заметки",
            Box::new(|f| {
                exported(f, &[]);
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.noted = Err("Рядом с файлом выгрузки нет заметки x.md: нет файла".into());
            }),
        ),
        (
            "Файл выгрузки лежит внутри папки проекта",
            Box::new(|f| {
                exported(f, &[]);
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.file = Path::new(ROOT).join("atlas.qtclean.tar");
            }),
        ),
        // A container at work may have written to a volume since the export.
        (
            "Контейнер atlas-db-1 работает",
            Box::new(|f| exported(f, &["atlas_pg"])),
        ),
    ];
    for (reason, obstacle) in obstacles {
        let plan = composed(obstacle);
        assert!(plan.token().is_none(), "{reason}");
        let blocker = &plan.blockers[0];
        assert!(blocker.reason.contains(reason), "{}", blocker.reason);
        assert!(
            lift(&plan).ends_with(", затем запросите план заново."),
            "{}",
            lift(&plan)
        );
        assert_eq!(plan.steps[0].kind, Kind::Export);
    }
    let plan = composed(|f| {
        exported(f, &[]);
        manifest(f).stamp = "1:2:4".into();
    });
    assert_eq!(plan.blockers[0].reason, changed);
    assert_eq!(
        lift(&plan),
        "Выгрузите его заново, затем запросите план заново."
    );
}

#[test]
fn a_stop_before_the_first_step_without_a_snapshot_starts_and_stops_nothing() {
    for keep in [Keeping::Nothing, Keeping::Export(Box::new(held(&[])))] {
        let plan = composed(|f| {
            estate(f).members[0].running = true;
            f.keep = keep;
        });
        let engine = Engine {
            said: RefCell::new(vec![]),
            stop_on_stop: None,
        };
        let unused = |_: &mut (dyn io::Write + Send)| -> io::Result<Saved> {
            panic!("no snapshot is taken")
        };
        let hands = Hands {
            docker: Some(&engine),
            save: &unused,
            prove: &|_| panic!("no snapshot is proven"),
            relook: &|_: Option<Given>| panic!("nothing is looked at again"),
            read: &|_| panic!("no export is read"),
            stop: &|| true,
        };
        let (dir, home) = (Path::new("/nonexistent"), Path::new("/Users/me"));
        let request = Request {
            report: dir,
            scan: "scan-1",
            project: "p",
            config: dir,
            home,
        };
        let mut progress = Vec::new();
        let receipt = plan.carry_out_with(&request, &mut progress, &hands);
        let receipt = serde_json::to_value(&receipt).unwrap();
        assert_eq!(
            receipt["stopped"],
            "Остановлено по вашей команде до первого шага. Ничего не удалено."
        );
        assert_eq!(
            pick(&receipt, &["restarted", "snapshots", "archive"]),
            json!([[], [], null])
        );
        assert!(progress.is_empty() && engine.said.into_inner().is_empty());
    }
}

const RESTING: &str =
    "Остановите контейнеры проекта и выгрузите проект заново, затем запросите план заново.";

/// The fixture with its container stopped and an export that holds its volume.
fn resting(f: &mut Facts) {
    estate(f).members[0].running = false;
    exported(f, &["atlas_pg"]);
}

#[test]
fn a_volume_the_export_holds_goes_only_as_it_was_when_it_was_read() {
    let later = "2027-01-15T08:00:00.300Z";
    let set = |f: &mut Facts, change: &dyn Fn(&mut Part)| {
        let Keeping::Export(held) = &mut f.keep else {
            unreachable!()
        };
        change(&mut held.manifest.as_mut().unwrap().snapshots[1]);
    };
    let print = |f: &mut Facts, now: Result<Fingerprint, String>| {
        let Keeping::Export(held) = &mut f.keep else {
            unreachable!()
        };
        held.prints.insert("atlas_pg".into(), now);
    };
    let obstacles: [(&str, Change); 11] = [
        // Rewritten in place, of the same size, with Docker's clock stepped back: only the sum
        // of the change times shows it.
        (
            "Том atlas_pg изменился после выгрузки.",
            Box::new(move |f| {
                let rewritten = Fingerprint {
                    changes: PRINT.changes.map(|sum| sum - 7),
                    ..PRINT
                };
                print(f, Ok(rewritten))
            }),
        ),
        // A fingerprint taken before the sum was recorded is not compared on three numbers.
        (
            "Выгрузка не записала, каким был том atlas_pg: сравнить его с нынешним нельзя.",
            Box::new(move |f| {
                let older = Fingerprint {
                    changes: None,
                    ..PRINT
                };
                set(f, &|part| part.fingerprint = Some(older))
            }),
        ),
        (
            "Том atlas_pg выгружен, когда к нему был подключён работающий контейнер",
            Box::new(move |f| set(f, &|part| part.in_use = true)),
        ),
        (
            "Том atlas_pg создан не тогда, когда записано в выгрузке",
            Box::new(move |f| estate(f).members[1].created = Some(later.into())),
        ),
        (
            "Неизвестно, когда создан том atlas_pg",
            Box::new(move |f| estate(f).members[1].created = None),
        ),
        (
            "Неизвестно, когда создан том atlas_pg",
            Box::new(move |f| set(f, &|part| part.created = None)),
        ),
        // Something wrote into the volume after the export, a container that is gone too.
        (
            "Том atlas_pg изменился после выгрузки.",
            Box::new(move |f| {
                let written = Fingerprint {
                    changed: PRINT.changed + 1,
                    ..PRINT
                };
                print(f, Ok(written))
            }),
        ),
        (
            "Том atlas_pg изменился после выгрузки.",
            Box::new(move |f| {
                let grown = Fingerprint {
                    entries: PRINT.entries + 1,
                    ..PRINT
                };
                print(f, Ok(grown))
            }),
        ),
        // An older export that took no fingerprint, and one that cannot be taken now.
        (
            "Выгрузка не записала, каким был том atlas_pg: сравнить его с нынешним нельзя.",
            Box::new(move |f| set(f, &|part| part.fingerprint = None)),
        ),
        (
            "Том atlas_pg не удалось сравнить с выгрузкой. Docker не запущен.",
            Box::new(move |f| print(f, Err("Docker не запущен.".into()))),
        ),
        (
            "Том atlas_pg не удалось сравнить с выгрузкой: Docker его не показал.",
            Box::new(|f| {
                let Keeping::Export(held) = &mut f.keep else {
                    unreachable!()
                };
                held.prints.clear();
            }),
        ),
    ];
    for (reason, obstacle) in obstacles {
        let plan = composed(|f| {
            resting(f);
            obstacle(f);
        });
        assert!(plan.token().is_none(), "{reason}");
        let blocker = &plan.blockers[0];
        assert!(blocker.reason.starts_with(reason), "{}", blocker.reason);
        assert_eq!(blocker.lift, RESTING);
    }
    // The engine's clock is never compared with the Mac's: a volume as it was read goes, also
    // when a container started and stopped since without writing to it. A volume the export
    // does not hold stays whatever happened to it.
    assert!(composed(resting).blockers.is_empty());
    let kept = composed(|f| {
        estate(f).members[0].running = false;
        exported(f, &[]);
        estate(f).members[1].created = Some(later.into());
    });
    assert!(kept.blockers.is_empty(), "{}", kept.describe());
}

/// The run of the fixture's plan under an export, with what reading the file gives and what
/// the second look says: the receipt, what Docker was asked, and the steps announced.
fn read_and_looked(
    reading: io::Result<Reading>,
    relook: io::Result<()>,
    stop_after_look: bool,
) -> (Value, Vec<String>, usize) {
    let plan = composed(resting);
    let asked = Cell::new(false);
    let engine = Engine {
        said: RefCell::new(vec![]),
        stop_on_stop: None,
    };
    let reading = RefCell::new(Some(reading));
    let relook = RefCell::new(Some(relook));
    // A reading cut short is the owner's stop when the stop is asked for at all.
    let read = |_: &Path| {
        let read = reading.borrow_mut().take().expect("read once");
        asked.set(read.is_err() && stop_after_look);
        read
    };
    let look = |_: Option<Given>| {
        asked.set(stop_after_look || asked.get());
        relook.borrow_mut().take().expect("looked once")
    };
    let hands = Hands {
        docker: Some(&engine),
        save: &|_| panic!("no snapshot is taken"),
        prove: &|_| panic!("no snapshot is proven"),
        relook: &look,
        read: &read,
        stop: &|| asked.get(),
    };
    let (dir, home) = (Path::new("/nonexistent"), Path::new("/Users/me"));
    let request = Request {
        report: dir,
        scan: "scan-1",
        project: "p",
        config: dir,
        home,
    };
    let mut progress = Vec::new();
    let receipt = plan.carry_out_with(&request, &mut progress, &hands);
    let announced = String::from_utf8(progress).unwrap().lines().count();
    let receipt = serde_json::to_value(&receipt).unwrap();
    (receipt, engine.said.into_inner(), announced)
}
fn reading() -> Reading {
    let held = held(&["atlas_pg"]);
    Reading {
        manifest: held.manifest.unwrap(),
        sha256: "c".repeat(64),
        noted: "c".repeat(64),
    }
}

#[test]
fn after_the_export_is_read_the_project_is_looked_at_once_more_before_anything_goes() {
    let changed = io::Error::other(
        "Пока читалась выгрузка, проект изменился. Том atlas_pg изменился после выгрузки. \
         Ничего не удалено.",
    );
    let (receipt, said, announced) = read_and_looked(Ok(reading()), Err(changed), false);
    assert!(
        receipt["stopped"]
            .as_str()
            .unwrap()
            .starts_with("Пока читалась выгрузка, проект изменился."),
        "{receipt}"
    );
    assert_eq!(receipt["export"]["sha256"], "c".repeat(64));
    assert_eq!(
        pick(&receipt, &["removed", "moved", "done"]),
        json!([[], [], false])
    );
    assert!(said.is_empty() && announced == 1);

    // A stop while the file is read, and one asked for after it, remove nothing and say so.
    let cut = io::Error::other("Чтение файла выгрузки остановлено.");
    let (receipt, said, _) = read_and_looked(Err(cut), Ok(()), true);
    let stopped = "Остановлено по вашей команде до первого удаления. Ничего не удалено.";
    assert_eq!(receipt["stopped"], stopped);
    assert!(said.is_empty());
    let (receipt, said, announced) = read_and_looked(Ok(reading()), Ok(()), true);
    assert_eq!(
        receipt["stopped"],
        "Остановлено по вашей команде после шага 1 из 9. Ничего не удалено."
    );
    assert!(said.is_empty() && announced == 1);

    // A file whose manifest is not the one the plan checked stands in for nothing.
    let mut other = reading();
    other.manifest.stamp = "1:2:4".into();
    let (receipt, said, _) = read_and_looked(Ok(other), Ok(()), false);
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(
        stopped.starts_with("Описание в файле выгрузки не то"),
        "{stopped}"
    );
    assert!(said.is_empty());
    let mut damaged = reading();
    damaged.sha256 = "d".repeat(64);
    let (receipt, _, _) = read_and_looked(Ok(damaged), Ok(()), false);
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(stopped.contains("не совпадает с SHA-256"), "{stopped}");
}

#[test]
fn the_engine_tells_when_a_volume_was_made_and_which_volumes_a_container_mounts() {
    let containers = json!([{"Id": "a".repeat(64), "Names": ["/atlas-db-1"], "State": "exited",
        "Labels": {"com.docker.compose.project.working_dir": ROOT,
            "com.docker.compose.project": "atlas"},
        "Mounts": [{"Type": "volume", "Name": "atlas_pg"}]}]);
    let volumes = json!({"Volumes": [{"Name": "atlas_pg", "CreatedAt": BEFORE,
        "Labels": {"com.docker.compose.project": "atlas"}}]});
    let census = Census {
        containers,
        volumes,
        images: json!([]),
        networks: json!([]),
    };
    let estate = Estate::of(Path::new(ROOT), &census).unwrap();
    let kinds: Vec<_> = estate
        .members
        .iter()
        .map(|m| (m.kind, m.name.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (compose::Kind::Container, "atlas-db-1"),
            (compose::Kind::Volume, "atlas_pg")
        ]
    );
    assert_eq!(estate.members[0].mounts, ["atlas_pg"]);
    assert_eq!(estate.members[1].created.as_deref(), Some(BEFORE));
}

/// The second look refuses what changed since the plan, not what the plan already showed: a
/// container that ran then and holds none of the export's volumes is stopped and removed by
/// the run. After a snapshot no container may run at all.
#[test]
fn the_second_look_refuses_a_container_that_started_since_the_plan_and_no_other() {
    let running = |f: &mut Facts| {
        exported(f, &[]);
        estate(f).members[0].running = true;
    };
    let plan = composed(running);
    assert!(
        plan.blockers.is_empty() && plan.token().is_some(),
        "{}",
        plan.describe()
    );
    assert!(!plan.awoke(&composed(running)));
    let stopped = composed(|f| {
        exported(f, &[]);
        estate(f).members[0].running = false;
    });
    assert!(stopped.awoke(&plan));
    let archived = composed(|f| estate(f).members[0].running = true);
    assert!(archived.awoke(&composed(|f| estate(f).members[0].running = true)));
    // A running container that mounts a volume the export holds blocks the plan itself.
    let holding = composed(|f| exported(f, &["atlas_pg"]));
    assert!(
        holding.blockers[0]
            .reason
            .starts_with("Контейнер atlas-db-1 работает")
    );
}

/// Without a snapshot a linked checkout goes to the Trash only when nothing stands in the way
/// of that move, and the step says how to put it back.
#[test]
fn a_checkout_goes_to_the_trash_only_when_nothing_holds_it() {
    let nothing = |change: fn(&mut Checkout)| {
        composed(move |f| {
            f.keep = Keeping::Nothing;
            change(&mut f.worktrees[0]);
        })
    };
    let plan = nothing(|_| {});
    let step = &plan.steps[0];
    assert!(step.effect.ends_with(
        "Чтобы вернуть, верните из Корзины и папку проекта, и эту копию на прежние места."
    ));
    // Git's lock keeps it where it is; a folder that is gone is no step.
    let locked = nothing(|c| c.linked.locked = true);
    assert!(locked.blockers.is_empty() && locked.steps[0].kind != Kind::Worktree);
    let follows = "Её репозиторий уходит в Корзину вместе с проектом: чтобы работать с этой \
                   копией, верните проект из Корзины.";
    let stayed = |plan: &Plan| {
        let stays = plan.stays.iter();
        let stay = stays.into_iter().find(|stay| stay.kind == Kind::Worktree);
        stay.unwrap().reason.clone()
    };
    let stay = stayed(&locked);
    assert!(
        stay.contains("git worktree lock") && stay.ends_with(follows),
        "{stay}"
    );
    let gone = nothing(|c| c.gone = true);
    assert!(gone.blockers.is_empty() && gone.steps[0].kind != Kind::Worktree);
    let stay = stayed(&gone);
    assert!(stay.starts_with("Папки этой рабочей копии нет на месте.") && stay.ends_with(follows));
    type Obstacle = (fn(&mut Checkout), &'static str, &'static str);
    let blocked: [Obstacle; 5] = [
        (
            |c| c.unresolved = true,
            "в Git не совпадает с её папкой на диске",
            "Исправьте путь рабочей копии: git worktree repair",
        ),
        (
            |c| c.elsewhere = true,
            "лежит на другом диске, чем папка проекта",
            "Перенесите её на диск проекта или уберите её сами",
        ),
        (
            |c| c.busy = true,
            "Процесс использует рабочую копию",
            "Закройте программы, которые работают в ней",
        ),
        (
            |c| c.outside = true,
            "лежит вне домашней папки",
            "Перенесите её в домашнюю папку или уберите её сами",
        ),
        (
            |c| c.holds = Some("другой проект: /Users/me/Work/notes".into()),
            "лежит другой проект: /Users/me/Work/notes",
            "Перенесите это из рабочей копии",
        ),
    ];
    for (change, reason, lift) in blocked {
        let plan = nothing(change);
        assert!(plan.token().is_none(), "{reason}");
        assert!(
            plan.blockers[0].reason.contains(reason),
            "{}",
            plan.blockers[0].reason
        );
        assert!(
            plan.blockers[0].lift.starts_with(lift),
            "{}",
            plan.blockers[0].lift
        );
    }
}

/// A plan never downloads an image to look into a volume: without one here it says so, and
/// asks for no container to be stopped.
#[test]
fn without_a_local_image_a_held_volume_blocks_for_that_reason_alone() {
    let plan = composed(|f| {
        resting(f);
        let Keeping::Export(held) = &mut f.keep else {
            unreachable!()
        };
        held.prints.clear();
        held.no_image = true;
    });
    assert_eq!(plan.blockers.len(), 1, "{}", plan.describe());
    let blocker = &plan.blockers[0];
    assert_eq!(
        blocker.reason,
        "Нет образа Docker на этом Mac, чтобы заглянуть в том atlas_pg: при новой выгрузке \
         образ будет загружен."
    );
    assert_eq!(
        blocker.lift,
        "Выгрузите проект заново или загрузите образ: docker pull alpine:3, затем запросите план \
         заново."
    );
}
