//! What the plan does with the rows the owner ticked: the steps in their order, what stays and
//! why, what blocks it, and what its token is bound to.
use super::{Fixture, choice, group, id, row, titles, unlocking};
use crate::{
    cleanup::Outcome,
    projects::{
        sheet::Kind,
        trim::{apply::Hands, plan::Act},
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, collections::BTreeSet, fs, io, path::Path};

fn paths(plan: &crate::projects::trim::Plan) -> Vec<&Path> {
    plan.steps
        .iter()
        .map(|step| step.path.as_deref().unwrap())
        .collect()
}

#[test]
fn a_locked_row_goes_only_when_that_very_row_is_unlocked() {
    let fixture = Fixture::new(true);
    let (backups, logs) = (fixture.root.join("backups"), fixture.root.join("logs"));
    let (locked, free) = (id("backups", &backups), id("local", &logs));
    // Ticked, not unlocked: the protected row stays and says why, the other one goes.
    let plan = fixture.plan(&[], &choice(&[&locked, &free])).unwrap();
    assert_eq!(paths(&plan), [logs.as_path()]);
    assert_eq!(plan.stays.len(), 1);
    assert_eq!(plan.stays[0].name, backups.display().to_string());
    assert_eq!(
        plan.stays[0].reason,
        "Защищённые данные. Снимите замок, если решили убрать объект."
    );
    // Unlocked by name, it goes, and its step says that this confirmation lifts the lock.
    let plan = fixture
        .plan(&[], &unlocking(&[&locked, &free], &[&locked]))
        .unwrap();
    assert_eq!(paths(&plan), [backups.as_path(), logs.as_path()]);
    assert!(matches!(&plan.acts[0], Act::Trash { unlock: true, .. }));
    assert_eq!(
        plan.steps[0].effect,
        "В Корзину. Он под замком, это подтверждение снимает замок."
    );
    // Free on the board, locked when the plan is made: it stays, and nothing is unlocked.
    fixture.file("logs/.env", "KEY=1");
    let late = fixture.plan(&[], &choice(&[&free])).unwrap();
    assert!(late.steps.is_empty() && late.token().is_none());
    assert_eq!(
        late.stays[0].reason,
        "Внутри настройки или ключи вне Git: logs/.env. Они существуют только здесь."
    );
}

#[test]
fn a_row_in_use_and_a_tracked_folder_stay_with_their_reason_and_the_rest_goes() {
    let fixture = Fixture::new(true);
    let (modules, output) = (
        fixture.root.join("node_modules"),
        fixture.root.join("output"),
    );
    let cut = [
        id("rebuild", &modules),
        id("rebuild", &fixture.root.join("coverage")),
        id("local", &output),
    ];
    let cut: Vec<&str> = cut.iter().map(String::as_str).collect();
    let plan = fixture
        .plan(&[&output.join("run.log")], &choice(&cut))
        .unwrap();
    assert_eq!(paths(&plan), [modules.as_path()]);
    assert!(matches!(&plan.acts[0], Act::Trash { unlock: false, .. }));
    assert_eq!(
        plan.steps[0].effect,
        "В Корзину. Его вернёт установка или сборка."
    );
    assert_eq!(plan.frees, plan.steps[0].bytes);
    let reasons: BTreeSet<(String, bool)> = plan
        .stays
        .iter()
        .map(|stay| {
            (
                stay.name.clone(),
                stay.reason.contains("процесс") || stay.reason.contains("Git"),
            )
        })
        .collect();
    let coverage = fixture.root.join("coverage").display().to_string();
    let expected = BTreeSet::from([(coverage, true), (output.display().to_string(), true)]);
    assert_eq!(reasons, expected);
    assert!(plan.token().is_some());
}

#[test]
fn the_token_holds_for_the_same_look_and_binds_every_part_of_the_choice() {
    let fixture = Fixture::new(true);
    let modules = fixture.root.join("node_modules");
    let backups = id("backups", &fixture.root.join("backups"));
    let modules_id = id("rebuild", &modules);
    let output = id("local", &fixture.root.join("output"));
    let chosen = unlocking(&[&modules_id, &backups], &[&backups]);
    let first = fixture.plan(&[], &chosen).unwrap();
    let token = first.token().unwrap().to_owned();
    assert_eq!(
        fixture.plan(&[], &chosen).unwrap().token(),
        Some(token.as_str())
    );
    // Another choice is another plan, also when only what is unfolded or unlocked differs.
    let mut seen = vec![token.clone()];
    let mut unfolded = chosen.clone();
    unfolded.inside = vec![output.clone()];
    let mut more = chosen.clone();
    more.unlock.push(output.clone());
    for other in [choice(&[&modules_id]), unfolded, more] {
        let other = fixture
            .plan(&[], &other)
            .unwrap()
            .token()
            .unwrap()
            .to_owned();
        assert!(!seen.contains(&other));
        seen.push(other);
    }

    fs::write(modules.join("late.js"), "added after the plan").unwrap();
    let now = fixture.plan(&[], &chosen).unwrap();
    assert_ne!(now.token(), Some(token.as_str()));
    let refused = now.confirm(&token).unwrap_err().to_string();
    assert!(
        refused.contains("изменился после показа плана"),
        "{refused}"
    );
    let empty = fixture.plan(&[], &choice(&[])).unwrap();
    assert!(empty.token().is_none() && empty.steps.is_empty());
    assert!(
        empty
            .confirm("")
            .unwrap_err()
            .to_string()
            .contains("нечего убирать")
    );
}

#[test]
fn a_chosen_folder_takes_its_chosen_children_and_an_unknown_row_is_an_error() {
    let fixture = Fixture::new(true);
    let output = fixture.root.join("output");
    let (folder, inner) = (id("local", &output), id("local", &output.join("a")));
    let mut both = unlocking(&[&inner, &folder], &[&folder]);
    both.inside = vec![folder.clone()];
    let plan = fixture.plan(&[], &both).unwrap();
    assert_eq!(paths(&plan), [output.as_path()]);
    let mut part = choice(&[&inner]);
    part.inside = vec![folder.clone()];
    let plan = fixture.plan(&[], &part).unwrap();
    assert_eq!(paths(&plan), [output.join("a").as_path()]);
    // A chosen folder that stays, locked for the setting in it, does not take its chosen
    // children with it.
    let mut kept = choice(&[&folder, &id("local", &output.join("run.log"))]);
    kept.inside = vec![folder.clone()];
    let plan = fixture.plan(&[], &kept).unwrap();
    assert_eq!(paths(&plan), [output.join("run.log").as_path()]);
    assert_eq!(plan.stays[0].name, output.display().to_string());
    // A folder locked for its own sake names the locked row in it too, and goes only when
    // that row is unlocked as well.
    fixture.file("deep/a/b/c/d/e/f/.env", "KEY=1");
    let (deep, below) = (fixture.root.join("deep"), fixture.root.join("deep/a"));
    let (deep_id, below_id) = (id("local", &deep), id("local", &below));
    let mut ticked = unlocking(&[&deep_id], &[&deep_id]);
    ticked.inside = vec![deep_id.clone()];
    let plan = fixture.plan(&[], &ticked).unwrap();
    assert!(plan.steps.is_empty(), "{:?}", paths(&plan));
    assert_eq!(
        plan.stays[0].reason,
        "Внутри deep/a под замком: откройте и его, если он тоже уходит."
    );
    ticked.unlock.push(below_id);
    let plan = fixture.plan(&[], &ticked).unwrap();
    assert_eq!(paths(&plan), [deep.as_path()]);
    // Without the unfolded folder the child is not on the board.
    let stale = fixture
        .plan(&[], &choice(&[&inner]))
        .err()
        .unwrap()
        .to_string();
    assert!(stale.contains("Обновите разбор"), "{stale}");
    let unknown = fixture
        .plan(&[], &choice(&[&"f".repeat(64)]))
        .err()
        .unwrap()
        .to_string();
    assert!(unknown.contains("Обновите разбор"), "{unknown}");
}

#[test]
fn an_unlocked_folder_takes_a_locked_row_in_it_only_when_that_row_is_unlocked_too() {
    // Without Git `data` may be the only source; the backups in it are protected.
    let mut fixture = Fixture::new(false);
    fixture.file("data/table.csv", "1,2");
    fixture.file("data/backups/db.sql", "dump");
    let (data, backups) = (fixture.root.join("data"), fixture.root.join("data/backups"));
    fixture.finding("backups", "workspace", "protected", &backups);
    fixture.save();
    let survey = fixture.survey(&[], false);
    let folder = row(&survey, "local", "data");
    assert_eq!(folder["state"], "locked");
    // The board names what lies below, also beside the folder's own lock.
    assert_eq!(
        folder["reason"],
        "В проекте нет Git: здесь могут быть единственные исходники. Внутри ещё data/backups, \
         который под замком: Защищённые данные. Снимите замок, если решили убрать объект."
    );
    let (data_id, backups_id) = (id("local", &data), id("backups", &backups));
    let alone = fixture
        .plan(&[], &unlocking(&[&data_id], &[&data_id]))
        .unwrap();
    assert!(alone.steps.is_empty() && alone.token().is_none());
    assert_eq!(
        alone.stays[0].reason,
        "Внутри data/backups под замком: откройте и его, если он тоже уходит."
    );
    let both = unlocking(&[&data_id], &[&data_id, &backups_id]);
    let plan = fixture.plan(&[], &both).unwrap();
    assert_eq!(paths(&plan), [data.as_path()]);
    assert!(matches!(&plan.acts[0], Act::Trash { unlock: true, .. }));
}

#[test]
fn an_unfolded_folder_passes_its_lock_to_what_lies_in_it() {
    // Without Git `src` may be the only source, and so may everything in it.
    let fixture = Fixture::new(false);
    let src = id("local", &fixture.root.join("src"));
    let unfolded = fixture.unfold(&[&src]).unwrap();
    let child = &unfolded["rows"][0];
    assert_eq!(
        (&child["title"], &child["state"]),
        (&"src/main.rs".into(), &"locked".into())
    );
    assert_eq!(
        child["reason"],
        "В проекте нет Git: здесь могут быть единственные исходники."
    );
    let main = child["id"].as_str().unwrap();
    let mut ticked = choice(&[main]);
    ticked.inside = vec![src.clone()];
    assert!(fixture.plan(&[], &ticked).unwrap().steps.is_empty());
    ticked.unlock = vec![main.into()];
    let plan = fixture.plan(&[], &ticked).unwrap();
    assert_eq!(paths(&plan), [fixture.root.join("src/main.rs").as_path()]);
    assert!(plan.steps[0].effect.contains("снимает замок"));
}

#[test]
fn a_leftover_keeps_how_it_was_found_and_one_found_by_name_refuses_to_unfold() {
    let fixture = Fixture::new(true);
    let caches = fixture.home.join("Library/Caches");
    // Found by the folder's name only, and under the identifier the project declares.
    let (plain, declared) = (caches.join("harbor"), caches.join("dev.acme.harbor"));
    fs::create_dir_all(plain.join("sub")).unwrap();
    fs::write(plain.join("sub/cache.bin"), "x").unwrap();
    fs::create_dir_all(declared.join("backups")).unwrap();
    fs::write(declared.join("backups/db.sql"), "dump").unwrap();
    let survey = fixture.survey(&[], true);
    let by_name = row(&survey, "tails", "Library/Caches/harbor");
    assert_eq!(by_name["state"], "locked");
    assert!(
        by_name["reason"]
            .as_str()
            .unwrap()
            .contains("Совпало только имя «harbor»")
    );
    // Locked by the owner's checks for its backups, it is still the project's own.
    let own = row(&survey, "tails", "Library/Caches/dev.acme.harbor");
    assert_eq!(own["state"], "locked");
    let own = own["id"].as_str().unwrap();
    let plan = fixture.plan(&[], &unlocking(&[own], &[own])).unwrap();
    assert_eq!(
        plan.steps[0].effect,
        "В Корзину: остаток вне папки проекта под идентификатором, который проект объявляет \
         своим. Он под замком, это подтверждение снимает замок."
    );
    // A leftover lies outside the inventory: the owner's checks do not list what is in it.
    let by_name = by_name["id"].as_str().unwrap();
    let refused = fixture.unfold(&[by_name]).unwrap_err().to_string();
    assert!(
        refused.starts_with("Строку «Library/Caches/harbor» нельзя раскрыть: "),
        "{refused}"
    );
}

#[test]
fn a_snapshot_without_an_archive_blocks_the_plan_and_says_what_lifts_it() {
    let fixture = Fixture::new(true);
    let mut chosen = choice(&[&id("rebuild", &fixture.root.join("node_modules"))]);
    chosen.snapshot = true;
    let plan = fixture.plan(&[], &chosen).unwrap();
    assert_eq!(plan.steps[0].kind, Kind::Snapshot);
    assert!(plan.token().is_none());
    let blocker = &plan.blockers[0];
    assert!(
        blocker.reason.contains("Архив не настроен"),
        "{}",
        blocker.reason
    );
    assert!(blocker.lift.ends_with(", затем запросите план заново."));
    assert!(plan.confirm("anything").is_err());
    let text = plan.describe();
    assert!(text.contains("\nМешает: Архив не настроен"), "{text}");
}

#[test]
fn names_from_the_disk_stay_one_line_in_the_plan() {
    let fixture = Fixture::new(true);
    let name = "line\nbreak\u{202e}.tmp";
    fixture.file(name, "x");
    let survey = fixture.survey(&[], false);
    let local = group(&survey, "local");
    assert!(titles(&local).contains(&name.to_owned()), "{survey}");
    let plan = fixture
        .plan(&[], &choice(&[&id("local", &fixture.root.join(name))]))
        .unwrap();
    let text = plan.describe();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[0].starts_with("Разобрать проект harbor · освободится "),
        "{text}"
    );
    assert!(
        lines[1].starts_with("1. Часть проекта linebreak.tmp"),
        "{text}"
    );
    assert!(lines[1].ends_with(": В Корзину."), "{text}");
}

