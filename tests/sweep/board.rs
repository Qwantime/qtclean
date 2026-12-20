//! What `sweep` offers, and what it never offers.
use crate::home::*;
use serde_json::json;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

#[test]
fn the_sweep_lists_each_group_with_its_rows_ways_and_default_selection() {
    let home = Home::new();
    let (sweep, progress) = home.sweep();
    let groups = sweep["groups"].as_array().unwrap();
    let ids: Vec<_> = groups.iter().map(|g| g["id"].as_str().unwrap()).collect();
    // No Docker was ever set up in this home: Docker is not asked, and its group is not there.
    assert_eq!(ids, ORDER);
    let ways = ORDER.map(|id| group(&sweep, id)["way"].as_str().unwrap());
    let delete = ["delete"; 5];
    let trash = ["trash"; 4];
    assert_eq!(ways, [&delete[..], &trash[..], &["empty"]].concat()[..]);
    // One progress line per group, with the bytes of the group.
    assert_eq!(progress.len(), ORDER.len());
    for line in &progress {
        let id = line["group"].as_str().unwrap();
        assert_eq!(line["bytes"], group(&sweep, id)["bytes"], "{line}");
    }

    // The inventory's finding is a tool cache, and only there.
    let tool = row(&sweep, "tools", "go-build");
    assert_eq!(tool["path"], json!(home.path("Library/Caches/go-build")));
    assert_eq!(
        (&tool["state"], &tool["smart"]),
        (&json!("free"), &json!(true))
    );
    assert!(tool["bytes"].as_u64().unwrap() >= 200_000);
    assert!(!names(&sweep, "apps").contains(&"go-build".to_owned()));

    assert_eq!(rows(&sweep, "apps")[0]["name"], "com.example.player");
    let player = row(&sweep, "apps", "com.example.player");
    assert!(player["bytes"].as_u64().unwrap() >= 400_000);
    assert!(player["state"] == "free" && player["reason"].is_null());
    assert!(player["changed_at"].is_u64());
    let path = home.path("Library/Caches/com.example.player");
    assert_eq!(id(player), row_id("apps", &path));
    let smart = |group: &str, name: &str| row(&sweep, group, name)["smart"] == true;
    assert!(smart("apps", "com.example.player") && smart("apps", "loose.cache"));
    assert!(!smart("apps", "com.apple.example") && !smart("apps", "CloudKit"));
    // Chrome's cache sits in `Google`, which is listed entry by entry.
    assert_eq!(names(&sweep, "browsers"), ["Chrome"]);
    assert!(!smart("browsers", "Chrome"));
    assert!(smart("logs", "Example") && smart("logs", "app.log"));

    let xcode = group(&sweep, "xcode");
    assert_eq!(
        (&xcode["bytes"], rows(&sweep, "xcode").len()),
        (&json!(0), 0)
    );
    assert!(xcode["denied"].is_null() && xcode["more"].is_null());

    assert_eq!(names(&sweep, "installers"), ["Example.dmg", "Setup.pkg"]);
    assert_eq!(names(&sweep, "downloads"), ["notes.txt"]);
    assert_eq!(
        names(&sweep, "screenshots"),
        [
            "Screenshot 2026-12-01 at 10.00.00.png",
            "Снимок экрана 2026-12-02 в 11.00.00.png"
        ]
    );
    for id in ["installers", "downloads", "screenshots"] {
        let all = rows(&sweep, id).iter();
        assert!(
            all.clone()
                .all(|r| r["smart"] == false && r["state"] == "free")
        );
    }
    let mail = group(&sweep, "mail");
    assert!(rows(&sweep, "mail").is_empty() && mail["denied"].is_null());

    let trash = &rows(&sweep, "trash")[0];
    assert_eq!(
        (&trash["name"], &trash["smart"]),
        (&json!("1"), &json!(false))
    );
    assert_eq!(trash["path"], json!(home.path(".Trash")));

    // A group counts every row; rows come largest first.
    for id in ORDER {
        let sizes: Vec<u64> = rows(&sweep, id)
            .iter()
            .map(|r| r["bytes"].as_u64().unwrap())
            .collect();
        assert_eq!(
            group(&sweep, id)["bytes"],
            sizes.iter().sum::<u64>(),
            "{id}"
        );
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{id}");
    }
}

