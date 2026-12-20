//! The note beside an export file, in Russian: what the file is and what it holds, its
//! SHA-256, and how to bring the project back with QtClean or by hand. It names no file of
//! the project.

use super::{Content, Manifest};
use crate::{
    disk,
    projects::sheet::{shown, size},
};
use std::{io, path::Path};

/// The line that records the file's SHA-256 begins so.
const SHA: &str = "SHA-256: ";
const LONGEST: u64 = 1 << 20;

/// The local date of a moment for a file name, `2026-12-19`, and the date and time for the
/// owner, `19.12.2026 в 15:06`. Where the local time is unknown, the time is UTC.
pub(super) fn local(at: u64) -> (String, String) {
    let told = |(year, month, day, hour, minute): (i64, i64, i64, i64, i64)| {
        (
            format!("{year:04}-{month:02}-{day:02}"),
            format!("{day:02}.{month:02}.{year:04} в {hour:02}:{minute:02}"),
        )
    };
    #[cfg(unix)]
    {
        let time = at as libc::time_t;
        // SAFETY: an all-zero `tm` is a valid value, and `localtime_r` writes only into the
        // structure it is given, returning null when it could not.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&time, &mut tm) }.is_null() {
            let field = |value: libc::c_int| i64::from(value);
            return told((
                field(tm.tm_year) + 1900,
                field(tm.tm_mon) + 1,
                field(tm.tm_mday),
                field(tm.tm_hour),
                field(tm.tm_min),
            ));
        }
    }
    let utc = chrono::DateTime::from_timestamp(at as i64, 0).unwrap_or_default();
    let field = |pattern: &str| utc.format(pattern).to_string().parse().unwrap_or(0);
    told((
        field("%Y"),
        field("%m"),
        field("%d"),
        field("%H"),
        field("%M"),
    ))
}

/// One word of a shell command, quoted so that the shell takes it letter for letter.
/// A word that begins with a dash names a file in the folder, not an option.
fn quoted(word: &str) -> String {
    let word = match word.starts_with('-') {
        true => format!("./{word}"),
        false => word.to_owned(),
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// What the note says.
pub(super) struct Note<'a> {
    pub manifest: &'a Manifest,
    /// The name of the export file.
    pub file: &'a str,
    /// The size of the export file.
    pub bytes: u64,
    /// What each snapshot saved, in the manifest's order.
    pub sizes: &'a [u64],
    pub sha256: &'a str,
    pub label: Option<&'a str>,
    pub warnings: &'a [String],
}
impl Note<'_> {
    pub(super) fn text(&self) -> String {
        let manifest = self.manifest;
        let project = shown(&manifest.project);
        let root = manifest.root.to_string_lossy();
        let (_, when) = local(manifest.taken_at);
        let mut text = String::new();
        let mut line = |said: String| {
            text.push_str(&said);
            text.push('\n');
        };
        line(format!("# Выгрузка проекта {project}\n"));
        line(format!(
            "Файл `{}` — копия проекта {project}, сделанная QtClean {when}. Это хранилище \
             restic, упакованное в один файл tar и зашифрованное паролем.\n",
            self.file
        ));
        line(format!("- Проект: {project}"));
        line(format!("- Папка проекта: `{}`", shown(&root)));
        line(format!("- Сохранено: {}", size(manifest.bytes)));
        line(format!("- Размер файла выгрузки: {}", size(self.bytes)));
        if let Some(label) = self.label {
            line(format!("- Подпись: {}", shown(label)));
        }
        line(format!("\n{SHA}{}\n", self.sha256));
        line(format!(
            "По этой строке видно, что файл дошёл целым: команда `shasum -a 256 {}` должна \
             показать то же.\n",
            quoted(self.file)
        ));

        line("## Что внутри\n".into());
        for (part, bytes) in manifest.snapshots.iter().zip(self.sizes) {
            let short = &part.id[..8];
            line(match part.kind {
                Content::Folder => {
                    format!("- Папка проекта, {} (снимок {short}).", size(*bytes))
                }
                Content::Volume => format!(
                    "- Том Docker `{}`, {} (снимок {short}).",
                    part.name,
                    size(*bytes)
                ),
            });
        }
        if !manifest.excluded.is_empty() {
            line(
                "\nНе вошли папки, которые возвращает сборка или установка зависимостей:\n".into(),
            );
            for path in &manifest.excluded {
                let path = path.strip_prefix(&manifest.root).unwrap_or(path);
                line(format!("- `{}`", shown(&path.to_string_lossy())));
            }
        }
        for warning in self.warnings {
            line(format!("\nВнимание: {warning}"));
        }

        line("\n## Пароль\n".into());
        line(
            "Пароль задан при выгрузке и нигде не хранится: ни в этом файле, ни в заметке, ни \
             в QtClean, ни в связке ключей. Без него файл не открыть, и восстановить пароль \
             нельзя.\n"
                .into(),
        );

        line("## Как вернуть проект\n".into());
        line(
            "В QtClean: «Архив → Развернуть из файла…», выберите этот файл и введите пароль.\n"
                .into(),
        );
        let repo = quoted(&format!("{}-repo", manifest.project));
        let back = quoted(&format!("{}-restored", manifest.project));
        line(
            "Без QtClean нужен restic (`brew install restic`). Файл распаковывается в \
             отдельную папку, и restic спрашивает пароль:\n"
                .into(),
        );
        line("```sh".into());
        line(format!("mkdir {repo}"));
        line(format!("tar -xf {} -C {repo}", quoted(self.file)));
        if let Some(folder) = manifest.folder() {
            let from = quoted(&format!("{}:{root}", &folder.id[..8]));
            line(format!("restic -r {repo} restore {from} --target {back}"));
        }
        line("```".into());
        for part in manifest.snapshots.iter().skip(1) {
            let (name, short) = (&part.name, &part.id[..8]);
            line(format!("\nТом Docker `{name}`:\n"));
            line("```sh".into());
            line(format!(
                "restic -r {repo} dump {short} /docker-volumes/{name}.tar > {name}.tar"
            ));
            line(format!("docker volume create {name}"));
            line(format!(
                "docker run --rm -i -v {name}:/v alpine tar -xf - -C /v < {name}.tar"
            ));
            line("```".into());
        }
        text
    }
}

