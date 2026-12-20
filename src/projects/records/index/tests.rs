//! The index of records: notes kept by two runs at once, a file of another shape kept as far as
//! it fits and set aside only when written over, one that is no file refused, and the looks of
//! the survey and of the list at disks that do not answer.
use super::*;
use crate::projects::records::hang;
use serde_json::json;
use std::thread;

fn note(root: &Path, file: &Path, at: u64) -> Note {
    let result = json!({"title": "Гавань", "partial": true, "cards": 4, "kept": 30,
        "dropped": 1, "state": "active", "model": "m", "usage": {"cost_usd": 0.2}});
    Note::of(&result, "id", root, file, at)
}
fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Each run reads, notes and writes under the lock: none of their notes is lost.
#[test]
fn runs_that_end_together_lose_no_note() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("app");
    thread::scope(|scope| {
        for n in 0..16u64 {
            let config = &config;
            scope.spawn(move || {
                let lock = lock(config).unwrap();
                let (mut index, damage) = Index::read(config).unwrap();
                let file = PathBuf::from(format!("/r/harbor-{n}.md"));
                index.note(note(Path::new("/w/harbor"), &file, n));
                index.save(config, &lock, &damage).unwrap();
            });
        }
    });
    assert_eq!(Index::load(&config).notes.len(), 16);
}

/// Another build wrote a note this one cannot read: the others are kept, and the old file is
/// set aside only when a new one is written over it. A file that is not JSON is set aside the
/// same way and a new list begun.
#[test]
fn an_index_of_another_shape_keeps_what_fits_and_is_set_aside_before_it_is_written_over() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path();
    let good = serde_json::to_value(note(Path::new("/w/harbor"), Path::new("/r/a.md"), 1));
    let written = json!({"notes": [good.unwrap(), {"file": "/r/b.md", "version": 2}]});
    fs::write(config.join(FILE), written.to_string()).unwrap();
    let (index, damage) = Index::read(config).unwrap();
    assert_eq!((index.notes.len(), &damage), (1, &Damage::Dropped(1)));
    let listed = damage.said(None).unwrap();
    assert_eq!(
        listed,
        "В records.json не прочитано записей: 1; они не учтены."
    );
    assert_eq!(names(config), ["records.json"]);
    let lock = lock(config).unwrap();
    let aside = index.save(config, &lock, &damage).unwrap().unwrap();
    assert!(
        aside.starts_with("records.damaged-") && aside.ends_with(".json"),
        "{aside}"
    );
    let kept = fs::read_to_string(config.join(&aside)).unwrap();
    assert_eq!(kept, written.to_string());
    let said = damage.said(Some(&aside)).unwrap();
    assert!(said.contains(&format!("сохранён как {aside}")), "{said}");
    assert_eq!(Index::read(config).unwrap().1, Damage::None);
    assert_eq!(Index::load(config).notes.len(), 1);

    fs::write(config.join(FILE), "").unwrap();
    let (index, damage) = Index::read(config).unwrap();
    assert_eq!((index.notes.len(), &damage), (0, &Damage::Foreign));
    let aside = index.save(config, &lock, &damage).unwrap().unwrap();
    assert!(
        damage
            .said(Some(&aside))
            .unwrap()
            .contains("список начат заново")
    );
}

/// A `records.json` that is no regular file, or larger than an index grows, is refused and
/// left as it is.
#[test]
fn an_index_that_is_no_file_or_too_large_is_refused_and_left_alone() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path();
    fs::create_dir_all(config.join(FILE)).unwrap();
    let refused = Index::read(config).unwrap_err().to_string();
    assert!(
        refused.contains("не обычный файл или больше 16 МБ"),
        "{refused}"
    );
    fs::remove_dir(config.join(FILE)).unwrap();
    let large = fs::File::create(config.join(FILE)).unwrap();
    large.set_len(LARGEST + 1).unwrap();
    assert!(Index::read(config).is_err());
    assert_eq!(names(config), ["records.json"]);
    assert!(Index::load(config).notes.is_empty());
}

