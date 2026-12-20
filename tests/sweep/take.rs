//! What `sweep-apply` takes, and what it keeps.
use crate::home::*;
use serde_json::json;
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

#[test]
fn caches_and_logs_lose_their_contents_and_keep_their_folders() {
    let home = Home::new();
    let (sweep, _) = home.sweep();
    let player = row(&sweep, "apps", "com.example.player");
    let log = row(&sweep, "logs", "Example");
    let receipt = home.apply(&[id(player), id(log)]);
    for folder in ["Library/Caches/com.example.player", "Library/Logs/Example"] {
        let folder = home.path(folder);
        assert!(folder.is_dir(), "the folder stays");
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            0,
            "its contents are gone"
        );
    }
    assert!(receipt["kept"].as_array().unwrap().is_empty(), "{receipt}");
    assert!(receipt["moved"].as_array().unwrap().is_empty() && receipt["emptied"].is_null());
    let deleted = receipt["deleted"].as_array().unwrap();
    assert_eq!(deleted.len(), 2);
    for (done, before) in deleted.iter().zip([player, log]) {
        assert_eq!(done["path"], before["path"]);
        assert_eq!(done["bytes"], before["bytes"], "{receipt}");
    }
    let total = player["bytes"].as_u64().unwrap() + log["bytes"].as_u64().unwrap();
    assert_eq!(receipt["freed"].as_u64(), Some(total));
    // What the volume got back is read from the volume itself.
    assert!(receipt["gained"].is_u64(), "{receipt}");
    assert!(home.path("Library/Caches/loose.cache").is_file());
    assert!(home.path("Library/Logs/app.log").is_file());

    let again = home.apply(&[id(player), id(log)]);
    assert!(again["kept"].as_array().unwrap().is_empty(), "{again}");
    assert!(again["deleted"].as_array().unwrap().is_empty());
    assert_eq!(again["freed"], 0);

    // A plain cache file is removed itself.
    let file = row(&sweep, "apps", "loose.cache");
    let receipt = home.apply(&[id(file)]);
    assert!(!home.path("Library/Caches/loose.cache").exists());
    assert_eq!(receipt["deleted"][0]["bytes"], file["bytes"]);
}

#[test]
fn links_are_never_followed_out_of_a_cache() {
    let home = Home::new();
    let outside = TempDir::new().unwrap();
    let outside = outside.path().canonicalize().unwrap();
    fs::create_dir(outside.join("folder")).unwrap();
    fs::write(outside.join("folder/keep.txt"), b"keep").unwrap();
    fs::write(outside.join("target.txt"), b"target").unwrap();
    let caches = home.path("Library/Caches");
    symlink(outside.join("folder"), caches.join("linked")).unwrap();
    fs::create_dir(caches.join("real")).unwrap();
    fs::write(caches.join("real/own.bin"), vec![1u8; 9_000]).unwrap();
    symlink(outside.join("target.txt"), caches.join("real/link")).unwrap();
    symlink(outside.join("folder"), caches.join("real/folder-link")).unwrap();

    let (sweep, _) = home.sweep();
    let linked = row(&sweep, "apps", "linked");
    assert_eq!(
        (&linked["state"], &linked["smart"]),
        (&json!("held"), &json!(false))
    );
    assert!(linked["reason"].as_str().unwrap().contains("ссылк"));
    let real = row(&sweep, "apps", "real");
    let receipt = home.apply(&[id(linked), id(real)]);

    assert_eq!(receipt["kept"][0]["path"], json!(caches.join("linked")));
    assert!(caches.join("linked").is_symlink());
    assert_eq!(fs::read_dir(caches.join("real")).unwrap().count(), 0);
    assert_eq!(fs::read(outside.join("target.txt")).unwrap(), b"target");
    assert_eq!(fs::read(outside.join("folder/keep.txt")).unwrap(), b"keep");
}

#[test]
fn a_cache_with_a_file_open_in_a_running_process_is_held_and_kept() {
    let home = Home::new();
    let busy = home.file("Library/Caches/com.example.busy/db", 5_000);
    // The test itself is the running process; the engine counts every process but its own.
    let _open = fs::File::open(&busy).unwrap();
    let (sweep, _) = home.sweep();
    let held = row(&sweep, "apps", "com.example.busy");
    assert_eq!(
        (&held["state"], &held["smart"]),
        (&json!("held"), &json!(false))
    );
    assert!(
        held["reason"].as_str().unwrap().contains("процесс"),
        "{held}"
    );
    let receipt = home.apply(&[id(held)]);
    assert_eq!(receipt["kept"][0]["path"], json!(busy.parent().unwrap()));
    assert!(receipt["deleted"].as_array().unwrap().is_empty());
    assert!(busy.is_file());
}

