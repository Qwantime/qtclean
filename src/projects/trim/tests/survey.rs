//! What the survey shows: groups in their order, rows with their state and reason, what stays
//! whatever is ticked, the ready choices, and the children of an unfolded folder.
use super::{Fixture, group, id, row, titles};
use crate::{
    host::git,
    projects::{
        sheet::Place,
        trim::look::{
            local::BUDGET,
            rows::{How, Row, Section, measured, shares},
        },
    },
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const SETTINGS: &str =
    "Внутри настройки или ключи вне Git: output/.env.local. Они существуют только здесь.";
const LARGE: &str =
    "Папка слишком велика, чтобы проверить её на настройки и ключи. Раскройте её и выберите части.";

fn states<'a>(rows: &[&'a Value]) -> Vec<(&'a str, &'a str)> {
    let states = rows.iter().map(|row| {
        (
            row["title"].as_str().unwrap(),
            row["state"].as_str().unwrap(),
        )
    });
    let mut states: Vec<_> = states.collect();
    states.sort();
    states
}

#[test]
fn a_project_under_git_is_shown_by_groups_with_what_stays_and_both_ready_choices() {
    let fixture = Fixture::new(true);
    let survey = fixture.survey(&[], false);
    let ids: Vec<&str> = survey["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["rebuild", "history", "agents", "backups", "local"],
        "{survey}"
    );
    assert_eq!(survey["project"], "harbor");
    assert_eq!(survey["root"], json!(fixture.root));
    let git = &survey["git"];
    assert_eq!(git["repository"], true);
    assert_eq!(git["remote"], Value::Null);
    assert!(
        git["last_commit_at"].as_u64() > Some(1_700_000_000),
        "{git}"
    );
    assert_eq!(
        survey["archive"],
        json!({"configured": false, "reachable": false, "repo": null})
    );

    // Dependencies go and come back with an install; a tracked report is Git's business.
    let rebuild = group(&survey, "rebuild");
    assert_eq!(
        states(&rebuild),
        [
            ("coverage · находка", "held"),
            ("node-modules · находка", "free")
        ]
    );
    let modules = row(&survey, "rebuild", "node-modules · находка");
    assert_eq!(
        modules["id"],
        id("rebuild", &fixture.root.join("node_modules"))
    );
    assert_eq!(modules["kind"], "node-modules");
    assert_eq!(modules["restorable"], true);
    assert_eq!(modules["finding"], "node-modules-0");
    assert!(modules["bytes"].as_u64() > Some(0) && modules["changed_at"].is_u64());
    let coverage = row(&survey, "rebuild", "coverage · находка");
    assert_eq!(coverage["restorable"], false);
    let reason = coverage["reason"].as_str().unwrap();
    assert!(reason.contains("под контролем Git"), "{reason}");
    // The session log and the backups are locked: only a tick on that very row lifts it.
    let agents = group(&survey, "agents");
    assert_eq!(states(&agents), [("claude-sessions · находка", "locked")]);
    assert_eq!(agents[0]["restorable"], false);
    assert_eq!(
        states(&group(&survey, "backups")),
        [("backups · находка", "locked")]
    );
    // What Git ignores and no rule recognized. A setting stays and is never a row, and a
    // folder with one inside is locked for its sake.
    let local = group(&survey, "local");
    assert_eq!(states(&local), [("logs", "free"), ("output", "locked")]);
    let logs = row(&survey, "local", "logs");
    assert_eq!(
        (&logs["kind"], &logs["finding"], &logs["restorable"]),
        (&json!("entry"), &Value::Null, &json!(false))
    );
    assert_eq!(row(&survey, "local", "output")["reason"], SETTINGS);
    assert_eq!(survey["stays"]["untracked"], json!(["notes.md"]));
    assert_eq!(
        survey["stays"]["settings"],
        json!([".env", "output/.env.local"])
    );
    let rows: u64 = ["rebuild", "backups", "local"]
        .iter()
        .flat_map(|g| group(&survey, g))
        .map(|row| row["bytes"].as_u64().unwrap())
        .sum();
    assert_eq!(
        survey["bytes"].as_u64().unwrap() - rows,
        survey["stays"]["bytes"].as_u64().unwrap()
    );

    // No ready choice takes a locked row. Both pack the Git store.
    let pack = &group(&survey, "history")[0]["id"];
    assert_eq!(survey["presets"]["squeeze"], json!([modules["id"], pack]));
    assert_eq!(
        survey["presets"]["code"],
        json!([modules["id"], pack, logs["id"]])
    );
    // A new look gives the same rows the same ids.
    assert_eq!(fixture.survey(&[], false)["presets"], survey["presets"]);
}

