//! Linked checkouts in the survey, the plan and the run: Git removes a clean one, one with
//! work of its own goes to the Trash only on the owner's word and under the owner's limits,
//! and the receipt tells what happened also when Git keeps the record.
use super::{Fixture, choice, group, row, unlocking};
use crate::{
    cleanup::Outcome,
    host::git,
    projects::{sheet::Kind, trim::plan::Act},
    worktrees,
};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

fn listed(dir: &Path, args: &[&str]) -> String {
    String::from_utf8(git(dir, args).unwrap().output().unwrap()).unwrap()
}
/// A Trash of the test's own: the folder moves there.
fn into(trash: &Path) -> impl Fn(&Path) -> std::io::Result<Outcome> + '_ {
    move |path: &Path| {
        fs::create_dir_all(trash)?;
        let to = trash.join(path.file_name().unwrap());
        fs::rename(path, &to)?;
        Ok(Outcome::single(path.into(), Some(to)))
    }
}

#[test]
fn three_checkouts_go_through_git_to_the_trash_or_stay_by_their_own_state() {
    let mut fixture = Fixture::new(true);
    let work = fixture.home.join("Work");
    // The inventory names a checkout as a finding too: Git's own state decides its row.
    fixture.finding(
        "git-worktree",
        "worktrees",
        "review",
        &work.join("harbor-clean"),
    );
    fixture.save();
    fixture.git(&["worktree", "add", "-q", "-b", "clean", "../harbor-clean"]);
    fixture.git(&["worktree", "add", "-q", "-b", "wip", "../harbor-wip"]);
    fs::write(work.join("harbor-wip/draft.txt"), "unsaved").unwrap();
    fixture.git(&["worktree", "add", "-q", "-b", "frozen", "../harbor-frozen"]);
    fixture.git(&["worktree", "lock", "../harbor-frozen"]);
    // Leftovers are looked for too: the order of the look must not let the finding win.
    let survey = fixture.survey(&[], true);
    let state = |name: &str| row(&survey, "worktrees", name)["state"].clone();
    let states = ["harbor-clean", "harbor-wip", "harbor-frozen"].map(state);
    assert_eq!(
        states,
        ["free", "locked", "held"].map(Value::from),
        "{survey}"
    );
    let reason = |name: &str| row(&survey, "worktrees", name)["reason"].clone();
    assert!(reason("frozen").as_str().unwrap().contains("блокировку"));
    assert!(reason("wip").as_str().unwrap().contains("неотслеживаемые"));
    let id = |name: &str| {
        row(&survey, "worktrees", name)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let squeeze = survey["presets"]["squeeze"].as_array().unwrap();
    assert!(squeeze.contains(&id("clean").into()) && !squeeze.contains(&id("wip").into()));

    let ids: Vec<String> = group(&survey, "worktrees")
        .iter()
        .map(|r| r["id"].as_str().unwrap().into())
        .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    // Not unlocked, the checkout with a draft stays.
    let plan = fixture.plan(&[], &choice(&ids)).unwrap();
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.stays.len(), 2);
    let plan = fixture.plan(&[], &unlocking(&ids, &[&id("wip")])).unwrap();
    let steps: Vec<(Kind, &Path)> = plan
        .steps
        .iter()
        .map(|s| (s.kind, s.path.as_deref().unwrap()))
        .collect();
    let (clean, wip) = (work.join("harbor-clean"), work.join("harbor-wip"));
    assert_eq!(
        steps,
        [
            (Kind::Worktree, clean.as_path()),
            (Kind::Worktree, wip.as_path())
        ]
    );
    assert!(matches!(plan.acts[0], Act::Remove(_)));
    let effect = &plan.steps[1].effect;
    assert!(
        effect.contains("вместе с несохранённой работой") && effect.contains("Ветка wip остаётся")
    );
    assert_eq!(plan.stays.len(), 1);
    assert!(plan.stays[0].reason.contains("блокировку"));
    assert!(plan.token().is_some());

    // The checkouts' steps as the run takes them, with a folder of the test as the Trash.
    let trash = fixture.home.join("Trash");
    for act in &plan.acts {
        match act {
            Act::Remove(ticket) => worktrees::remove(ticket).unwrap(),
            Act::Discard(ticket) => {
                let (moved, forgotten) = worktrees::discard(ticket, into(&trash)).unwrap();
                forgotten.unwrap();
                let moved = serde_json::to_value(&moved).unwrap();
                let place = PathBuf::from(moved["moved"][0]["trash"].as_str().unwrap());
                assert_eq!(
                    fs::read_to_string(place.join("draft.txt")).unwrap(),
                    "unsaved"
                );
            }
            _ => panic!("only checkouts were chosen"),
        }
    }
    assert!(!clean.exists() && !wip.exists());
    let records = listed(&fixture.root, &["worktree", "list", "--porcelain"]);
    assert!(
        records.contains("harbor-frozen") && !records.contains("harbor-wip"),
        "{records}"
    );
    assert!(!records.contains("harbor-clean"));
    assert_eq!(
        listed(&fixture.root, &["branch", "--list", "wip"]).trim(),
        "wip"
    );
}

