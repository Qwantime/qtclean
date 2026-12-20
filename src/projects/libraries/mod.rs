//! What other projects' manifests say of a folder, for the checks before a removal.
//!
//! Two kinds of evidence, never more than that. A `package.json` or `Cargo.toml` that parses,
//! once comments and trailing commas a tool allows are taken out, proves a dependency when a
//! key its tool reads names a path into the folder: that blocks. Any manifest's text, parsed
//! or not and of whatever kind, may only suggest one: a path written in it that leads into the
//! folder, its path from the manifest exactly, or a path of variables that ends in its name,
//! as `mention` finds them. That is a caution for the owner, since a reader of the kind would
//! be needed to know, and readers of every kind and key cannot be written. The scan, apart
//! from this, reads package.json and Cargo.toml strictly for the local libraries it protects.
mod mention;

pub(crate) use mention::Mention;

use crate::model::{Finding, Group, Verdict};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

/// What one kind of manifest names once it is parsed.
type Paths = fn(&Value, &mut Vec<String>);
/// The manifests parsed here, the paths of the dependencies each kind names, and the patterns
/// of the folders its workspace takes in, a pattern with `!` before it taking folders out.
const MANIFESTS: [(&str, Paths, Paths); 2] = [
    ("package.json", npm_paths, npm_workspaces),
    ("Cargo.toml", cargo_toml_paths, cargo_members),
];
/// A manifest is read this far: what lies past it is not searched.
const CAP: u64 = 2 * 1024 * 1024;

/// A manifest as data. A `package.json` that is not JSON is tried once more without a
/// byte-order mark, comments and trailing commas.
fn parse(path: &Path, bytes: &[u8]) -> io::Result<Value> {
    if path.ends_with("Cargo.toml") {
        let source = std::str::from_utf8(bytes).map_err(io::Error::other)?;
        let table: toml::Table = toml::from_str(source).map_err(io::Error::other)?;
        Ok(serde_json::to_value(table)?)
    } else {
        serde_json::from_slice(bytes).or_else(|strict| {
            let text = std::str::from_utf8(bytes).map_err(|_| strict)?;
            let text = text.strip_prefix('\u{feff}').unwrap_or(text);
            Ok(serde_json::from_str(&lenient(text))?)
        })
    }
}
/// JSON text without `//` and `/* */` comments and without the commas before `}` or `]`,
/// outside its strings.
fn lenient(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut string = false;
    while let Some(c) = chars.next() {
        if string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|next| *next != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for next in chars.by_ref() {
                    if (last, next) == ('*', '/') {
                        break;
                    }
                    last = next;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    trailing(&out)
}
/// JSON text without the commas that only whitespace separates from a `}` or `]`, outside its
/// strings.
fn trailing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut string = false;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        out.push(c);
        if string {
            match c {
                // The escaped character after its backslash, whatever it is.
                '\\' => out.extend(chars.next().map(|(_, next)| next)),
                '"' => string = false,
                _ => {}
            }
        } else if c == '"' {
            string = true;
        } else if c == ',' {
            let next = text[at + 1..].trim_start().chars().next();
            if matches!(next, Some('}' | ']')) {
                out.pop();
            }
        }
    }
    out
}
/// A manifest's first `CAP` bytes, through a symbolic link: `None` when there is none, an error
/// when what is there is not a regular file or cannot be read.
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let absent = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => Ok(None),
        _ => Err(error),
    };
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(io::Error::other("ожидался обычный файл")),
        Err(error) => return absent(error),
    }
    let mut data = Vec::new();
    match fs::File::open(path).and_then(|file| file.take(CAP).read_to_end(&mut data)) {
        Ok(_) => Ok(Some(data)),
        Err(error) => absent(error),
    }
}
/// The path a dependency's spec names on this computer: after `file:`, `link:`, `portal:` or
/// `git+file://`, in a `file://` address, or written as a path from the manifest's folder, from
/// the root or from the home folder.
fn local(spec: &str) -> Option<&str> {
    if let Some(repo) = spec.strip_prefix("git+file://") {
        return repo.split('#').next();
    }
    let prefixes = ["file://localhost", "file://", "file:", "link:", "portal:"];
    if let Some(path) = prefixes.iter().find_map(|prefix| spec.strip_prefix(prefix)) {
        return Some(path);
    }
    let path = ["./", "../", "/", "~/"]
        .iter()
        .any(|from| spec.starts_with(from));
    path.then_some(spec)
}
/// Every string a value holds, at any depth.
fn strings(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(string) => found.push(string.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Value::Object(map) => map.values().for_each(|item| strings(item, found)),
        _ => {}
    }
}
/// The local paths a package.json names: its dependencies of every section, Yarn's
/// `resolutions`, npm's `overrides` and pnpm's.
fn npm_paths(table: &Value, paths: &mut Vec<String>) {
    let mut specs = Vec::new();
    for section in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
        "resolutions",
        "overrides",
    ] {
        strings(&table[section], &mut specs);
    }
    strings(&table["pnpm"]["overrides"], &mut specs);
    paths.extend(
        specs
            .iter()
            .filter_map(|spec| local(spec))
            .map(str::to_owned),
    );
}
/// The patterns of an npm or Yarn workspace, as a list or under `packages`.
fn npm_workspaces(table: &Value, patterns: &mut Vec<String>) {
    let listed = &table["workspaces"];
    let listed = listed.as_array().or(listed["packages"].as_array());
    let listed = listed.into_iter().flatten().filter_map(Value::as_str);
    patterns.extend(listed.map(str::to_owned));
}
/// A Cargo workspace's members, and its `exclude` as patterns that take folders out.
fn cargo_members(table: &Value, patterns: &mut Vec<String>) {
    let listed = |key: &str| {
        let listed = table["workspace"][key].as_array().into_iter().flatten();
        listed.filter_map(Value::as_str).collect::<Vec<_>>()
    };
    patterns.extend(listed("members").into_iter().map(str::to_owned));
    patterns.extend(listed("exclude").into_iter().map(|path| format!("!{path}")));
}
/// The folders under `dir` a workspace's patterns name, as paths from it: a `*` stands for
/// any part of one name, and a pattern with `!` before it takes out what it names.
fn expand(dir: &Path, patterns: &[String]) -> Vec<PathBuf> {
    let (out, inside): (Vec<_>, Vec<_>) = patterns.iter().partition(|p| p.starts_with('!'));
    let out: Vec<PathBuf> = out.iter().flat_map(|p| expand_one(dir, &p[1..])).collect();
    let inside = inside.iter().flat_map(|pattern| expand_one(dir, pattern));
    let kept = inside.filter(|path| !out.iter().any(|taken| path.starts_with(taken)));
    kept.collect()
}
fn expand_one(dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![dir.to_path_buf()];
    for part in pattern
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
    {
        let mut next = Vec::new();
        for base in &found {
            if !part.contains('*') {
                next.push(base.join(part));
                continue;
            }
            let entries = fs::read_dir(base).into_iter().flatten().flatten();
            for entry in entries.filter(|entry| entry.path().is_dir()) {
                if matches(part, &entry.file_name().to_string_lossy()) {
                    next.push(entry.path());
                }
            }
        }
        found = next;
    }
    found
}
/// `name` fits `pattern`, where a `*` stands for any run of characters: one pass, going back
/// only to the last `*`.
fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), name.chars().collect());
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if p < pattern.len() && pattern[p] == name[n] {
            (p, n) = (p + 1, n + 1);
        } else if let Some((at, from)) = star {
            star = Some((at, from + 1));
            (p, n) = (at + 1, from + 1);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}
