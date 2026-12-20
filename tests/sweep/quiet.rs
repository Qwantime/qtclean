//! The Trash row is bound to what the look saw in the Trash, a row names its application when
//! the sweep knows it, and a quiet sweep reads nothing macOS would ask the owner about.
use crate::home::*;
use serde_json::json;

const CHANGED: &str = "Корзина изменилась после проверки. Проверьте ещё раз.";

/// A Trash that changed between the look and the run is kept whole.
fn changed_trash(change: impl FnOnce(&Home)) {
    let home = Home::new();
    home.file(".Trash/second.txt", 4_000);
    home.file(".Trash/album/one.jpg", 2_000);
    let (sweep, _) = home.sweep();
    let trash = rows(&sweep, "trash")[0].clone();
    let again = rows(&home.sweep().0, "trash")[0].clone();
    assert_eq!(id(&again), id(&trash), "an unchanged Trash is the same row");
    assert!(id(&trash).starts_with(&row_id("trash", &home.path(".Trash"))));
    change(&home);
    let before = tree(&home.path(".Trash"));
    let receipt = home.apply(&[id(&trash)]);
    assert_eq!(
        tree(&home.path(".Trash")),
        before,
        "nothing of the Trash is erased"
    );
    assert!(
        receipt["emptied"].is_null() && receipt["freed"] == 0,
        "{receipt}"
    );
    let kept = json!([{"id": id(&trash), "path": home.path(".Trash"), "reason": CHANGED}]);
    assert_eq!(receipt["kept"], kept);
}

#[test]
fn a_trash_that_gained_an_entry_since_the_look_is_kept_whole() {
    changed_trash(|home| {
        home.file(".Trash/deleted by mistake/report.pdf", 9_000);
    });
}

#[test]
fn a_trash_that_lost_an_entry_since_the_look_is_kept_whole() {
    changed_trash(|home| std::fs::remove_file(home.path(".Trash/old.txt")).unwrap());
}

#[test]
fn a_trashed_folder_that_gained_a_file_since_the_look_is_kept_whole() {
    changed_trash(|home| {
        home.file(".Trash/album/two.jpg", 2_000);
    });
}

#[test]
fn a_row_names_the_application_it_belongs_to_when_the_sweep_knows_it() {
    let home = Home::new();
    home.file("Library/Caches/Firefox/Profiles/cache2", 1_000);
    home.file("Library/Logs/com.example.tool/run.log", 1_000);
    let (sweep, _) = home.sweep();
    let bundle = |group: &str, name: &str| row(&sweep, group, name)["bundle"].clone();
    // Browsers that keep their caches under a name of their own are known by the table.
    assert_eq!(bundle("browsers", "Chrome"), json!("com.google.Chrome"));
    assert_eq!(bundle("browsers", "Firefox"), json!("org.mozilla.firefox"));
    // A folder named after a bundle identifier names its application.
    assert_eq!(
        bundle("apps", "com.example.player"),
        json!("com.example.player")
    );
    assert_eq!(
        bundle("logs", "com.example.tool"),
        json!("com.example.tool")
    );
    for (group, name) in [
        ("apps", "loose.cache"),
        ("apps", "CloudKit"),
        ("logs", "Example"),
        ("logs", "app.log"),
        ("tools", "go-build"),
        ("downloads", "notes.txt"),
    ] {
        assert!(bundle(group, name).is_null(), "{group}/{name}");
    }
}

#[test]
fn a_quiet_sweep_with_full_disk_access_looks_everywhere() {
    let home = Home::new();
    assert_eq!(home.sweep_quiet().0, home.sweep().0);
}

