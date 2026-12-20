//! The Git store in the survey, the plan and the run: packing it goes freely, cutting its
//! history only on the owner's word on that row, after every move to the Trash, and the
//! receipt says what the store weighed before and after. A bare repository in the test's
//! folder plays the server.
use super::{Fixture, choice, group, id, unlocking};
use crate::{
    cleanup::Outcome,
    host::git,
    model::digest,
    projects::{
        sheet::Kind,
        trim::{apply::Hands, plan::Act},
    },
};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

/// The id of a row of the Git store: its kind is part of it.
fn store_id(kind: &str, root: &Path) -> String {
    let key = [b"trim-row-v1\0history\0", kind.as_bytes(), b"\0"].concat();
    let git = root.join(".git");
    digest(&[&key[..], git.as_os_str().as_encoded_bytes()].concat())
}
fn count(root: &Path) -> String {
    let counted = git(root, &["rev-list", "--count", "HEAD"]).unwrap();
    String::from_utf8(counted.output().unwrap())
        .unwrap()
        .trim()
        .to_owned()
}
/// No step of these tests goes to the Trash.
fn no_trash(path: &Path) -> io::Result<Outcome> {
    panic!("nothing goes to the Trash here: {}", path.display())
}
impl Fixture {
    /// Three more commits, and all of them on a server of the project's own as `origin`.
    fn pushed(&self) {
        for n in 0..3 {
            self.file("src/lib.rs", &format!("pub fn f{n}() {{}}"));
            self.git(&["add", "src/lib.rs"]);
            self.git(&["commit", "-q", "-m", &format!("c{n}")]);
        }
        let server = self.home.join("servers/harbor.git");
        fs::create_dir_all(&server).unwrap();
        self.git_in(&server, &["init", "-q", "--bare"]);
        let server = server.to_str().unwrap();
        self.git(&["remote", "add", "origin", server]);
        self.git(&["push", "-q", "-u", "origin", "main"]);
    }
}