#[test]
fn a_checkout_goes_to_the_trash_only_outside_protected_names_and_without_another_repository() {
    let fixture = Fixture::new(true);
    let work = fixture.home.join("Work");
    fixture.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "old",
        "../backups/harbor-old",
    ]);
    fixture.git(&["worktree", "add", "-q", "-b", "nest", "../harbor-nest"]);
    fs::create_dir_all(work.join("harbor-nest/inner")).unwrap();
    git(&work.join("harbor-nest/inner"), &["init", "-q"]).unwrap();
    // Clean, with a commit the primary checkout has not merged.
    fixture.git(&["worktree", "add", "-q", "-b", "ahead", "../harbor-ahead"]);
    let ahead = work.join("harbor-ahead");
    fixture.git_in(&ahead, &["commit", "-q", "--allow-empty", "-m", "ahead"]);
    let survey = fixture.survey(&[], false);
    let old = row(&survey, "worktrees", "harbor-old");
    assert_eq!(old["state"], "held", "{survey}");
    assert!(
        old["reason"]
            .as_str()
            .unwrap()
            .contains("защищённым именем"),
        "{old}"
    );
    let nest = row(&survey, "worktrees", "harbor-nest");
    assert_eq!(nest["state"], "held", "{survey}");
    assert!(
        nest["reason"]
            .as_str()
            .unwrap()
            .contains("репозиторий Git inner"),
        "{nest}"
    );
    let ahead_row = row(&survey, "worktrees", "harbor-ahead");
    assert_eq!(ahead_row["state"], "locked");
    let id = ahead_row["id"].as_str().unwrap();
    let plan = fixture.plan(&[], &unlocking(&[id], &[id])).unwrap();
    let effect = &plan.steps[0].effect;
    assert!(!effect.contains("несохранённой"), "{effect}");
    assert!(
        effect.contains("Ветка ahead остаётся в репозитории"),
        "{effect}"
    );
}

#[test]
fn a_checkout_is_searched_without_what_git_ignores_in_it_and_held_when_still_too_large() {
    let fixture = Fixture::new(true);
    let work = fixture.home.join("Work");
    // A large build folder Git ignores, and a draft of its own.
    fixture.git(&["worktree", "add", "-q", "-b", "build", "../harbor-build"]);
    for at in 0..80 {
        fs::create_dir_all(work.join("harbor-build/big")).unwrap();
        fs::write(work.join(format!("harbor-build/big/{at}")), "").unwrap();
    }
    fs::write(work.join("harbor-build/draft.txt"), "unsaved").unwrap();
    // As many files of its own, new work Git does not track.
    fixture.git(&["worktree", "add", "-q", "-b", "many", "../harbor-many"]);
    for at in 0..80 {
        fs::create_dir_all(work.join("harbor-many/notes")).unwrap();
        fs::write(work.join(format!("harbor-many/notes/{at}")), "").unwrap();
    }
    let survey = fixture.survey_within(&[], false, 40);
    let build = row(&survey, "worktrees", "harbor-build");
    assert_eq!(build["state"], "locked", "{survey}");
    let many = row(&survey, "worktrees", "harbor-many");
    assert_eq!(many["state"], "held", "{survey}");
    assert_eq!(
        many["reason"],
        "Копия слишком велика, чтобы проверить, нет ли внутри других репозиториев."
    );
}

/// The wip checkout of a fixture, planned for the Trash with its lock lifted.
fn wip(fixture: &Fixture) -> (PathBuf, crate::projects::trim::Choice) {
    let wip = fixture.home.join("Work/harbor-wip");
    fixture.git(&["worktree", "add", "-q", "-b", "wip", "../harbor-wip"]);
    fs::write(wip.join("draft.txt"), "unsaved").unwrap();
    let survey = fixture.survey(&[], false);
    let id = row(&survey, "worktrees", "harbor-wip")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (wip, unlocking(&[&id], &[&id]))
}

#[test]
fn a_checkout_in_the_trash_counts_in_the_receipt_also_when_git_keeps_its_record() {
    let fixture = Fixture::new(true);
    let (wip, chosen) = wip(&fixture);
    let plan = fixture.plan(&[], &chosen).unwrap();
    let record = fixture.root.join(".git/worktrees/harbor-wip");
    let trash = fixture.home.join("Trash");
    let moved = into(&trash);
    // Git can no longer delete its record once the folder is gone.
    let jammed = |path: &Path| {
        let moved = moved(path)?;
        fs::set_permissions(&record, fs::Permissions::from_mode(0o500))?;
        Ok(moved)
    };
    let receipt = fixture.carry(&plan, &chosen, &jammed);
    fs::set_permissions(&record, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        receipt["moved"][0]["source"],
        wip.display().to_string(),
        "{receipt}"
    );
    assert_eq!(receipt["freed"].as_u64(), plan.steps[0].bytes);
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(stopped.contains("Git не забыл рабочую копию"), "{stopped}");
    assert!(trash.join("harbor-wip/draft.txt").is_file());
}

#[test]
fn a_checkout_that_changed_after_the_plan_is_not_moved() {
    let fixture = Fixture::new(true);
    let (wip, chosen) = wip(&fixture);
    let plan = fixture.plan(&[], &chosen).unwrap();
    fs::write(wip.join("second.txt"), "written after the plan").unwrap();
    let untouched = |_: &Path| -> std::io::Result<Outcome> { panic!("a changed checkout moved") };
    let receipt = fixture.carry(&plan, &chosen, &untouched);
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(
        stopped.contains("состояние рабочей копии изменилось"),
        "{stopped}"
    );
    assert_eq!(receipt["moved"], serde_json::json!([]));
    assert_eq!(receipt["freed"], 0);
    assert!(wip.join("draft.txt").is_file());
}