#[test]
fn the_newest_record_of_the_project_is_the_one_whose_file_still_lies_there() {
    let temp = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a.md", "b.md", "c.md"].map(|name| temp.path().join(name));
    for file in [&a, &b, &c] {
        fs::write(file, "x").unwrap();
    }
    let root = Path::new("/w/harbor");
    let mut index = Index::default();
    index.note(note(root, &a, 10));
    index.note(note(root, &b, 20));
    // Begun in the same second as `b`, noted after it.
    index.note(note(Path::new("/w/sea/harbor"), &c, 20));
    index.note(note(root, &temp.path().join("gone.md"), 30));
    let listed: Vec<&Path> = index
        .listed()
        .iter()
        .map(|l| l.note.file.as_path())
        .collect();
    assert_eq!(listed, [c.as_path(), b.as_path(), a.as_path()]);
    assert!(matches!(index.last(root, &|_| true), Last::Present(note) if note.file == b));
    assert!(matches!(
        index.last(Path::new("/w/atlas"), &|_| true),
        Last::None
    ));
}

/// A disk that does not answer leaves the newest record not known rather than none, and the
/// list asks a silent folder once.
#[test]
fn a_record_on_a_disk_that_does_not_answer_is_not_known() {
    let temp = tempfile::tempdir().unwrap();
    let (far, near) = (temp.path().join("far"), temp.path().join("near"));
    for folder in [&far, &near] {
        fs::create_dir_all(folder).unwrap();
    }
    let [new, old, here] = [far.join("new.md"), far.join("old.md"), near.join("here.md")];
    for file in [&new, &old, &here] {
        fs::write(file, "x").unwrap();
    }
    let root = Path::new("/w/harbor");
    let mut index = Index::default();
    index.note(note(root, &here, 5));
    index.note(note(root, &old, 10));
    index.note(note(root, &new, 20));
    hang(&new, true);
    assert!(matches!(index.last(root, &|_| true), Last::Unknown(note) if note.file == new));
    let listed = index.listed();
    let seen: Vec<(&Path, bool)> = listed
        .iter()
        .map(|l| (l.note.file.as_path(), l.unknown))
        .collect();
    assert_eq!(
        seen,
        [
            (new.as_path(), true),
            (old.as_path(), true),
            (here.as_path(), false)
        ]
    );
    hang(&new, false);
    assert!(matches!(index.last(root, &|_| true), Last::Present(note) if note.file == new));
}

#[test]
fn a_day_is_written_year_month_day() {
    // Noon UTC is the same day in every zone from UTC−11 to UTC+11.
    assert_eq!(day(1_797_681_600), "2026-12-19");
}

/// Only a regular `.md` file inside the records folder, by its real path, is a record in its
/// place: not another kind of file, not a file elsewhere, not a link that leads out.
#[test]
fn a_record_in_its_place_is_a_markdown_file_inside_the_records_folder() {
    let temp = tempfile::tempdir().unwrap();
    let shelf = temp.path().join("Записки");
    fs::create_dir_all(shelf.join("folder.md")).unwrap();
    let elsewhere = temp.path().join("secret.md");
    for file in [
        shelf.join("harbor.md"),
        shelf.join("harbor.txt"),
        elsewhere.clone(),
    ] {
        fs::write(file, "x").unwrap();
    }
    std::os::unix::fs::symlink(&elsewhere, shelf.join("link.md")).unwrap();
    assert!(shelved(&shelf.join("harbor.md"), &shelf));
    for wrong in ["harbor.txt", "folder.md", "link.md", "gone.md"] {
        assert!(!shelved(&shelf.join(wrong), &shelf), "{wrong}");
    }
    assert!(!shelved(&elsewhere, &shelf));
}
