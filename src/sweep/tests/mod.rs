mod docker;
mod run;

use super::{
    apply::pick,
    inside,
    names::{self, *},
    places::*,
    row::row_id,
    *,
};
use crate::{catalog::Catalog, model::digest};
use std::{fs, os::unix::fs::symlink};

fn rows(kind: Kind, home: &Path, names: &[(&str, u64, bool)]) -> Group {
    let rows = names.iter().map(|(name, bytes, held)| {
        let held = held.then(|| "занят".to_owned());
        Row::new(kind, (*name).into(), home.join(name), *bytes, held)
    });
    Group::new(kind, rows.collect(), None)
}

#[test]
fn ids_choose_only_free_rows_of_the_fresh_sweep_and_a_path_chooses_nothing() {
    let home = Path::new("/home/someone/Library/Caches");
    let groups = [
        rows(
            Kind::Apps,
            home,
            &[("com.example.player", 10, false), ("busy", 5, true)],
        ),
        rows(
            Kind::Logs,
            Path::new("/home/someone/Library/Logs"),
            &[("app.log", 1, false)],
        ),
    ];
    let player = groups[0].rows[0].id.clone();
    let busy = groups[0].rows[1].id.clone();
    let log = groups[1].rows[0].id.clone();
    let path = home.join("com.example.player").display().to_string();
    let take = [
        log,
        player.clone(),
        path.clone(),
        busy,
        player,
        "f".repeat(64),
    ];
    let (chosen, kept) = pick(&groups, &take);
    let names: Vec<_> = chosen
        .iter()
        .map(|(kind, row)| (*kind, row.name.as_str()))
        .collect();
    assert_eq!(
        names,
        [(Kind::Logs, "app.log"), (Kind::Apps, "com.example.player")]
    );
    // The path is an id like any other the sweep does not have; a repeated id counts once.
    let kept = serde_json::to_value(&kept).unwrap();
    assert_eq!(kept.as_array().unwrap().len(), 3);
    assert_eq!(
        (&kept[0]["id"], &kept[0]["path"]),
        (&path.into(), &serde_json::Value::Null)
    );
    assert_eq!(kept[1]["reason"], "занят");
    assert!(kept[2]["path"].is_null());
}

