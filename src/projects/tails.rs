//! Leftovers outside the project folder. The engine reads the project's own names from its
//! manifests and lists entries with those names in standard per-user locations. An agent sees
//! names, sizes and dates and proposes. The owner decides.
use crate::{disk, timeline};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use walkdir::WalkDir;

/// Per-user places where applications and tools keep data named after a project.
const ZONES: &[&str] = &[
    "Library/Application Support",
    "Library/Caches",
    "Library/Logs",
    "Library/Preferences",
    "Library/LaunchAgents",
    "Library/Saved Application State",
    "Library/HTTPStorages",
    "Library/WebKit",
    ".cache",
    ".config",
    ".local/share",
    ".local/state",
];
/// Names that say nothing about one particular project.
const GENERIC: &[&str] = &[
    "admin", "apps", "backend", "build", "client", "common", "core", "data", "demo", "docs",
    "frontend", "main", "project", "server", "shared", "site", "test", "tests", "tool", "tools",
];
const HITS: usize = 40;

/// A direct child of a leftover zone, given relative to the home folder.
pub(crate) fn in_zone(relative: &Path) -> bool {
    ZONES
        .iter()
        .any(|zone| relative.parent() == Some(Path::new(zone)))
}

fn usable(term: &str) -> bool {
    term.chars().count() >= 4
        && term.chars().any(char::is_alphabetic)
        && term
            .chars()
            .all(|c| c.is_alphanumeric() || "._-".contains(c))
        && !GENERIC.contains(&term.to_lowercase().as_str())
}

fn json_names(file: &Path, keys: &[&str]) -> Vec<String> {
    let Ok(raw) = disk::small_file(file, 1024 * 1024) else {
        return vec![];
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return vec![];
    };
    keys.iter()
        .filter_map(|key| value[key].as_str())
        .map(|name| name.rsplit('/').next().unwrap_or(name).to_owned())
        .collect()
}

fn bundle_identifier(plist: &Path) -> Option<String> {
    let raw = disk::small_file(plist, 256 * 1024).ok()?;
    let text = std::str::from_utf8(&raw).ok()?;
    let rest = &text[text.find("<key>CFBundleIdentifier</key>")?..];
    let value = &rest[rest.find("<string>")? + "<string>".len()..];
    Some(value[..value.find("</string>")?].trim().to_owned())
}

/// Names the project gives itself: its folder, package, product and bundle identifiers.
pub fn identifiers(project: &Path) -> Vec<String> {
    let mut names = BTreeSet::new();
    names.extend(
        project
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned),
    );
    names.extend(json_names(&project.join("package.json"), &["name"]));
    for conf in ["tauri.conf.json", "src-tauri/tauri.conf.json"] {
        names.extend(json_names(
            &project.join(conf),
            &["identifier", "productName"],
        ));
    }
    if let Ok(raw) = disk::small_file(&project.join("Cargo.toml"), 1024 * 1024)
        && let Ok(text) = std::str::from_utf8(&raw)
        && let Ok(manifest) = toml::from_str::<toml::Value>(text)
        && let Some(name) = manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
    {
        names.insert(name.to_owned());
    }
    let mut walk = WalkDir::new(project)
        .max_depth(4)
        .same_file_system(true)
        .into_iter();
    let mut seen = 0;
    while let Some(item) = walk.next() {
        seen += 1;
        if seen > 20_000 {
            break;
        }
        let Ok(entry) = item else { continue };
        let name = entry.file_name();
        if entry.file_type().is_dir()
            && ["node_modules", "target", ".git", "build", "Pods", ".build"]
                .iter()
                .any(|heavy| name == *heavy)
        {
            walk.skip_current_dir();
        } else if name == "Info.plist" {
            names.extend(bundle_identifier(entry.path()));
        }
    }
    names.into_iter().filter(|name| usable(name)).collect()
}

