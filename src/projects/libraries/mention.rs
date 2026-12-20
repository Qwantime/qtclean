//! A mention of a folder in a manifest's text, whatever kind of manifest it is. The text is
//! cut into words at quotes, whitespace, `=`, `:`, `,`, `;`, `#`, brackets and braces; inside
//! quotes a space before a letter of a name goes on with the word, a placeholder in braces is
//! one word, colons and all, and so is an address, `scheme://…`, which is no path unless its
//! scheme is `file`. A word followed by `=`, or by `:` and then a space or the end of the line,
//! is a name, not a path: a key, or a package pinned to a version; the image a compose file
//! names is no path either. A word mentions the folder when it leads there or into it from the
//! manifest's folder, from the home folder or from the root, by its letters or through links,
//! which takes in its path from the manifest exactly; or when it is built of variables, ends in
//! the folder's name, and either begins with a variable that stands for a folder on this
//! computer or climbs with `..`, so that where it leads is not known.
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

/// A word of a manifest that mentions a folder, and whether it is a path built of variables
/// that ends in the folder's name rather than one that leads there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(crate) struct Mention {
    pub(crate) word: String,
    pub(crate) built: bool,
}

/// The real paths of the folders words lead into, asked once a folder for one plan.
#[derive(Default)]
pub(super) struct Links(HashMap<PathBuf, Option<PathBuf>>);
impl Links {
    /// `place` as a real path: its folder's real path, asked once, and the last part of it
    /// followed when that is a link.
    fn real(&mut self, place: &Path) -> Option<PathBuf> {
        let (folder, leaf) = (place.parent()?, place.file_name()?);
        let folder = self.0.entry(folder.to_owned());
        let real = folder.or_insert_with_key(|folder| folder.canonicalize().ok());
        let joined = real.as_ref()?.join(leaf);
        match fs::symlink_metadata(&joined) {
            Ok(meta) if meta.file_type().is_symlink() => joined.canonicalize().ok(),
            _ => Some(joined),
        }
    }
}

/// The first mention of `root` in `text`, the text of the manifest `file`.
pub(super) fn find(
    file: &Path,
    text: &str,
    root: &Path,
    home: Option<&Path>,
    links: &mut Links,
) -> Option<Mention> {
    let bases = bases(file);
    let folded = fold(root);
    let real = root
        .canonicalize()
        .map_or_else(|_| folded.clone(), |real| fold(&real));
    let name = root.file_name()?.to_string_lossy().to_lowercase();
    let mut seen = HashSet::new();
    for word in words(text) {
        if !seen.insert(word) {
            continue;
        }
        let Some(path) = bare(word) else {
            continue;
        };
        let mut leads = |base: &Path| leads(base, path, home, (&folded, &real), links);
        if bases.iter().any(|base| leads(base)) {
            return Some(Mention {
                word: word.to_owned(),
                built: false,
            });
        }
        if built(path, &name) {
            return Some(Mention {
                word: word.to_owned(),
                built: true,
            });
        }
    }
    None
}

/// The folders a manifest's paths start from: its own, and for one kept in `.cargo`, in an
/// Xcode project or in a `requirements` folder, the folder that holds that one too.
fn bases(file: &Path) -> Vec<PathBuf> {
    let Some(own) = file.parent() else {
        return vec![];
    };
    let name = own.file_name().unwrap_or_default().to_string_lossy();
    let kept = name == ".cargo" || name == "requirements" || name.ends_with(".xcodeproj");
    let mut bases = vec![own.to_path_buf()];
    bases.extend(own.parent().filter(|_| kept).map(Path::to_path_buf));
    bases
}

/// A word as the path it names: without `-e ` before it, and of a `file://` address, the path
/// in it. `None` for an address of another scheme, which names no path on this computer.
fn bare(word: &str) -> Option<&str> {
    let word = word.strip_prefix("-e ").unwrap_or(word).trim();
    let Some((scheme, rest)) = word.split_once("://") else {
        return Some(word);
    };
    let local = scheme == "file" || scheme == "git+file";
    local.then(|| rest.strip_prefix("localhost").unwrap_or(rest))
}

/// `path`, written in a manifest in `base`, leads to the folder or into it: by its letters,
/// or through links when it looks like a path. An absolute path outside the home folder is
/// taken by its letters only: a mount there that does not answer would hold the plan.
fn leads(
    base: &Path,
    path: &str,
    home: Option<&Path>,
    (folded, real): (&Path, &Path),
    links: &mut Links,
) -> bool {
    let from_home = ["~", "$HOME", "${HOME}"].iter().find_map(|start| {
        let rest = path.strip_prefix(start)?;
        (rest.is_empty() || rest.starts_with('/')).then_some(rest)
    });
    let place = match (from_home, home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
        (Some(_), None) => return false,
        (None, _) if variable(path) => return false,
        (None, _) => base.join(path),
    };
    let place = lexical(&place);
    let within = |path: &Path| path == folded || path.starts_with(folded) || path.starts_with(real);
    if within(&fold(&place)) {
        return true;
    }
    let looks = path.contains('/') || path.starts_with(['.', '~', '$']);
    let outside = path.starts_with('/') && !home.is_some_and(|home| place.starts_with(home));
    looks
        && !outside
        && links
            .real(&place)
            .is_some_and(|place| within(&fold(&place)))
}