#[test]
fn folders_that_hold_more_than_cache_are_held_or_left_unticked() {
    let home = Home::new();
    let ide = home.file(
        "Library/Caches/JetBrains/IdeaIC2025.3/LocalHistory/changes",
        4_000,
    );
    home.file("Library/Caches/Google/AndroidStudio2025.1/caches/x", 4_000);
    home.file("Library/Caches/Google/GoogleUpdater/x", 4_000);
    home.file(
        "Library/Caches/pypoetry/virtualenvs/app-py3.12/bin/python",
        4_000,
    );
    home.file("Library/Caches/com.example.tool/checkout/.git/HEAD", 100);
    home.file("Library/Logs/build/.git/HEAD", 100);
    home.file("Downloads/.localized", 0);
    home.file("Desktop/.DS_Store", 6_000);
    home.file("Downloads/.hidden.dmg", 1_000);
    let (sweep, _) = home.sweep();
    let ide_reason =
        "Здесь лежит не только кэш: локальная история IDE. Очистите его в самой программе.";
    for name in ["JetBrains", "AndroidStudio2025.1"] {
        let held = row(&sweep, "apps", name);
        assert_eq!(
            (&held["state"], &held["reason"]),
            (&json!("held"), &json!(ide_reason))
        );
    }
    assert!(ide.exists());
    assert_eq!(row(&sweep, "apps", "GoogleUpdater")["smart"], true);
    let poetry = row(&sweep, "apps", "pypoetry");
    assert_eq!(
        (&poetry["state"], &poetry["smart"]),
        (&json!("free"), &json!(false))
    );
    let git = "Внутри лежит репозиторий Git: его коммиты пропали бы безвозвратно.";
    assert_eq!(row(&sweep, "apps", "com.example.tool")["reason"], git);
    assert_eq!(row(&sweep, "logs", "build")["reason"], git);
    assert!(!names(&sweep, "apps").contains(&"Google".to_owned()));
    // Names with a dot belong to Finder in the owner's own folders.
    assert_eq!(names(&sweep, "downloads"), ["notes.txt"]);
    assert_eq!(names(&sweep, "installers"), ["Example.dmg", "Setup.pkg"]);
    assert_eq!(names(&sweep, "screenshots").len(), 2);
}

/// A cache folder that holds a repository the inventory found and does not offer is held: the
/// repository is a project of its own, as when the inventory offered it.
#[test]
fn a_cache_that_holds_a_root_the_inventory_does_not_offer_is_held() {
    let home = Home::new();
    let go = home.path("Library/Caches/go-build");
    let legacy = go.join("Backups/legacy");
    home.file("Library/Caches/go-build/Backups/legacy/main.go", 1_000);
    home.report_beside(&[finding("go-mac", &go, "rebuildable")], &[&legacy]);
    let (sweep, _) = home.sweep();
    let held = row(&sweep, "tools", "go-build");
    let reason = format!("Здесь находится проект {}.", legacy.display());
    assert_eq!(held["state"], "held", "{held}");
    assert!(
        held["reason"].as_str().unwrap().starts_with(&reason),
        "{held}"
    );
}

#[test]
fn a_forged_inventory_offers_no_tool_and_no_xcode_cache() {
    let home = Home::new();
    let ordinary = home.file("Documents/work/thesis.md", 1_000);
    let project = home.file("Work/app/.svelte-kit/output/x.js", 1_000);
    let elsewhere = home.file("Library/Caches/com.example.notes/db", 1_000);
    let findings = [
        finding("derived", ordinary.parent().unwrap(), "review"),
        finding(
            "svelte-kit",
            project.parent().unwrap().parent().unwrap(),
            "rebuildable",
        ),
        finding("go-mac", elsewhere.parent().unwrap(), "rebuildable"),
        finding(
            "simulator-caches",
            &home.path("Library/Caches/com.apple.example"),
            "rebuildable",
        ),
    ];
    home.report(&findings);
    let (sweep, _) = home.sweep();
    assert!(rows(&sweep, "tools").is_empty() && rows(&sweep, "xcode").is_empty());
}

#[test]
fn caches_behind_a_link_are_not_offered() {
    let home = Home::bare();
    let elsewhere = home.file("Elsewhere/com.example.player/data.bin", 5_000);
    fs::create_dir(home.path("Library")).unwrap();
    symlink(home.path("Elsewhere"), home.path("Library/Caches")).unwrap();
    let (sweep, _) = home.sweep();
    for id in ["apps", "browsers"] {
        assert!(rows(&sweep, id).is_empty(), "{id}");
        assert!(group(&sweep, id)["denied"].is_string(), "{id}");
        // Full Disk Access would not open a link: the cause says so.
        assert_eq!(group(&sweep, id)["cause"], "link", "{id}");
    }
    assert!(elsewhere.exists());
}