#[test]
fn a_repository_of_its_own_has_a_group_for_its_store_and_a_stash_holds_the_cut() {
    let fixture = Fixture::new(true);
    let survey = fixture.survey(&[], false);
    let store = group(&survey, "history");
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let ids: Vec<&Value> = store.iter().map(|row| &row["id"]).collect();
    assert_eq!(ids, [&json!(pack), &json!(cut)], "{survey}");
    let facts = survey["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == "history")
        .unwrap();
    assert_eq!(facts["cut"], Value::Null);
    assert_eq!(facts["store"]["commits"], 1);
    assert!(facts["bytes"].as_u64() > Some(0));
    assert_eq!(facts["bytes"], facts["store"]["bytes"]);
    // Packing loses nothing and goes as it stands. Neither row has a size: what they free is
    // known once done, and the store's size is the group's.
    let (packs, cuts) = (store[0], store[1]);
    assert_eq!(packs["title"], "Сжать историю без потерь");
    assert_eq!(packs["kind"], "git-compact");
    assert_eq!(packs["path"], json!(fixture.root.join(".git")));
    assert_eq!(
        (&packs["bytes"], &cuts["bytes"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        (&packs["state"], &packs["restorable"]),
        (&json!("free"), &json!(false))
    );
    // No server and no archive: the history may not be cut, and the row says what lifts it.
    assert_eq!(cuts["title"], "Оставить последний снимок");
    assert_eq!(cuts["state"], "held");
    assert_eq!(
        cuts["reason"],
        "Истории нет ни на сервере, ни в архиве: отправьте ветки на сервер или настройте архив."
    );
    // The board's folder size keeps the store: it stays whatever is chosen.
    assert!(survey["stays"]["bytes"].as_u64() >= facts["bytes"].as_u64());

    // Everything on the server: the cut is the owner's own word on that row.
    fixture.pushed();
    let survey = fixture.survey(&[], false);
    let cuts = group(&survey, "history")[1];
    assert_eq!(cuts["state"], "locked");
    let way = cuts["reason"].as_str().unwrap();
    assert!(way.contains("на сервере origin"), "{way}");
    // No ready choice cuts the history, both pack the store.
    for preset in ["squeeze", "code"] {
        let ids = survey["presets"][preset].as_array().unwrap();
        assert!(
            ids.contains(&json!(pack)) && !ids.contains(&json!(cut)),
            "{survey}"
        );
    }

    // A stash needs its parents: the cut is held with what lifts it, packing still goes.
    fixture.file("src/main.rs", "fn main() { changed() }");
    fixture.git(&["stash", "-q"]);
    let survey = fixture.survey(&[], false);
    let store = group(&survey, "history");
    assert_eq!(store[0]["state"], "free");
    assert_eq!(
        (&store[1]["state"], &store[1]["id"]),
        (&json!("held"), &json!(cut))
    );
    assert_eq!(
        store[1]["reason"],
        "Есть stash, а ему нужны его родительские коммиты: примените или удалите stash."
    );
}

#[test]
fn a_folder_of_a_larger_repository_has_no_store_of_its_own() {
    let fixture = Fixture::new(false);
    fixture.git_in(&fixture.home.join("Work"), &["init", "-q", "-b", "main"]);
    let survey = fixture.survey(&[], false);
    assert_eq!(survey["git"]["repository"], true, "{survey}");
    assert!(survey["git"]["enclosing"].is_string());
    assert!(group(&survey, "history").is_empty(), "{survey}");
}

#[test]
fn packing_comes_after_the_trash_and_a_cut_packs_by_itself() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let modules = id("rebuild", &fixture.root.join("node_modules"));
    let plan = fixture.plan(&[], &choice(&[&pack, &modules])).unwrap();
    let kinds: Vec<Kind> = plan.steps.iter().map(|step| step.kind).collect();
    assert_eq!(kinds, [Kind::Part, Kind::History]);
    let step = &plan.steps[1];
    assert!(matches!(plan.acts[1], Act::Store(..)));
    assert_eq!(
        step.path.as_deref(),
        Some(fixture.root.join(".git").as_path())
    );
    assert!(
        step.effect
            .starts_with("Упаковать хранилище Git без потерь"),
        "{}",
        step.effect
    );
    // What packing frees is known once it is done: the step has no size, the plan counts only
    // the Trash.
    assert_eq!(step.bytes, None);
    assert_eq!(plan.frees, plan.steps[0].bytes);
    assert_eq!(plan.lifted(), [false, false]);
    assert!(plan.token().is_some());
    // Nothing is unlocked, saved or cut: the access the owner gave decides.
    assert!(!plan.in_person());
    // A snapshot comes first and lifts no lock.
    let saved = crate::projects::trim::Choice {
        snapshot: true,
        ..choice(&[&pack, &modules])
    };
    let plan = fixture.plan(&[], &saved).unwrap();
    assert_eq!(plan.steps[0].kind, Kind::Snapshot);
    assert_eq!(plan.lifted(), [false, false, false]);
    assert!(plan.in_person());

    // Both: one step, the cut, and the plan says why the pack is not a step of its own.
    let both = unlocking(&[&pack, &cut], &[&cut]);
    let plan = fixture.plan(&[], &both).unwrap();
    assert_eq!(plan.steps.len(), 1, "{}", plan.describe());
    assert!(
        plan.steps[0].effect.contains("последний снимок"),
        "{}",
        plan.steps[0].effect
    );
    assert_eq!(plan.lifted(), [true]);
    assert!(plan.in_person());
    assert_eq!(plan.steps[0].bytes, None);
    assert_eq!(
        plan.stays[0].reason,
        "Обрезка истории сама упаковывает хранилище: отдельная упаковка не нужна."
    );
    // Ticked without its lock lifted, the cut stays and the pack goes.
    let plan = fixture.plan(&[], &choice(&[&pack, &cut])).unwrap();
    assert_eq!(plan.steps.len(), 1);
    assert!(matches!(plan.acts[0], Act::Store(..)));
    assert_eq!(
        plan.stays[0].reason,
        "Историю обрезают только по слову владельца на этой строке: снимите с неё замок."
    );
}

#[test]
fn packing_keeps_every_commit_and_the_receipt_has_the_sizes() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let pack = store_id("git-compact", &fixture.root);
    let chosen = choice(&[&pack]);
    let plan = fixture.plan(&[], &chosen).unwrap();
    let receipt = fixture.carry(&plan, &chosen, &no_trash);
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    assert_eq!(receipt["done"], true);
    let packed = &receipt["history"]["compact"];
    let (before, after) = (
        packed["before"].as_u64().unwrap(),
        packed["after"].as_u64().unwrap(),
    );
    assert!(after < before, "{receipt}");
    assert_eq!(receipt["freed"], before - after);
    assert_eq!(receipt["history"]["shallow"], Value::Null);
    assert_eq!(count(&fixture.root), "4");
    let packs = fs::read_dir(fixture.root.join(".git/objects/pack")).unwrap();
    assert!(
        packs
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "pack"))
    );
}