#[test]
fn a_quiet_sweep_without_full_disk_access_leaves_the_places_macos_would_ask_about() {
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
    let home = Home::new();
    home.file(
        "Library/Containers/com.apple.Safari/Data/Library/Caches/WebKit/blob",
        6_000,
    );
    home.file(
        "Library/Containers/com.apple.mail/Data/Library/Mail Downloads/A1/invoice.pdf",
        2_000,
    );
    let before = tree(&home.home);
    // macOS refuses the Trash silently to a process without Full Disk Access: that is how the
    // sweep tells. Downloads is closed too, so that a sweep that read it would say so.
    home.close(".Trash");
    home.close("Downloads");
    let (quiet, progress) = home.sweep_quiet();
    let (loud, _) = home.sweep();
    home.open(".Trash");
    home.open("Downloads");
    assert_eq!(tree(&home.home), before);

    for id in ["installers", "downloads", "mail", "screenshots"] {
        let group = group(&quiet, id);
        let said = (&group["state"], &group["bytes"], &group["denied"]);
        assert_eq!(
            said,
            (&json!("unasked"), &json!(null), &json!(null)),
            "{id}"
        );
        assert!(rows(&quiet, id).is_empty(), "{id}");
        let line = progress.iter().find(|line| line["group"] == id).unwrap();
        assert!(line["bytes"].is_null(), "{line}");
    }
    let safari = row(&quiet, "browsers", "com.apple.Safari");
    let said = (&safari["state"], &safari["bytes"], &safari["smart"]);
    assert_eq!(said, (&json!("unasked"), &json!(null), &json!(false)));
    assert_eq!(safari["bundle"], "com.apple.Safari");
    assert_eq!(row(&quiet, "browsers", "Chrome")["state"], "free");
    assert_eq!(group(&quiet, "browsers")["state"], "looked");
    // The Trash is refused and says why. Closed here by its own rights, the cause is
    // `other`; macOS's privacy protection, which answers EPERM, would be `privacy`.
    let trash = group(&quiet, "trash");
    assert_eq!(
        (&trash["state"], &trash["cause"]),
        (&json!("looked"), &json!("other"))
    );
    assert!(trash["denied"].is_string() && rows(&quiet, "trash").is_empty());
    // Caches and logs are looked at as ever.
    for id in ["tools", "apps", "logs"] {
        assert_eq!(group(&quiet, id), group(&loud, id), "{id}");
    }
    // A sweep that is not quiet reads every place and is refused where it is refused.
    assert_eq!(group(&loud, "downloads")["cause"], "other");
    assert_eq!(group(&loud, "mail")["state"], "looked");
    assert_eq!(names(&loud, "mail"), ["A1"]);
}

#[test]
fn a_quiet_run_without_full_disk_access_takes_caches_and_reads_no_downloads() {
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
    let home = Home::new();
    let (sweep, _) = home.sweep();
    let player = row(&sweep, "apps", "com.example.player");
    let notes = row(&sweep, "downloads", "notes.txt");
    home.close(".Trash");
    let receipt = home.apply_quiet(&[id(player), id(notes)]);
    home.open(".Trash");
    assert_eq!(receipt["deleted"][0]["path"], player["path"], "{receipt}");
    assert_eq!(receipt["kept"][0]["id"], notes["id"]);
    assert!(receipt["moved"].as_array().unwrap().is_empty());
    assert!(home.path("Downloads/notes.txt").is_file());
}

#[test]
fn a_quiet_sweep_leaves_a_screenshot_folder_inside_a_place_macos_asks_about_unread() {
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
    let home = Home::new();
    home.screenshots_at("~/Documents/Shots");
    home.file(
        "Documents/Shots/Screenshot 2026-12-03 at 09.00.00.png",
        3_000,
    );
    // A sweep that may read follows the home's own setting, not this Mac's.
    let (loud, _) = home.sweep();
    assert_eq!(
        names(&loud, "screenshots"),
        ["Screenshot 2026-12-03 at 09.00.00.png"]
    );
    let before = tree(&home.home);
    home.close(".Trash");
    home.close("Documents");
    let (quiet, _) = home.sweep_quiet();
    home.open(".Trash");
    home.open("Documents");
    let shots = group(&quiet, "screenshots");
    let said = (&shots["state"], &shots["bytes"], &shots["denied"]);
    assert_eq!(said, (&json!("unasked"), &json!(null), &json!(null)));
    assert_eq!(tree(&home.home), before);
}