#[test]
fn without_git_the_parts_no_rule_recognized_are_locked_and_no_ready_choice_takes_them() {
    let fixture = Fixture::new(false);
    let survey = fixture.survey(&[], false);
    let local = group(&survey, "local");
    let locked = [
        ".gitignore",
        "logs",
        "notes.md",
        "output",
        "package.json",
        "src",
        "tauri.conf.json",
    ];
    assert_eq!(
        states(&local),
        locked.map(|name| (name, "locked")),
        "{survey}"
    );
    for row in &local {
        let reason = row["reason"].as_str().unwrap();
        let expected = match row["title"].as_str() {
            Some("output") => SETTINGS,
            _ => "В проекте нет Git: здесь могут быть единственные исходники.",
        };
        assert_eq!(reason, expected);
    }
    // Recognized by a rule, the report may go as it is.
    assert_eq!(
        states(&group(&survey, "rebuild"))[0],
        ("coverage · находка", "free")
    );
    assert_eq!(survey["git"]["repository"], false);
    assert_eq!(survey["stays"]["untracked"], Value::Null);
    assert_eq!(
        survey["stays"]["settings"],
        json!([".env", "output/.env.local"])
    );
    let code = survey["presets"]["code"].as_array().unwrap();
    assert!(
        local.iter().all(|row| !code.contains(&row["id"])),
        "{survey}"
    );
}

#[test]
fn a_busy_folder_a_shared_finding_and_the_archive_s_folder_are_held_with_their_reason() {
    let mut fixture = Fixture::new(true);
    // Another project is linked to the same dependencies.
    fixture.share("node-modules-0");
    fixture.save();
    let survey = fixture.survey(&[&fixture.root.join("output/run.log")], false);
    let reason = |title: &str| {
        let row = row(
            &survey,
            if title == "output" {
                "local"
            } else {
                "rebuild"
            },
            title,
        );
        row["reason"].as_str().unwrap().to_owned()
    };
    assert!(reason("output").contains("работающий процесс"), "{survey}");
    let shared = reason("node-modules · находка");
    assert!(shared.contains("связан и с другим проектом"), "{shared}");
    let logs = row(&survey, "local", "logs");
    let pack = &group(&survey, "history")[0]["id"];
    assert_eq!(survey["presets"]["code"], json!([pack, logs["id"]]));

    // The archive lies in the project folder: that folder stays whatever is ticked. The
    // survey does not ask restic: the archive is reachable when its folder is there.
    fixture.file("vault/repo/config", "not a restic repository");
    let repo = fixture.root.join("vault/repo");
    let settings = json!({"repo": repo, "password": "none"});
    fs::write(fixture.home.join("app/vault.json"), settings.to_string()).unwrap();
    fixture.file(
        ".gitignore",
        "node_modules/\noutput/\n.env\nbackups/\nvault/\n",
    );
    let survey = fixture.survey(&[], false);
    let archive = json!({"configured": true, "reachable": true, "repo": repo});
    assert_eq!(survey["archive"], archive);
    let vault = row(&survey, "local", "vault");
    assert_eq!(vault["state"], "held");
    assert!(
        vault["reason"].as_str().unwrap().contains("архив"),
        "{vault}"
    );
}