#[test]
fn the_history_on_the_server_is_cut_on_the_owner_s_word_and_the_survey_shows_the_cut() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let cut = store_id("git-shallow", &fixture.root);
    let chosen = unlocking(&[&cut], &[&cut]);
    let plan = fixture.plan(&[], &chosen).unwrap();
    // The plan asked the server: the step says where the history comes back from.
    let effect = &plan.steps[0].effect;
    assert!(
        effect.contains("Вся история есть на сервере origin"),
        "{effect}"
    );
    assert!(effect.contains("снимает замок"), "{effect}");
    let token = plan.token().unwrap().to_owned();

    // A commit after the plan changes the refs, and so the owner's word.
    fixture.file("src/lib.rs", "pub fn late() {}");
    fixture.git(&["commit", "-q", "-am", "late"]);
    fixture.git(&["push", "-q"]);
    let plan = fixture.plan(&[], &chosen).unwrap();
    assert_ne!(plan.token().unwrap(), token);
    assert!(plan.confirm(&token).is_err());

    let receipt = fixture.carry(&plan, &chosen, &no_trash);
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    let cut_done = &receipt["history"]["shallow"];
    assert_eq!(receipt["done"], true);
    assert_eq!(cut_done["checked"], true);
    assert_eq!(cut_done["way"], "remote", "{receipt}");
    assert_eq!(cut_done["commits_before"], 5);
    assert_eq!(cut_done["snapshots"], json!([]));
    assert!(cut_done["before"].is_u64() && cut_done["after"].is_u64());
    assert_eq!(count(&fixture.root), "1");

    let survey = fixture.survey(&[], false);
    let store = group(&survey, "history");
    assert_eq!(store.len(), 1, "{survey}");
    assert_eq!(store[0]["kind"], "git-compact");
    let facts = survey["groups"].as_array().unwrap().iter();
    let facts = facts.clone().find(|g| g["id"] == "history").unwrap();
    assert_eq!(facts["cut"]["way"], "remote", "{facts}");
    assert_eq!(facts["cut"]["commits"], 5);
}