#[test]
fn a_plan_larger_than_one_move_may_name_is_put_to_the_owner_in_person() {
    let fixture = Fixture::new(true);
    let names: Vec<String> = (0..31).map(|n| format!("f{n:02}.tmp")).collect();
    for name in &names {
        fixture.file(name, "x");
    }
    let ids: Vec<String> = names
        .iter()
        .map(|name| id("local", &fixture.root.join(name)))
        .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let thirty = fixture.plan(&[], &choice(&ids[..30])).unwrap();
    assert_eq!(thirty.steps.len(), 30);
    assert!(!thirty.in_person());
    let more = fixture.plan(&[], &choice(&ids)).unwrap();
    assert_eq!(more.steps.len(), 31);
    assert!(more.in_person());
    // Naming a row to unlock is the owner's word in person, whether or not it was locked.
    let logs = id("local", &fixture.root.join("logs"));
    let plan = fixture.plan(&[], &unlocking(&[&logs], &[&logs])).unwrap();
    assert_eq!(plan.lifted(), [false]);
    assert!(plan.in_person());
}

#[test]
fn a_lock_that_appears_after_the_plan_changes_the_owner_s_word() {
    let fixture = Fixture::new(true);
    fixture.file("logs/deep/run.log", "started");
    let logs = id("local", &fixture.root.join("logs"));
    let chosen = unlocking(&[&logs], &[&logs]);
    let shown = fixture.plan(&[], &chosen).unwrap();
    assert_eq!(shown.lifted(), [false]);
    let token = shown.token().unwrap().to_owned();
    // A key lands deep inside: the folder is locked now, and only the unlock lets it go.
    fixture.file("logs/deep/.env", "KEY=1");
    let now = fixture.plan(&[], &chosen).unwrap();
    assert_eq!(now.lifted(), [true]);
    let proof = |plan: &crate::projects::trim::Plan| match &plan.acts[0] {
        Act::Trash { token, .. } => token.clone(),
        _ => panic!("a move to the Trash"),
    };
    // The owner's check says the same of the folder: only the sealed lock tells the plans
    // apart.
    assert_eq!(proof(&shown), proof(&now));
    assert_ne!(now.token().unwrap(), token);
    let refused = now.confirm(&token).unwrap_err().to_string();
    assert!(
        refused.contains("изменился после показа плана"),
        "{refused}"
    );
    assert!(fixture.root.join("logs/deep/.env").exists());
}