#[test]
fn a_screenshot_is_known_by_the_mark_macos_puts_on_it() {
    let home = Home::new();
    let marked = home.file("Desktop/capture-0042.png", 2_000);
    let plain = home.file("Desktop/holiday.png", 2_000);
    let mark = Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.metadata:kMDItemIsScreenCapture", "1"])
        .arg(&marked)
        .status()
        .unwrap();
    assert!(mark.success());
    let (sweep, _) = home.sweep();
    let shots = names(&sweep, "screenshots");
    assert!(shots.contains(&"capture-0042.png".to_owned()), "{shots:?}");
    assert!(!shots.contains(&"holiday.png".to_owned()) && plain.exists());
}

#[test]
fn what_the_inventory_protects_or_names_is_left_to_it() {
    let home = Home::new();
    let kept = home.file("Library/Logs/Keep/audit.log", 3_000);
    let named = home.file("Library/Logs/Tool/run/latest.log", 3_000);
    let go = home.path("Library/Caches/go-build");
    home.report(&[
        finding("go-mac", &go, "rebuildable"),
        finding("audit-trail", kept.parent().unwrap(), "protected"),
        finding("tool-runs", named.parent().unwrap(), "review"),
    ]);
    let (sweep, _) = home.sweep();
    assert_eq!(names(&sweep, "logs"), ["Example", "app.log"]);
}

#[test]
fn a_place_that_cannot_be_read_is_denied_and_never_empty() {
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
    let home = Home::new();
    let logs = home.path("Library/Logs");
    fs::set_permissions(&logs, fs::Permissions::from_mode(0o000)).unwrap();
    let (sweep, _) = home.sweep();
    fs::set_permissions(&logs, fs::Permissions::from_mode(0o755)).unwrap();
    let denied = group(&sweep, "logs")["denied"].as_str().unwrap();
    // Its own rights closed it: Full Disk Access would not open it.
    assert_eq!(denied, "Права доступа этой папки не дают её прочитать.");
    assert_eq!(group(&sweep, "logs")["cause"], "other");
    assert_eq!(group(&sweep, "logs")["state"], "looked");
    assert!(group(&sweep, "apps")["cause"].is_null());
    assert!(rows(&sweep, "logs").is_empty());
}

#[test]
fn a_cache_with_more_than_cache_inside_is_held() {
    let home = Home::new();
    home.file(
        "Library/Caches/com.example.archive/old/backups/db.sql",
        2_000,
    );
    home.file(
        "Library/Caches/IntelliJIdea2019.3/LocalHistory/changes",
        2_000,
    );
    home.file("Library/Logs/com.example.tool/recovery/state", 2_000);
    let (sweep, _) = home.sweep();
    let reason = |group: &str, name: &str| row(&sweep, group, name)["reason"].clone();
    let named = "Внутри лежит папка с защищённым именем: backups.";
    assert_eq!(reason("apps", "com.example.archive"), named);
    let ide = "Здесь лежит не только кэш: локальная история IDE. Очистите его в самой программе.";
    assert_eq!(reason("apps", "IntelliJIdea2019.3"), ide);
    let recovery = "Внутри лежит папка с защищённым именем: recovery.";
    assert_eq!(reason("logs", "com.example.tool"), recovery);
}

#[test]
fn a_google_folder_that_cannot_be_listed_is_one_held_row_of_apps() {
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
    let home = Home::bare();
    home.file("Library/Caches/com.example.player/data.bin", 5_000);
    let google = home.path("Library/Caches/Google");
    let held = |sweep: &serde_json::Value| {
        for id in ["apps", "browsers"] {
            assert!(group(sweep, id)["denied"].is_null(), "{id}: {sweep}");
        }
        let google = row(sweep, "apps", "Google");
        assert_eq!(google["state"], "held", "{google}");
        assert!(google["reason"].is_string());
        assert_eq!(row(sweep, "apps", "com.example.player")["state"], "free");
    };
    fs::write(&google, b"not a folder").unwrap();
    held(&home.sweep().0);
    fs::remove_file(&google).unwrap();
    symlink(home.path("Library/Caches/com.example.player"), &google).unwrap();
    held(&home.sweep().0);
    fs::remove_file(&google).unwrap();
    fs::create_dir(&google).unwrap();
    fs::set_permissions(&google, fs::Permissions::from_mode(0o000)).unwrap();
    let (sweep, _) = home.sweep();
    fs::set_permissions(&google, fs::Permissions::from_mode(0o755)).unwrap();
    held(&sweep);
}