#[test]
fn only_ids_of_the_fresh_sweep_reach_anything() {
    let home = Home::new();
    let (sweep, _) = home.sweep();
    let vanished = id(row(&sweep, "apps", "loose.cache")).to_owned();
    fs::remove_file(home.path("Library/Caches/loose.cache")).unwrap();
    let before = tree(&home.home);
    // A row of the downloads under the id of a cache: the group decides what happens to it.
    let foreign = row_id("apps", &home.path("Downloads/notes.txt"));
    let made_up = "0".repeat(64);
    let path = home.path("Library/Caches/com.example.player");
    let receipt = home.apply(&[&foreign, &made_up, &vanished, path.to_str().unwrap()]);
    let kept = receipt["kept"].as_array().unwrap();
    assert_eq!(kept.len(), 4, "{receipt}");
    assert!(kept.iter().all(|k| k["reason"].is_string()));
    assert!(receipt["deleted"].as_array().unwrap().is_empty());
    assert_eq!(receipt["freed"], 0);
    assert_eq!(tree(&home.home), before);
}

#[test]
fn a_forged_inventory_deletes_nothing() {
    let home = Home::new();
    let ordinary = home.file("Documents/work/thesis.md", 1_000);
    let project = home.file("Work/app/.svelte-kit/output/x.js", 1_000);
    let elsewhere = home.file("Library/Caches/com.example.notes/db", 1_000);
    let (ordinary, elsewhere) = (ordinary.parent().unwrap(), elsewhere.parent().unwrap());
    let project = project.parent().unwrap().parent().unwrap();
    home.report(&[
        finding("derived", ordinary, "review"),
        finding("svelte-kit", project, "rebuildable"),
        finding("go-mac", elsewhere, "rebuildable"),
    ]);
    let before = tree(&home.home);
    let ids = [
        row_id("xcode", ordinary),
        row_id("tools", project),
        row_id("tools", elsewhere),
    ];
    let receipt = home.apply(&ids.each_ref().map(String::as_str));
    assert_eq!(receipt["kept"].as_array().unwrap().len(), 3, "{receipt}");
    assert_eq!(receipt["freed"], 0);
    assert_eq!(tree(&home.home), before);
}

#[test]
fn an_entry_the_inventory_protects_is_never_taken() {
    let home = Home::new();
    let kept = home.file("Library/Logs/Keep/audit.log", 3_000);
    let go = home.path("Library/Caches/go-build");
    let folder = kept.parent().unwrap();
    home.report(&[
        finding("go-mac", &go, "rebuildable"),
        finding("audit-trail", folder, "protected"),
    ]);
    let receipt = home.apply(&[row_id("logs", folder).as_str()]);
    assert_eq!(receipt["kept"].as_array().unwrap().len(), 1, "{receipt}");
    assert!(kept.is_file());
}

#[test]
fn owner_files_go_to_the_finder_trash_and_the_trash_row_empties_only_its_folder() {
    let home = Home::new();
    let (sweep, _) = home.sweep();
    let image = row(&sweep, "installers", "Example.dmg");
    let notes = row(&sweep, "downloads", "notes.txt");
    let receipt = home.apply(&[id(image), id(notes)]);
    let moved = receipt["moved"].as_array().unwrap().clone();
    // What went to the owner's Trash leaves it again before anything else is checked.
    let mut back = Vec::new();
    for transfer in &moved {
        let trash = PathBuf::from(transfer["trash"].as_str().unwrap());
        back.push((fs::read(&trash).unwrap().len(), transfer["source"].clone()));
        fs::remove_file(&trash).unwrap();
    }
    assert_eq!(moved.len(), 2, "{receipt}");
    assert_eq!(back[0], (120_000, image["path"].clone()));
    assert_eq!(back[1], (5_000, notes["path"].clone()));
    assert!(!home.path("Downloads/Example.dmg").exists());
    assert!(home.path("Downloads/Setup.pkg").is_file());
    assert_eq!(receipt["freed"], 0, "the Trash does not free space yet");

    let trash = &rows(&sweep, "trash")[0];
    let receipt = home.apply(&[id(trash)]);
    assert!(home.path(".Trash").is_dir());
    assert_eq!(fs::read_dir(home.path(".Trash")).unwrap().count(), 0);
    assert_eq!(receipt["emptied"]["count"], 1, "{receipt}");
    assert_eq!(receipt["emptied"]["bytes"], trash["bytes"]);
    assert_eq!(receipt["freed"], trash["bytes"]);
    assert!(home.path("Desktop/plan.txt").is_file());
}

#[test]
fn a_name_with_a_newline_round_trips_through_the_json_and_its_id_takes_the_row() {
    let home = Home::new();
    let name = "odd\nname\u{7}\t\"quoted\"";
    let folder = home.path("Library/Caches").join(name);
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("x"), vec![1u8; 4_000]).unwrap();
    let (sweep, _) = home.sweep();
    let odd = row(&sweep, "apps", name);
    assert_eq!(odd["path"], json!(folder));
    assert_eq!(id(odd), row_id("apps", &folder));
    let receipt = home.apply(&[id(odd)]);
    assert_eq!(receipt["deleted"][0]["path"], json!(folder));
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    assert!(Path::new(&folder).is_dir());
}
