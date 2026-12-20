//! Where a record goes: names by day with `-2` for another project of one name, reserved when
//! chosen and let go however a run ends, and what a run that died left taken back.
use super::*;
use crate::projects::records::index::Note;
use serde_json::json;
use std::{process::Command, time::Duration};

const DAY: &str = "2026-12-19";

fn note(root: &Path, file: &Path) -> Note {
    Note::of(&json!({"title": "Гавань"}), "id", root, file, 1)
}
fn folder() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Записки");
    fs::create_dir_all(&folder).unwrap();
    (temp, folder)
}

#[test]
fn a_record_of_another_project_of_the_same_name_takes_the_next_number() {
    let (_temp, folder) = folder();
    let (harbor, other) = (Path::new("/w/harbor"), Path::new("/w/sea/harbor"));
    let mut index = Index::default();
    let mut first = place(&index, &folder, harbor, DAY).unwrap();
    assert_eq!(first.file, folder.join("harbor-2026-12-19.md"));
    let draft = format!(".harbor-2026-12-19.writing-{}.md", std::process::id());
    assert_eq!(first.draft, folder.join(draft));
    // The name is taken the moment it is chosen: another `harbor` meanwhile gets the next.
    assert_eq!(fs::read(&first.file).unwrap(), b"");
    let second = place(&index, &folder, other, DAY).unwrap();
    assert_eq!(second.file, folder.join("harbor-2026-12-19-2.md"));
    fs::write(&first.file, "# harbor").unwrap();
    first.keep();
    let file = first.file.clone();
    drop(first);
    index.note(note(harbor, &file));
    // The same project on the same day gets its file again, to replace once written; a run
    // that fails leaves it as it was.
    let again = place(&index, &folder, harbor, DAY).unwrap();
    assert_eq!(again.file, file);
    drop(again);
    assert_eq!(fs::read_to_string(&file).unwrap(), "# harbor");
    // A name let go while empty is free again; one no note names is nobody's to replace.
    let second_file = second.file.clone();
    drop(second);
    assert!(!second_file.exists());
    fs::write(&second_file, "mine").unwrap();
    let third = place(&index, &folder, Path::new("/w/x/harbor"), DAY).unwrap();
    assert_eq!(third.file, folder.join("harbor-2026-12-19-3.md"));
}

/// A note counts only while its file is there: with the file gone, the project's next run
/// reserves the name like any other, and another project of the same name cannot take it too.
#[test]
fn a_note_whose_file_is_gone_does_not_hold_the_name_for_two() {
    let (_temp, folder) = folder();
    let harbor = Path::new("/w/harbor");
    let mut index = Index::default();
    index.note(note(harbor, &folder.join("harbor-2026-12-19.md")));
    let ours = place(&index, &folder, harbor, DAY).unwrap();
    assert_eq!(fs::read(&ours.file).unwrap(), b"");
    let theirs = place(&index, &folder, Path::new("/w/sea/harbor"), DAY).unwrap();
    assert_ne!(ours.file, theirs.file);
}

/// A run that panics lets go of what it reserved and drafted, as one that fails does.
#[test]
fn a_run_that_panics_lets_go_of_its_name_and_its_draft() {
    let (_temp, folder) = folder();
    let index = Index::default();
    let reserved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let place = place(&index, &folder, Path::new("/w/harbor"), DAY).unwrap();
        fs::write(&place.draft, "# half").unwrap();
        panic!("{}", place.file.display());
    }));
    let file = folder.join("harbor-2026-12-19.md");
    assert!(reserved.is_err());
    assert_eq!(
        fs::read_dir(&folder).unwrap().count(),
        0,
        "{}",
        file.display()
    );
}

/// What a run that died left: an empty reservation older than any run lasts is taken back
/// instead of moving on to `-2`, one that is young is another run's, and a draft whose writer
/// is gone is removed.
#[test]
fn what_a_run_that_died_left_is_taken_back() {
    let (_temp, folder) = folder();
    let index = Index::default();
    let file = folder.join("harbor-2026-12-19.md");
    fs::write(&file, "").unwrap();
    let young = place(&index, &folder, Path::new("/w/sea/harbor"), DAY).unwrap();
    assert_eq!(young.file, folder.join("harbor-2026-12-19-2.md"));
    drop(young);
    let old = SystemTime::now() - (LIMIT + GRACE + Duration::from_secs(60));
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let mut gone = Command::new("/bin/sh")
        .args(["-c", "exit 0"])
        .spawn()
        .unwrap();
    let pid = gone.id();
    gone.wait().unwrap();
    let dead = folder.join(format!(".harbor-2026-12-19.writing-{pid}.md"));
    let alive = folder.join(format!(
        ".harbor-2026-12-19-2.writing-{}.md",
        std::process::id()
    ));
    fs::write(&dead, "# half").unwrap();
    fs::write(&alive, "# half").unwrap();
    let taken = place(&index, &folder, Path::new("/w/harbor"), DAY).unwrap();
    assert_eq!(taken.file, file);
    let age = fs::metadata(&file)
        .unwrap()
        .modified()
        .unwrap()
        .elapsed()
        .unwrap();
    assert!(age < LIMIT, "{age:?}");
    assert!(!dead.exists() && alive.exists());
}

#[test]
fn a_file_name_is_one_line_without_leading_dots_and_at_most_200_bytes() {
    let cases = [
        ("/w/harbor", "harbor"),
        ("/w/.hidden", "hidden"),
        ("/w/--.-x", "x"),
        ("/w/гавань\u{202e}\nOwner", "гаваньOwner"),
        ("/w/...", "project"),
        ("/", "project"),
    ];
    for (root, expected) in cases {
        assert_eq!(stem(Path::new(root)), expected, "{root:?}");
    }
    let long = format!("/w/x{}", "я".repeat(300));
    let cut = stem(Path::new(&long));
    assert_eq!((cut.len(), cut.chars().count()), (199, 100));
}