/// A dotted identifier matches as a whole word: `dev.acme.atlas` names `dev.acme.atlas.plist`.
/// A bare word must be the entry's whole stem. As a mere word inside another name it would pair
/// `desktop` with Docker Desktop and `agent` with every launch agent.
fn names(entry: &str, term: &str) -> bool {
    let (entry, term) = (entry.to_lowercase(), term.to_lowercase());
    if !term.contains('.') {
        return entry.split('.').next() == Some(term.as_str());
    }
    entry.match_indices(&term).any(|(at, _)| {
        let before = entry[..at].chars().next_back();
        let after = entry[at + term.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphanumeric())
    })
}

#[derive(Serialize)]
pub struct Hit {
    pub path: PathBuf,
    zone: &'static str,
    kind: &'static str,
    pub bytes: u64,
    pub partial: bool,
    pub modified: Option<u64>,
    /// The project name found in the entry name.
    pub matched: String,
}

/// How long the leftovers may take to measure, as long as what the largest folders of a project
/// hold may.
const MEASURING: Duration = Duration::from_secs(2);

/// Entries of the leftover zones named after the project, the largest first and so many at
/// most, for a board.
pub fn search(home: &Path, terms: &[String]) -> Vec<Hit> {
    let mut hits = search_by(home, terms, Instant::now() + MEASURING);
    hits.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    hits.truncate(HITS);
    hits
}
/// Every entry of the leftover zones named after the project, in the order of its path, for
/// a plan: a size measured in part may come out otherwise at the next look, and neither the
/// order nor the set may depend on it.
pub(crate) fn every(home: &Path, terms: &[String]) -> Vec<Hit> {
    let mut hits = search_by(home, terms, Instant::now() + MEASURING);
    hits.sort_by(|a, b| a.path.cmp(&b.path));
    hits
}
/// `search`, its measuring given up at `until`: a leftover not measured whole by then has what
/// was counted, as a size at least that large.
fn search_by(home: &Path, terms: &[String], until: Instant) -> Vec<Hit> {
    let mut found = Vec::new();
    for zone in ZONES {
        let dir = home.join(zone);
        if !disk::physical(&dir) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.take(5000).filter_map(|e| Some(e.ok()?.path())) {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(term) = terms.iter().find(|term| names(name, term)) else {
                continue;
            };
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let kind = if meta.is_symlink() {
                "link"
            } else if meta.is_dir() {
                "directory"
            } else {
                "file"
            };
            found.push((path, zone, kind, term.clone()));
        }
    }
    // All of them in one walk, so that they share the cores and the deadline.
    let singles: Vec<[&Path; 1]> = found.iter().map(|(path, ..)| [path.as_path()]).collect();
    let groups: Vec<(&Path, &[&Path])> = singles.iter().map(|one| (one[0], &one[..])).collect();
    let measured = disk::measure_by(&groups, until).into_iter();
    let sizes: Vec<(u64, bool)> = measured
        .map(|sizes| sizes.first().map_or((0, true), |(_, usage)| *usage))
        .collect();
    let found = found.into_iter().zip(sizes);
    let hits: Vec<Hit> = found
        .map(|((path, zone, kind, matched), (bytes, partial))| Hit {
            modified: timeline::changed(&path),
            kind,
            zone,
            bytes,
            partial,
            matched,
            path,
        })
        .collect();
    hits
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_project_names_itself_through_its_folder_and_manifests() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("atlas-desk");
        fs::create_dir_all(project.join("src-tauri")).unwrap();
        fs::create_dir_all(project.join("mac/App")).unwrap();
        fs::create_dir_all(project.join("node_modules/dep")).unwrap();
        fs::write(
            project.join("package.json"),
            r#"{"name":"@acme/atlas-web"}"#,
        )
        .unwrap();
        fs::write(project.join("Cargo.toml"), "[package]\nname = \"atlasd\"\n").unwrap();
        fs::write(
            project.join("src-tauri/tauri.conf.json"),
            r#"{"identifier":"dev.acme.atlas","productName":"Atlas"}"#,
        )
        .unwrap();
        let plist = |id: &str| {
            format!(
                "<plist><dict><key>CFBundleIdentifier</key>\n<string>{id}</string></dict></plist>"
            )
        };
        fs::write(
            project.join("mac/App/Info.plist"),
            plist("dev.acme.atlas.mac"),
        )
        .unwrap();
        fs::write(
            project.join("node_modules/dep/Info.plist"),
            plist("com.other.dep"),
        )
        .unwrap();
        fs::write(
            project.join("Info.plist"),
            plist("$(PRODUCT_BUNDLE_IDENTIFIER)"),
        )
        .unwrap();
        assert_eq!(
            identifiers(&project),
            [
                "Atlas",
                "atlas-desk",
                "atlas-web",
                "atlasd",
                "dev.acme.atlas",
                "dev.acme.atlas.mac"
            ]
        );
        let generic = tmp.path().join("server");
        fs::create_dir_all(&generic).unwrap();
        assert!(identifiers(&generic).is_empty());
    }

    /// A leftover not measured by the deadline is reported with what was counted, as a size at
    /// least that large; with time enough it is measured whole.
    #[test]
    fn a_leftover_not_measured_in_time_is_a_size_at_least() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let data = home.join("Library/Application Support/Atlas/db");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("data"), vec![1u8; 65536]).unwrap();
        let terms = ["Atlas".to_owned()];
        let late = search_by(&home, &terms, Instant::now());
        let far = Instant::now() + std::time::Duration::from_secs(60);
        let whole = search_by(&home, &terms, far);
        assert!(late[0].partial && late[0].bytes <= whole[0].bytes);
        assert!(!whole[0].partial && whole[0].bytes >= 65536);
    }

    #[test]
    fn search_matches_whole_names_in_leftover_zones_only() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        for entry in [
            "Library/Application Support/Atlas/db",
            "Library/Caches/dev.acme.atlas.mac",
            "Library/Caches/com.atlassian.tool",
            "Library/Application Support/Other",
            "Documents/atlas",
        ] {
            fs::create_dir_all(home.join(entry)).unwrap();
        }
        fs::create_dir_all(home.join("Library/LaunchAgents")).unwrap();
        fs::write(home.join("Library/LaunchAgents/dev.acme.atlas.plist"), b"x").unwrap();
        fs::write(
            home.join("Library/Application Support/Atlas/db/data"),
            vec![1u8; 65536],
        )
        .unwrap();
        let terms = ["Atlas".to_owned(), "dev.acme.atlas".to_owned()];
        let hits = search(&home, &terms);
        let found: BTreeSet<_> = hits
            .iter()
            .map(|hit| hit.path.strip_prefix(&home).unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            found,
            BTreeSet::from([
                "Library/Application Support/Atlas",
                "Library/Caches/dev.acme.atlas.mac",
                "Library/LaunchAgents/dev.acme.atlas.plist",
            ])
        );
        assert!(hits[0].path.ends_with("Atlas") && hits[0].bytes >= 65536);
        assert_eq!(hits[0].kind, "directory");
        assert!(
            hits.iter()
                .all(|hit| in_zone(hit.path.strip_prefix(&home).unwrap()))
        );
        assert!(!in_zone(Path::new("Library/Caches")));
        assert!(!in_zone(Path::new("Library/Caches/a/b")));
        assert!(!in_zone(Path::new("Documents/atlas")));
        assert!(names("Atlas.savedState", "atlas") && names("atlas", "Atlas"));
        for unrelated in [
            "Docker Atlas",
            "com.vendor.atlas.plist",
            "atlas-helper",
            "Atlassian",
        ] {
            assert!(!names(unrelated, "atlas"), "{unrelated}");
        }
        assert!(!usable("2024") && !usable("abc") && usable("atlas2"));
    }
}