#[test]
fn a_folder_too_large_to_search_is_locked_and_a_key_is_found_however_deep_it_lies() {
    let fixture = Fixture::new(true);
    // Packages ship example settings and test keys; an install brings the folder back.
    fixture.file("node_modules/pkg/.env.example", "A=1");
    fixture.file("node_modules/pkg/test/fixture.key", "k");
    // More entries than a search reads, and a repository of its own met before them.
    fs::create_dir_all(fixture.root.join("big/a-lib")).unwrap();
    git(&fixture.root.join("big/a-lib"), &["init", "-q"]).unwrap();
    for at in 0..=BUDGET {
        fixture.file(&format!("big/z{}/{at}", at % 64), "");
    }
    // A key far down in a small folder: the search has no last level, only a budget.
    fixture.file("deep/a/b/c/d/e/f/.env", "KEY=1");
    let survey = fixture.survey(&[], false);
    assert_eq!(
        row(&survey, "rebuild", "node-modules · находка")["state"],
        "free"
    );
    let big = row(&survey, "local", "big");
    assert_eq!(big["state"], "locked");
    assert_eq!(
        big["reason"],
        format!(
            "{LARGE} Внутри ещё репозиторий Git big/a-lib: его локальные коммиты ушли бы в \
             Корзину вместе с папкой."
        )
    );
    let deep = row(&survey, "local", "deep");
    assert_eq!(deep["state"], "locked");
    assert_eq!(
        deep["reason"],
        "Внутри настройки или ключи вне Git: deep/a/b/c/d/e/f/.env. Они существуют только здесь."
    );
    let settings = survey["stays"]["settings"].as_array().unwrap();
    assert!(
        settings.contains(&json!("deep/a/b/c/d/e/f/.env")),
        "{settings:?}"
    );
    assert!(
        !settings
            .iter()
            .any(|path| path.as_str().unwrap().starts_with("node_modules"))
    );
}

#[test]
fn a_checkout_made_after_the_scan_in_an_ignored_folder_is_a_row_and_holds_the_folder() {
    let fixture = Fixture::new(true);
    fixture.git(&["worktree", "add", "-q", "-b", "late", ".worktrees/late"]);
    let survey = fixture.survey(&[], false);
    assert_eq!(
        row(&survey, "worktrees", "Worktree · late")["state"],
        "free"
    );
    let folder = row(&survey, "local", ".worktrees");
    assert_eq!(folder["state"], "held", "{survey}");
    assert_eq!(
        folder["reason"],
        "Внутри рабочая копия Git .worktrees/late: уберите её отдельной строкой."
    );
    let code = survey["presets"]["code"].as_array().unwrap();
    assert!(!code.contains(&folder["id"]));
}

#[test]
fn what_lies_below_a_row_holds_or_locks_it() {
    let mut fixture = Fixture::new(true);
    // A finding inside an ignored folder that another project needs as well.
    fixture.file("tools/node_modules/pkg/index.js", "module.exports = 2");
    let inner = fixture.root.join("tools/node_modules");
    let shared = fixture.finding("node-modules", "packages", "review", &inner);
    fixture.share(&shared);
    fixture.save();
    // A repository of its own in an ignored folder: its commits exist only there.
    fs::create_dir_all(fixture.root.join("vendor/lib")).unwrap();
    git(&fixture.root.join("vendor/lib"), &["init", "-q"]).unwrap();
    let survey = fixture.survey(&[], false);
    let tools = row(&survey, "local", "tools");
    assert_eq!(tools["state"], "held", "{survey}");
    assert_eq!(
        tools["reason"],
        "Внутри tools/node_modules, который сейчас убрать нельзя: Объект связан и с другим \
         проектом: решите о нём отдельно."
    );
    // Chosen together, the held folder and the held row in it both stay and say why.
    let (folder, finding) = (tools["id"].as_str().unwrap(), id("rebuild", &inner));
    let plan = fixture
        .plan(&[], &super::choice(&[folder, &finding]))
        .unwrap();
    assert!(plan.steps.is_empty());
    let mut kept: Vec<&str> = plan.stays.iter().map(|stay| stay.name.as_str()).collect();
    kept.sort();
    let (tools, inner) = (fixture.root.join("tools"), inner.display().to_string());
    assert_eq!(kept, [tools.display().to_string(), inner]);
    let vendor = row(&survey, "local", "vendor");
    assert_eq!(vendor["state"], "locked", "{survey}");
    assert_eq!(
        vendor["reason"],
        "Внутри репозиторий Git vendor/lib: его локальные коммиты ушли бы в Корзину вместе с \
         папкой."
    );
}