/// The path of a Cargo dependency on this computer: its `path`, or a `git` address of a
/// repository here.
fn cargo_path(spec: &Value, paths: &mut Vec<String>) {
    paths.extend(spec["path"].as_str().map(str::to_owned));
    let git = spec["git"]
        .as_str()
        .filter(|git| git.starts_with("file://"));
    paths.extend(git.and_then(local).map(str::to_owned));
}
fn cargo_paths(table: &Value, paths: &mut Vec<String>) {
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for (_, spec) in table[section].as_object().into_iter().flatten() {
            cargo_path(spec, paths);
        }
    }
}
/// The local paths a Cargo.toml names: its dependencies, its workspace's, its targets', and
/// what `[patch]` and `[replace]` put in place of a crate.
fn cargo_toml_paths(table: &Value, paths: &mut Vec<String>) {
    cargo_paths(table, paths);
    cargo_paths(&table["workspace"], paths);
    for (_, target) in table["target"].as_object().into_iter().flatten() {
        cargo_paths(target, paths);
    }
    for (_, registry) in table["patch"].as_object().into_iter().flatten() {
        for (_, dep) in registry.as_object().into_iter().flatten() {
            cargo_path(dep, paths);
        }
    }
    for (_, dep) in table["replace"].as_object().into_iter().flatten() {
        cargo_path(dep, paths);
    }
}
/// A path a manifest in `dir` writes: from `~` the home folder, otherwise from `dir`.
fn place(dir: &Path, path: &str, home: Option<&Path>) -> Option<PathBuf> {
    match (path.strip_prefix('~'), home) {
        _ if path.is_empty() => None,
        (Some(rest), Some(home)) => Some(home.join(rest.trim_start_matches('/'))),
        _ => Some(dir.join(path)),
    }
}
/// A path as a real path, also when its last parts are not there now: the deepest part that
/// is, as a real path, and the rest after it, `..` taken by its letters.
fn reach(path: &Path) -> Option<PathBuf> {
    if let Ok(real) = path.canonicalize() {
        return Some(real);
    }
    let path = mention::lexical(path);
    let mut rest = Vec::new();
    let mut part = path.as_path();
    loop {
        if let Ok(mut real) = part.canonicalize() {
            real.extend(rest.iter().rev());
            return Some(real);
        }
        rest.push(part.file_name()?);
        part = part.parent()?;
    }
}
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
/// The paths the manifests in `dir` name. A manifest that cannot be read or parsed is an
/// error.
pub(crate) fn targets(dir: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let mut paths = Vec::new();
    for (name, named, _) in MANIFESTS {
        let manifest = dir.join(name);
        if let Some(bytes) = read(&manifest)? {
            named(&parse(&manifest, &bytes)?, &mut paths);
        }
    }
    let home = home();
    let places = paths.iter().filter_map(|s| place(dir, s, home.as_deref()));
    Ok(places.filter_map(|path| path.canonicalize().ok()).collect())
}
/// The real paths a parsed manifest proves it depends on: the keys its tool reads and the
/// folders its workspace takes in. Nothing for a manifest of another kind or one that does not
/// parse.
fn proved(file: &Path, bytes: &[u8], home: Option<&Path>) -> Vec<PathBuf> {
    let name = file.file_name().unwrap_or_default();
    let kind = MANIFESTS.iter().find(|(kind, ..)| name == *kind);
    let (Some((_, named, members)), Some(dir)) = (kind, file.parent()) else {
        return vec![];
    };
    let Ok(table) = parse(file, bytes) else {
        return vec![];
    };
    let (mut paths, mut patterns) = (Vec::new(), Vec::new());
    named(&table, &mut paths);
    members(&table, &mut patterns);
    // A path into a folder is proven whether or not its last parts are there now: a trim may
    // have removed them, and the dependency stays.
    let workspace = expand(dir, &patterns).into_iter();
    let named = paths.iter().filter_map(|path| place(dir, path, home));
    named
        .chain(workspace)
        .filter_map(|path| reach(&path))
        .collect()
}
/// What the package.json and Cargo.toml in `dir` prove they depend on; an error when one of
/// them cannot be read. One that does not parse proves nothing.
pub(crate) fn proven(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let home = home();
    let mut found = Vec::new();
    for (name, ..) in MANIFESTS {
        let file = dir.join(name);
        let unread = || {
            io::Error::other(format!(
                "Манифест в {} не читается: ссылки из него не проверены.",
                dir.display()
            ))
        };
        if let Some(bytes) = read(&file).map_err(|_| unread())? {
            found.extend(proved(&file, &bytes, home.as_deref()));
        }
    }
    Ok(found)
}