/// Every step says whether it goes to the Trash and whether it lifts a lock. A request to stop
/// is heeded between steps: the step in hand is finished, the rest is not done, and the
/// receipt says where the run ended. Each step was announced before it ran. Nothing here goes
/// near the Finder's Trash: Git removes the clean checkout, and the test keeps its own Trash.
#[test]
fn a_stop_between_steps_ends_the_run_with_a_receipt_of_what_was_done() {
    let fixture = Fixture::new(true);
    let work = fixture.home.join("Work");
    fixture.git(&["worktree", "add", "-q", "-b", "clean", "../harbor-clean"]);
    fixture.git(&["worktree", "add", "-q", "-b", "wip", "../harbor-wip"]);
    fs::write(work.join("harbor-wip/draft.txt"), "unsaved").unwrap();
    let (clean, wip) = (work.join("harbor-clean"), work.join("harbor-wip"));
    let key = [b"trim-row-v1\0history\0", "git-compact".as_bytes(), b"\0"].concat();
    let git = fixture.root.join(".git");
    let pack = crate::model::digest(&[&key[..], git.as_os_str().as_encoded_bytes()].concat());
    let ids = [id("worktrees", &clean), id("worktrees", &wip), pack];
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let chosen = unlocking(&ids, &ids[1..2]);
    let plan = fixture.plan(&[], &chosen).unwrap();
    let shown = serde_json::to_value(&plan).unwrap();
    let flags: Vec<(&Value, bool, bool)> = shown["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| (&step["kind"], step["trash"] == true, step["lifts"] == true))
        .collect();
    let (worktree, history) = (Value::from("worktree"), Value::from("history"));
    let expected = [
        (&worktree, false, false),
        (&worktree, true, true),
        (&history, false, false),
    ];
    assert_eq!(flags, expected, "{shown}");

    let own = fixture.home.join("Trash");
    let trash = |path: &Path| {
        fs::create_dir_all(&own)?;
        let to = own.join(path.file_name().unwrap());
        fs::rename(path, &to)?;
        Ok(Outcome::single(path.into(), Some(to)))
    };
    let cut = |_, _: &mut (dyn io::Write + Send)| Err(io::Error::other("no cut was chosen"));
    // Asked before every step: the second time, the owner has asked to stop.
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let hands = Hands {
        trash: &trash,
        cut: &cut,
        stop: &stop,
    };
    let mut progress = Vec::new();
    let receipt = plan.carry_out_with(&fixture.request(), &chosen, &mut progress, &hands);
    let receipt = serde_json::to_value(&receipt).unwrap();
    assert_eq!(
        receipt["stopped"], "Остановлено по вашей команде после шага 1 из 3.",
        "{receipt}"
    );
    assert_eq!(receipt["done"], false);
    assert_eq!(receipt["removed"][0]["path"], json!(clean), "{receipt}");
    assert_eq!(receipt["moved"], json!([]));
    assert_eq!(receipt["history"]["compact"], Value::Null);
    assert!(!clean.exists() && wip.join("draft.txt").is_file());
    let lines: Vec<Value> = String::from_utf8(progress)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let announced = json!([{"progress": "step", "index": 1, "of": 3,
        "kind": "worktree", "name": null, "path": clean}]);
    assert_eq!(Value::Array(lines), announced);
}

/// Every step of a run moves through the run's own hands: a test's Trash serves a folder of
/// the project as well as a checkout, and nothing reaches the owner's Finder Trash.
#[test]
fn a_test_s_own_trash_takes_every_move_of_a_run() {
    let fixture = Fixture::new(true);
    let modules = fixture.root.join("node_modules");
    let ids = [id("rebuild", &modules)];
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let chosen = choice(&ids);
    let plan = fixture.plan(&[], &chosen).unwrap();
    let own = fixture.home.join("Trash");
    let trash = |path: &Path| {
        fs::create_dir_all(&own)?;
        let to = own.join(path.file_name().unwrap());
        fs::rename(path, &to)?;
        Ok(Outcome::single(path.into(), Some(to)))
    };
    let cut = |_, _: &mut (dyn io::Write + Send)| Err(io::Error::other("no cut was chosen"));
    let hands = Hands {
        trash: &trash,
        cut: &cut,
        stop: &|| false,
    };
    let receipt = fixture.carry_with(&plan, &chosen, &hands);
    assert_eq!(receipt["done"], true, "{receipt}");
    assert_eq!(
        receipt["moved"][0]["trash"],
        json!(own.join("node_modules"))
    );
    assert!(!modules.exists() && own.join("node_modules/pkg/index.js").is_file());
}