#[test]
fn an_unfolded_folder_lists_its_children_as_rows_of_its_group_without_settings() {
    let fixture = Fixture::new(true);
    let output = fixture.root.join("output");
    // `output` is locked for the setting inside it, and unfolds all the same.
    let folder = id("local", &output);
    let unfolded = fixture.unfold(&[&folder]).unwrap();
    let rows: Vec<&Value> = unfolded["rows"].as_array().unwrap().iter().collect();
    let mut names = titles(&rows);
    names.sort();
    assert_eq!(names, ["output/a", "output/run.log"], "{unfolded}");
    for row in &rows {
        assert_eq!(row["parent"], folder);
        assert_eq!(row["state"], "free");
        let path = Path::new(row["path"].as_str().unwrap());
        assert_eq!(row["id"], id("local", path));
    }
    assert_eq!(unfolded["more"], Value::Null);
    // Deeper: the rows are unfolded in turn.
    let inner = id("local", &output.join("a"));
    let deeper = fixture.unfold(&[&folder, &inner]).unwrap();
    assert_eq!(deeper["rows"][0]["title"], "output/a/b.txt");
    assert_eq!(deeper["rows"][0]["parent"], inner);
    // A file does not unfold, a held row says why, and a row the survey does not have is
    // out of date.
    let file = id("local", &output.join("run.log"));
    let refused = fixture.unfold(&[&folder, &file]).unwrap_err().to_string();
    assert!(refused.contains("нельзя раскрыть"), "{refused}");
    let tracked = id("rebuild", &fixture.root.join("coverage"));
    let held = fixture.unfold(&[&tracked]).unwrap_err().to_string();
    assert!(
        held.contains("нельзя раскрыть") && held.contains("под контролем Git"),
        "{held}"
    );
    let stale = fixture.unfold(&[&"0".repeat(64)]).unwrap_err().to_string();
    assert!(stale.contains("Обновите разбор"), "{stale}");
}

#[test]
#[cfg(unix)]
fn names_that_are_not_utf8_keep_ids_of_their_own() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf};
    let row = |name: &[u8]| {
        let path = PathBuf::from(OsStr::from_bytes(&[b"/w/harbor/", name].concat()));
        let how = How::Owner { lock: None };
        Row::new(
            Section::Local,
            String::new(),
            "entry",
            Place::Path(path),
            how,
        )
        .id
    };
    assert_ne!(row(b"\xff"), row(b"\xfe"));
    let path = PathBuf::from(OsStr::from_bytes(b"/w/harbor/\xff"));
    assert_eq!(row(b"\xff"), id("local", &path));
}

/// A group's size is where the space lies, each byte once: with three rows one inside the
/// other, the middle one of unknown size, the innermost is taken off the outermost, and a group
/// with a row of no size is what is known, at least.
#[test]
fn a_group_counts_each_byte_once_also_below_a_row_of_unknown_size() {
    let row = |section, path: &str, bytes: Option<u64>, parent: Option<&Row>| {
        let place = Place::Path(path.into());
        let mut row = Row::new(section, path.into(), "entry", place, How::Held("x".into()));
        row.bytes = bytes;
        row.parent = parent.map(|parent| parent.id.clone());
        row
    };
    let a = row(Section::Local, "/w/a", Some(10_000), None);
    let b = row(Section::Local, "/w/a/b", None, Some(&a));
    let c = row(Section::Backups, "/w/a/b/c", Some(3_000), Some(&b));
    assert_eq!(shares(&[a, b, c]), [Some(7_000), None, Some(3_000)]);
    assert_eq!(measured([Some(7_000), None]), (Some(7_000), true));
    assert_eq!(measured([Some(3_000)]), (Some(3_000), false));
    assert_eq!(measured([None]), (None, true));
}