/// A process that works in the project and is not the test's own: its shell has exited.
struct Idle(i32);
impl Idle {
    fn in_folder(folder: &Path) -> Self {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 120 >/dev/null 2>&1 & echo $!"])
            .current_dir(folder)
            .output()
            .unwrap();
        Self(
            String::from_utf8(out.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap(),
        )
    }
}
impl Drop for Idle {
    fn drop(&mut self) {
        unsafe { libc::kill(self.0, libc::SIGKILL) };
    }
}

#[test]
fn a_store_a_process_works_in_stays_with_the_engine_s_sentence() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let worker = Idle::in_folder(&fixture.root);
    // The plan of a cut asks who works in the store: the cut stays with the sentence.
    let plan = fixture.plan(&[], &unlocking(&[&cut], &[&cut])).unwrap();
    assert!(plan.steps.is_empty() && plan.token().is_none());
    let reason = &plan.stays[0].reason;
    assert!(reason.contains("работающий процесс «sleep»"), "{reason}");
    // A pack is refused when it starts: it stays in the receipt with the same sentence, and
    // the run is not a failure.
    let chosen = choice(&[&pack]);
    let plan = fixture.plan(&[], &chosen).unwrap();
    assert_eq!(plan.steps.len(), 1);
    let receipt = fixture.carry(&plan, &chosen, &no_trash);
    drop(worker);
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    assert_eq!(receipt["history"]["compact"], Value::Null);
    let kept = receipt["kept"][0]["reason"].as_str().unwrap();
    assert!(kept.contains("работающий процесс «sleep»"), "{kept}");
    assert_eq!(receipt["kept"][0]["kind"], "history");
    assert_eq!(receipt["done"], false);
    assert_eq!(count(&fixture.root), "4");
}

#[test]
fn a_cut_that_does_not_happen_leaves_the_history_and_the_pack_ticked_with_it_runs() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let both = unlocking(&[&pack, &cut], &[&cut]);
    let plan = fixture.plan(&[], &both).unwrap();
    assert_eq!(plan.steps.len(), 1);
    // The server is gone after the owner confirmed: the cut does not happen.
    let server = fixture.home.join("servers/harbor.git");
    let away = fixture.home.join("servers/away.git");
    fs::rename(&server, &away).unwrap();
    let receipt = fixture.carry(&plan, &both, &no_trash);
    fs::rename(&away, &server).unwrap();
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    assert_eq!(receipt["done"], false);
    assert_eq!(receipt["history"]["shallow"], Value::Null);
    let kept = receipt["kept"].as_array().unwrap();
    assert_eq!(kept.len(), 1, "{receipt}");
    let reason = kept[0]["reason"].as_str().unwrap();
    assert!(reason.starts_with("Истории нет ни на сервере"), "{reason}");
    // The pack chosen with it was carried out after all, and nothing claims the cut packed.
    assert!(receipt["history"]["compact"]["after"].is_u64(), "{receipt}");
    assert!(!receipt.to_string().contains("сама упаковывает"));
    assert_eq!(count(&fixture.root), "4");
}

/// The owner stops the run while the history is cut: the cut does not happen, the pack ticked
/// beside it does not run in its place, and the run says it was stopped.
#[test]
fn a_cut_the_owner_stops_leaves_the_history_whole_and_runs_no_pack() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let both = unlocking(&[&pack, &cut], &[&cut]);
    let plan = fixture.plan(&[], &both).unwrap();
    let asked = std::cell::Cell::new(false);
    let stopped = |_, _: &mut (dyn io::Write + Send)| {
        asked.set(true);
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Операция прервана.",
        ))
    };
    let hands = Hands {
        trash: &no_trash,
        cut: &stopped,
        stop: &|| asked.get(),
    };
    let receipt = fixture.carry_with(&plan, &both, &hands);
    let said = receipt["stopped"]
        .as_str()
        .unwrap_or_else(|| panic!("{receipt}"));
    assert!(said.starts_with("Остановлено по вашей команде"), "{said}");
    assert_eq!(receipt["done"], false);
    assert_eq!(
        (
            &receipt["history"]["shallow"],
            &receipt["history"]["compact"]
        ),
        (&Value::Null, &Value::Null)
    );
    assert!(!receipt.to_string().contains("сама упаковывает"));
    assert_eq!(count(&fixture.root), "4");
}