/// The SHA-256 that the note beside an export file records for it.
pub fn noted_sha256(file: &Path) -> io::Result<String> {
    let note = file.with_extension("md");
    let text = disk::small_file(&note, LONGEST).map_err(|e| {
        io::Error::other(format!(
            "Рядом с файлом выгрузки нет заметки {}: {e}",
            note.display()
        ))
    })?;
    let text = String::from_utf8_lossy(&text);
    let found = text.lines().find_map(|line| line.trim().strip_prefix(SHA));
    let digest = |sha: &&str| sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit());
    match found.map(str::trim).filter(digest) {
        Some(sha) => Ok(sha.to_ascii_lowercase()),
        None => Err(io::Error::other(format!(
            "В заметке {} нет строки SHA-256 с отпечатком файла.",
            note.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::vault::parcel::{Digests, Part};
    use std::fs;

    #[test]
    fn a_shell_word_is_taken_letter_for_letter() {
        assert_eq!(
            quoted("harbor-2026-12-19.qtclean.tar"),
            "harbor-2026-12-19.qtclean.tar"
        );
        assert_eq!(quoted("My Project"), "'My Project'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
        assert_eq!(quoted(""), "''");
        assert_eq!(
            quoted("-x-2027-01-15.qtclean.tar"),
            "./-x-2027-01-15.qtclean.tar"
        );
        assert_eq!(quoted("-my notes-repo"), "'./-my notes-repo'");
    }

    #[test]
    fn the_note_records_the_sha256_where_a_program_finds_it() {
        let id = |c: &str| c.repeat(64);
        let manifest = Manifest {
            format: 1,
            project: "atlas".into(),
            root: "/Work/atlas".into(),
            taken_at: 1_800_000_000,
            taken_at_ns: None,
            stamp: "1:2:3".into(),
            git: Digests::default(),
            snapshots: vec![
                Part {
                    id: id("a"),
                    kind: Content::Folder,
                    name: "atlas".into(),
                    created: None,
                    in_use: false,
                    fingerprint: None,
                },
                Part {
                    id: id("b"),
                    kind: Content::Volume,
                    name: "atlas_pg".into(),
                    created: Some("2027-01-15T09:00:00Z".into()),
                    in_use: false,
                    fingerprint: None,
                },
            ],
            excluded: vec!["/Work/atlas/node_modules".into()],
            bytes: 2_500_000,
            tool: "qtclean 0.7.0".into(),
            restic: "0.19.1".into(),
        };
        let sha = "c".repeat(64);
        let note = Note {
            manifest: &manifest,
            file: "atlas-2027-01-15.qtclean.tar",
            bytes: 900_000,
            sizes: &[2_000_000, 500_000],
            sha256: &sha,
            label: None,
            warnings: &[],
        };
        let text = note.text();
        for said in [
            "restic -r atlas-repo restore aaaaaaaa:/Work/atlas --target atlas-restored",
            "dump bbbbbbbb /docker-volumes/atlas_pg.tar",
            "- `node_modules`",
            "2,5 МБ",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(note.file);
        assert!(noted_sha256(&file).is_err());
        fs::write(file.with_extension("md"), &text).unwrap();
        assert_eq!(noted_sha256(&file).unwrap(), sha);
        fs::write(file.with_extension("md"), text.replace(&sha, "c")).unwrap();
        assert!(noted_sha256(&file).is_err());
    }
}