/// What other projects' manifests say of one folder.
#[derive(Default)]
pub(crate) struct Evidence {
    /// A manifest whose parsed keys lead into the folder: the project it belongs to depends on
    /// it.
    pub(crate) dependant: Option<PathBuf>,
    /// Manifests whose text mentions a path to the folder, each with the mention.
    pub(crate) mentions: Vec<(PathBuf, Mention)>,
    /// Manifests that could not be read at all.
    pub(crate) unread: Vec<PathBuf>,
    /// How many manifests were searched.
    pub(crate) searched: usize,
}
/// Reads these manifests, those outside `root` and outside the project's own checkouts
/// `own`, for what they say of it.
pub(crate) fn evidence<'a>(
    files: impl IntoIterator<Item = &'a Path>,
    root: &Path,
    own: &[PathBuf],
) -> Evidence {
    let home = home();
    let mut found = Evidence::default();
    let mut links = mention::Links::default();
    let others = |file: &&Path| !file.starts_with(root) && !own.iter().any(|o| file.starts_with(o));
    for file in files.into_iter().filter(others) {
        let bytes = match read(file) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => continue,
            Err(_) => {
                found.unread.push(file.to_owned());
                continue;
            }
        };
        found.searched += 1;
        let proved = proved(file, &bytes, home.as_deref());
        if proved.iter().any(|path| path.starts_with(root)) {
            found.dependant.get_or_insert_with(|| file.to_owned());
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        if let Some(mention) = mention::find(file, &text, root, home.as_deref(), &mut links) {
            found.mentions.push((file.to_owned(), mention));
        }
    }
    found
}

pub(crate) fn inspect(manifests: &[PathBuf], warnings: &mut Vec<String>) -> Vec<Finding> {
    let mut consumers = BTreeMap::<PathBuf, BTreeSet<PathBuf>>::new();
    let mut incomplete = 0;
    for dir in manifests {
        match targets(dir) {
            Ok(paths) => {
                for path in paths {
                    consumers.entry(path).or_default().insert(dir.clone());
                }
            }
            Err(_) => incomplete += 1,
        }
    }
    if incomplete > 0 {
        warnings.push(format!(
            "Манифестов с непроверенными локальными зависимостями · {incomplete}."
        ));
    }
    consumers
        .into_iter()
        .map(|(path, dirs)| {
            let mut row = Finding::new(
                "local-library",
                "Локальная зависимость",
                Group::Packages,
                Verdict::Protected,
                Some(&path),
                dirs.iter()
                    .map(|d| format!("Путь указан в манифесте {}", d.display()))
                    .collect(),
            );
            for dir in dirs {
                row = row.with_origin(&dir, "dependency");
            }
            row
        })
        .collect()
}

#[cfg(test)]
mod tests;