#[test]
fn a_cut_that_fails_after_the_boundary_stops_the_run_and_says_where_the_history_is() {
    use crate::projects::history::{self, Moment};
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new(true);
    fixture.pushed();
    let (pack, cut) = (
        store_id("git-compact", &fixture.root),
        store_id("git-shallow", &fixture.root),
    );
    let both = unlocking(&[&pack, &cut], &[&cut]);
    let plan = fixture.plan(&[], &both).unwrap();
    let git = fixture.root.join(".git");
    let mode = |mode| fs::set_permissions(&git, fs::Permissions::from_mode(mode)).unwrap();
    // The owner commits once the boundary is drawn, so the check fails, and the Git directory
    // becomes read-only, so the boundary cannot be taken back.
    let cut_now = |way, progress: &mut (dyn io::Write + Send)| {
        let mut owner = |moment| {
            if moment == Moment::Drawn {
                fixture.file("src/lib.rs", "pub fn late() {}");
                fixture.git(&["commit", "-q", "-am", "late"]);
                mode(0o555);
            }
        };
        let config = fixture.home.join("app");
        history::shallow_with(&fixture.root, &config, &[], way, progress, &mut owner)
    };
    let hands = Hands {
        trash: &no_trash,
        cut: &cut_now,
        stop: &|| false,
    };
    let receipt = fixture.carry_with(&plan, &both, &hands);
    mode(0o755);
    let stopped = receipt["stopped"]
        .as_str()
        .unwrap_or_else(|| panic!("{receipt}"));
    assert!(stopped.contains("Граница истории осталась"), "{stopped}");
    assert_eq!(receipt["done"], false);
    let drawn = &receipt["history"]["shallow"];
    assert_eq!(
        (&drawn["way"], &drawn["checked"]),
        (&json!("remote"), &json!(false))
    );
    assert_eq!(drawn["commits_before"], 4);
    // Nothing was packed, and the pack ticked beside the cut says so.
    assert_eq!(receipt["history"]["compact"], Value::Null);
    assert!(!receipt.to_string().contains("сама упаковывает"));
    let unpacked = |kept: &Value| kept["reason"] == crate::projects::trim::apply::UNPACKED;
    assert!(
        receipt["kept"].as_array().unwrap().iter().any(unpacked),
        "{receipt}"
    );
    assert!(git.join("shallow").exists());
}

/// Every file of the Git directory with its length and the time it was written.
fn written(root: &Path) -> Vec<(std::path::PathBuf, u64, std::time::SystemTime)> {
    let walk = walkdir::WalkDir::new(root.join(".git")).sort_by_file_name();
    let files = walk.into_iter().map(Result::unwrap);
    let files = files.filter(|entry| entry.file_type().is_file());
    let stated = files.map(|entry| {
        let meta = entry.metadata().unwrap();
        (entry.into_path(), meta.len(), meta.modified().unwrap())
    });
    stated.collect()
}

#[test]
fn the_survey_writes_nothing_into_a_store_a_stopped_restore_left() {
    let fixture = Fixture::new(true);
    fixture.pushed();
    // A restore stopped with the boundary set aside.
    let head = String::from_utf8(
        git(&fixture.root, &["rev-parse", "HEAD"])
            .unwrap()
            .output()
            .unwrap(),
    );
    let aside = fixture.root.join(".git/shallow.qtclean");
    fs::write(&aside, head.unwrap()).unwrap();
    let before = written(&fixture.root);
    let survey = fixture.survey(&[], false);
    let store = group(&survey, "history");
    let stopped = "Возврат истории был прерван: нажмите «Вернуть историю» ещё раз.";
    assert_eq!(
        (&store[0]["state"], &store[0]["reason"]),
        (&json!("held"), &json!(stopped))
    );
    assert_eq!(
        (&store[1]["state"], &store[1]["reason"]),
        (&json!("held"), &json!(stopped))
    );
    let pack = store_id("git-compact", &fixture.root);
    let named = crate::projects::trim::named(&fixture.request(), &[], &[pack]).unwrap();
    assert_eq!(named[0].1, "held");
    assert_eq!(
        written(&fixture.root),
        before,
        "the survey writes nothing into .git"
    );
    assert!(aside.exists() && !fixture.root.join(".git/shallow").exists());
}