#[test]
fn a_row_id_is_the_digest_of_its_group_and_path() {
    let path = Path::new("/home/someone/Library/Caches/com.example.player");
    let seed = format!(r#"["sweep-row-v1","apps","{}"]"#, path.display());
    assert_eq!(row_id(Kind::Apps, path), digest(seed.as_bytes()));
    assert_ne!(row_id(Kind::Apps, path), row_id(Kind::Browsers, path));
}

#[test]
fn a_group_shows_its_largest_rows_and_counts_the_rest() {
    let names: Vec<(String, u64)> = (0..SHOWN as u64 + 5)
        .map(|i| (format!("c{i}"), i))
        .collect();
    let list: Vec<(&str, u64, bool)> = names.iter().map(|(n, b)| (n.as_str(), *b, false)).collect();
    let group = rows(Kind::Apps, Path::new("/h"), &list).shown();
    assert_eq!(group.rows.len(), SHOWN);
    assert_eq!(group.rows[0].bytes, Some(SHOWN as u64 + 4));
    assert_eq!(
        group.more,
        Some(More {
            count: 5,
            bytes: 1 + 2 + 3 + 4
        })
    );
    assert_eq!(group.bytes, Some((0..SHOWN as u64 + 5).sum::<u64>()));
}

#[test]
fn names_are_sorted_by_the_tables() {
    for name in [
        "com.google.Chrome.canary",
        "BraveSoftware",
        "Firefox",
        "zen",
    ] {
        assert!(browser(name), "{name}");
    }
    for name in [
        "Google",
        "com.google.GoogleUpdater",
        "com.example.zen",
        "Zenith",
    ] {
        assert!(!browser(name), "{name}");
    }
    assert!(chrome("Chrome") && chrome("Chrome Canary") && !chrome("AndroidStudio2025.1"));
    for name in [
        "com.apple.Safari",
        "com.apple",
        "CloudKit",
        "familycircled",
        "GeoServices",
    ] {
        assert!(apple(name), "{name}");
    }
    assert!(!apple("com.applesauce.cache") && !apple("com.example.player"));
    assert!(matches!(care("JetBrains"), Some(Care::Held(_))));
    assert!(matches!(care("AndroidStudio2025.1"), Some(Care::Held(_))));
    assert!(matches!(care("pypoetry"), Some(Care::Unticked)));
    assert!(care("com.example.player").is_none() && care("Android").is_none());
    assert!(Kind::Apps.smart("com.example.player") && !Kind::Apps.smart("pypoetry"));
    assert!(installer("Tool.DMG") && installer("x.pkg") && installer("os.iso"));
    assert!(installer("Xcode.xip") && !installer("dmg") && !installer("notes.txt"));
    let shot = |name: &str| screenshot(Path::new("/nowhere").join(name).as_path(), name);
    assert!(shot("Screenshot 2026-12-01 at 10.00.00.png"));
    assert!(shot("Screen Shot 2019-01-01 at 1.00.00 PM.png"));
    assert!(shot("Снимок экрана 2026-12-02 в 11.00.00.png"));
    assert!(shot("Запись экрана 2026-12-02 в 11.00.00.mov"));
    assert!(!shot("holiday.png"));
}

#[test]
fn only_built_in_home_rules_at_their_own_paths_make_tool_and_xcode_rows() {
    let catalog = Catalog::load(None).unwrap();
    let home = Path::new("/home/someone");
    let row = |rule: &str, path: &Path, verdict: &str| -> crate::scope::Row {
        serde_json::from_value(serde_json::json!({"id": rule, "rule": rule, "path": path,
            "action": null, "verdict": verdict, "group": "packages"}))
        .unwrap()
    };
    let at = |inside: &str| home.join(inside);
    let finds = |kind: Kind, rule: &str, path: PathBuf, verdict: &str| {
        kind.finds(&row(rule, &path, verdict), home, &catalog)
    };
    let go = at("Library/Caches/go-build");
    assert!(finds(Kind::Tools, "go-mac", go.clone(), "rebuildable"));
    assert!(!finds(Kind::Xcode, "go-mac", go.clone(), "rebuildable"));
    // The verdict comes from the catalog, not from the report.
    assert!(finds(Kind::Tools, "go-mac", go, "protected"));
    assert!(!finds(
        Kind::Tools,
        "npm-npx",
        at(".npm/_npx"),
        "rebuildable"
    ));
    let simulator = at("Library/Developer/CoreSimulator/Caches");
    assert!(!finds(
        Kind::Tools,
        "simulator-caches",
        simulator.clone(),
        "rebuildable"
    ));
    assert!(finds(
        Kind::Xcode,
        "simulator-caches",
        simulator,
        "rebuildable"
    ));
    let derived = at("Library/Developer/Xcode/DerivedData");
    assert!(finds(Kind::Xcode, "derived", derived, "review"));
    // A rule at another path, a project rule, an unknown rule, a path outside the home.
    assert!(!finds(
        Kind::Xcode,
        "derived",
        at("Documents/work"),
        "review"
    ));
    assert!(!finds(
        Kind::Tools,
        "go-mac",
        at("Library/Caches/other"),
        "rebuildable"
    ));
    let kit = at("Work/app/.svelte-kit");
    assert!(!finds(Kind::Tools, "svelte-kit", kit, "rebuildable"));
    assert!(!finds(
        Kind::Tools,
        "made-up",
        at("Library/Caches/pip"),
        "rebuildable"
    ));
    let outside = PathBuf::from("/opt/Library/Caches/go-build");
    assert!(!finds(Kind::Tools, "go-mac", outside, "rebuildable"));
    // A rule that ends in `*` matches by the start of the name, as the catalog does.
    let install = at(".cache/codex-runtimes/codex-runtime-install-42");
    assert!(catalog.home_rule("codex-install", home, &install).is_some());
    assert!(
        catalog
            .home_rule("codex-install", home, &at(".cache/codex-runtimes/other"))
            .is_none()
    );
}

#[test]
fn mounted_images_are_read_from_the_property_list() {
    let plist = "<dict><key>images</key><array><dict><key>image-path</key>\n\t<string>/Users/a/Downloads/R&amp;D &lt;1&gt;.dmg</string>\
        <key>other</key><string>x</string></dict><dict><key>image-path</key><string>/b.iso</string></dict></array></dict>";
    assert_eq!(
        image_paths(plist),
        [
            PathBuf::from("/Users/a/Downloads/R&D <1>.dmg"),
            PathBuf::from("/b.iso")
        ]
    );
    assert!(image_paths("<dict><key>images</key><array/></dict>").is_empty());
}

#[test]
fn deletion_never_follows_a_link_and_counts_what_stays() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let (cache, outside) = (root.join("cache"), root.join("outside"));
    fs::create_dir_all(outside.join("folder")).unwrap();
    fs::write(outside.join("folder/keep"), b"keep").unwrap();
    fs::write(outside.join("file"), b"file").unwrap();
    fs::create_dir_all(cache.join("deep/deeper")).unwrap();
    fs::write(cache.join("deep/deeper/blob"), vec![1u8; 10_000]).unwrap();
    fs::write(cache.join("top"), b"top").unwrap();
    symlink(outside.join("folder"), cache.join("to-folder")).unwrap();
    symlink(outside.join("file"), cache.join("deep/to-file")).unwrap();
    symlink("nowhere", cache.join("dangling")).unwrap();
    // A folder that does not let its entries go.
    fs::create_dir(cache.join("sealed")).unwrap();
    fs::write(cache.join("sealed/a"), b"a").unwrap();
    fs::write(cache.join("sealed/b"), b"b").unwrap();
    fs::set_permissions(cache.join("sealed"), fs::Permissions::from_mode(0o555)).unwrap();

    let tally = remove::delete(&cache).unwrap();
    fs::set_permissions(cache.join("sealed"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(tally.stayed, 2, "{tally:?}");
    assert!(
        tally
            .first
            .as_ref()
            .unwrap()
            .0
            .starts_with(cache.join("sealed"))
    );
    let left: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["sealed"]);
    assert_eq!(fs::read(outside.join("folder/keep")).unwrap(), b"keep");
    assert_eq!(fs::read(outside.join("file")).unwrap(), b"file");

    // A file is removed itself; a path through a link is never opened.
    assert_eq!(remove::delete(&cache.join("sealed/a")).unwrap().removed, 1);
    let link = root.join("link");
    symlink(&outside, &link).unwrap();
    assert!(remove::delete(&link.join("folder")).is_err());
    remove::delete(&link).unwrap();
    assert!(!link.exists() && outside.join("folder/keep").exists());
}

#[test]
fn a_fifo_a_socket_and_an_entry_already_gone_are_no_failure() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().canonicalize().unwrap().join("c");
    fs::create_dir(&cache).unwrap();
    let fifo = std::ffi::CString::new(cache.join("pipe").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let _socket = std::os::unix::net::UnixListener::bind(cache.join("sock")).unwrap();
    fs::write(cache.join("plain"), b"x").unwrap();
    let tally = remove::delete(&cache).unwrap();
    assert_eq!((tally.removed, tally.stayed), (3, 0), "{tally:?}");
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    let gone = remove::delete(&cache.join("never-there")).unwrap();
    assert_eq!((gone.removed, gone.stayed), (0, 0));
}

#[test]
fn a_reason_for_what_stayed_always_names_something() {
    let object = Path::new("/home/someone/Library/Caches/com.example.player");
    let error = std::io::Error::from_raw_os_error(libc::EACCES);
    let itself = apply::left(object, 1, object, &error);
    assert!(
        itself.contains("«com.example.player»") && !itself.contains("«»"),
        "{itself}"
    );
    let inside = apply::left(object, 3, &object.join("sub/db"), &error);
    assert!(
        inside.contains("3") && inside.contains("«sub/db»"),
        "{inside}"
    );
}

#[test]
fn a_bounded_walk_holds_what_it_finds_inside_and_what_it_cannot_finish() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let make = |inside: &str| {
        let path = root.join(inside);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    };
    for i in 0..20 {
        make(&format!("wide/f{i}"));
    }
    assert_eq!(
        inside::walk(&root.join("wide"), 10).as_deref(),
        Some(inside::BIG)
    );
    assert_eq!(inside::walk(&root.join("wide"), 100), None);
    make("repo/a/b/.git/HEAD");
    assert_eq!(
        inside::walk(&root.join("repo"), 100).as_deref(),
        Some(inside::GIT)
    );
    make("ide/IntelliJIdea2019.3/LocalHistory/changes.storageData");
    assert_eq!(
        inside::walk(&root.join("ide"), 100).as_deref(),
        Some(names::IDE)
    );
    make("kept/old/Backups/db.sql");
    let reason = inside::walk(&root.join("kept"), 100).unwrap();
    assert_eq!(reason, "Внутри лежит папка с защищённым именем: Backups.");
    // The walk is bounded in depth as well: deeper than five levels it does not look.
    make("deep/1/2/3/4/5/.git/HEAD");
    assert_eq!(inside::walk(&root.join("deep"), 100), None);
    make("file.cache");
    assert_eq!(inside::walk(&root.join("file.cache"), 100), None);
}