/// `path` holds a variable or a placeholder and a `/`, ends in the folder's name, and either
/// begins with a variable that stands for a folder on this computer or climbs with `..`.
fn built(path: &str, name: &str) -> bool {
    let trimmed = path.trim_end_matches(['/', '*']);
    let last = trimmed.rsplit('/').next().unwrap_or_default();
    let climbs = trimmed.split('/').any(|part| part == "..");
    variable(path) && trimmed.contains('/') && last.to_lowercase() == name && (here(path) || climbs)
}

/// `path` begins with a variable that stands for a folder on this computer: the home folder,
/// the working folder, a project's root.
fn here(path: &str) -> bool {
    let named = path.trim_start_matches(['$', '{']);
    let named = named
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next();
    let named = named.unwrap_or_default().to_lowercase();
    path.starts_with(['$', '{'])
        && ["home", "userprofile", "pwd", "project_root", "root"].contains(&named.as_str())
}

/// `$WORD`, `${…}`, `{…}` or `%XX`.
fn variable(path: &str) -> bool {
    let chars: Vec<char> = path.chars().collect();
    chars.iter().enumerate().any(|(at, c)| {
        let next = chars.get(at + 1).copied().unwrap_or(' ');
        let after = chars.get(at + 2).copied().unwrap_or(' ');
        match c {
            '$' => next == '{' || next == '_' || next.is_alphabetic(),
            '{' => chars[at..].contains(&'}'),
            '%' => next.is_ascii_hexdigit() && after.is_ascii_hexdigit(),
            _ => false,
        }
    })
}

/// A path with `.` and `..` taken by their letters, as no link would be followed.
pub(super) fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// A path in lower case, for a comparison the case does not decide.
fn fold(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}

/// A letter of a name: after a space inside quotes it goes on with the word.
fn name(c: char) -> bool {
    c.is_alphanumeric() || "._-~$/@+%{".contains(c)
}

/// The words of a text that may be paths, each line on its own.
fn words(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for line in text.lines() {
        line_words(line, &mut found);
    }
    found
}
fn line_words<'a>(line: &'a str, found: &mut Vec<&'a str>) {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut braces = 0usize;
    let mut address = false;
    // The rest of a line after `image:` names an image, not a path.
    let mut image = false;
    let mut end = |start: &mut Option<usize>, at: usize, address: &mut bool| {
        *address = false;
        let Some(from) = start.take() else {
            return;
        };
        let word = &line[from..at];
        if image {
            return;
        }
        if keyed(&line[at..]) {
            image = word.eq_ignore_ascii_case("image");
            return;
        }
        found.push(word);
    };
    for (i, &(at, c)) in chars.iter().enumerate() {
        let next = chars.get(i + 1).map(|(_, c)| *c);
        if braces > 0 {
            match c {
                '{' => braces += 1,
                '}' => braces -= 1,
                _ => {}
            }
            continue;
        }
        let scheme = |from: usize| {
            let word = &line[from..at];
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                && line[at..].starts_with("://")
        };
        match c {
            '{' if placeholder(&line[at..]) => {
                start.get_or_insert(at);
                braces = 1;
            }
            ':' if address || start.is_some_and(scheme) => address = true,
            '"' | '\'' | '`' => {
                end(&mut start, at, &mut address);
                quote = match quote {
                    Some(open) if open == c => None,
                    None => Some(c),
                    open => open,
                };
            }
            c if c.is_whitespace() => {
                let goes_on = quote.is_some() && start.is_some() && next.is_some_and(name);
                if !goes_on {
                    end(&mut start, at, &mut address);
                }
            }
            '=' | ':' | ',' | ';' | '#' | '[' | ']' | '(' | ')' | '{' | '}' => {
                end(&mut start, at, &mut address)
            }
            _ => {
                start.get_or_insert(at);
            }
        }
    }
    end(&mut start, line.len(), &mut address);
}
/// `rest` begins with a placeholder such as `{root:parent:uri}`: its brace closes before any
/// space or quote, unlike an inline table's.
fn placeholder(rest: &str) -> bool {
    let inside = rest[1..].find(|c: char| c == '}' || c.is_whitespace() || "\"'`{".contains(c));
    inside.is_some_and(|at| at > 0 && rest[1..][at..].starts_with('}'))
}
/// What follows a word makes it a name: `=` or a comparison of versions such as `==` or `>=`;
/// after its closing quote, a colon, whatever follows it; without quotes, a colon followed by a
/// space or by nothing, as `../app:/srv` names a path.
fn keyed(rest: &str) -> bool {
    let quoted = rest.strip_prefix(['"', '\'', '`']);
    let rest = quoted.unwrap_or(rest).trim_start_matches([' ', '\t']);
    if let Some(after) = rest.strip_prefix(':') {
        return quoted.is_some() || after.is_empty() || after.starts_with(char::is_whitespace);
    }
    let rest = rest.strip_prefix(['<', '>', '~', '!']).unwrap_or(rest);
    rest.starts_with('=')
}