#[test]
fn only_the_privacy_protection_is_the_privacy_cause() {
    use crate::sweep::look::refusal;
    let privacy = refusal(std::io::Error::from_raw_os_error(libc::EPERM));
    let rights = refusal(std::io::Error::from_raw_os_error(libc::EACCES));
    assert_eq!(privacy.cause, Cause::Privacy);
    assert!(privacy.said.contains("«Полном доступе к диску»"));
    assert_eq!(rights.cause, Cause::Other);
}

#[test]
fn a_silent_look_never_resolves_a_screenshot_folder_where_macos_asks() {
    let home = Path::new("/home/someone");
    let never = |path: &Path| -> bool { panic!("resolved {path:?}") };
    for said in ["~/Desktop/Shots", "/home/someone/Documents/Shots"] {
        let folder = places::screenshot_folder(home, Some(said), true, &never);
        assert!(places::asks(home, &folder), "{folder:?}");
    }
    // Elsewhere, and in a look that may read, the location is resolved as before.
    let real = |_: &Path| true;
    let pictures = places::screenshot_folder(home, Some("~/Pictures/Shots"), true, &real);
    assert_eq!(pictures, home.join("Pictures/Shots"));
    let gone = |_: &Path| false;
    let desktop = places::screenshot_folder(home, Some("~/Desktop/Shots"), false, &gone);
    assert_eq!(desktop, home.join("Desktop"));
    assert_eq!(
        places::screenshot_folder(home, None, false, &real),
        home.join("Desktop")
    );
}
