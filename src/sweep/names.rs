//! The names that sort what the sweep finds, all in one place, each table with the reason it
//! exists: browsers, macOS itself, folders that hold more than cache, installers, screenshots,
//! and the disk images mounted now.
use std::path::{Path, PathBuf};

/// Cache names of browsers in `Library/Caches`, by the bundle identifier of the browser. They
/// are never part of the default selection. A name matches whole, or as the start of a bundle
/// identifier (`com.google.Chrome` also matches `com.google.Chrome.canary`). Chrome itself keeps
/// its cache in `Google/Chrome`, which `chrome` recognises.
const BROWSERS: &[(&str, &[&str])] = &[
    ("com.google.Chrome", &["com.google.Chrome"]),
    (
        "org.chromium.Chromium",
        &["Chromium", "org.chromium.Chromium"],
    ),
    (
        "org.mozilla.firefox",
        &["Firefox", "Mozilla", "org.mozilla.firefox"],
    ),
    (
        "com.apple.Safari",
        &["com.apple.Safari", "com.apple.SafariTechnologyPreview"],
    ),
    (
        "company.thebrowser.Browser",
        &["Arc", "company.thebrowser.Browser"],
    ),
    ("com.brave.Browser", &["BraveSoftware", "com.brave.Browser"]),
    (
        "com.microsoft.edgemac",
        &["Microsoft Edge", "com.microsoft.edgemac"],
    ),
    (
        "com.operasoftware.Opera",
        &["com.operasoftware.Opera", "com.operasoftware.OperaGX"],
    ),
    ("com.vivaldi.Vivaldi", &["Vivaldi", "com.vivaldi.Vivaldi"]),
    (
        "ru.yandex.desktop.yandex-browser",
        &["Yandex", "ru.yandex.desktop.yandex-browser"],
    ),
    ("com.kagi.kagimacOS", &["Orion", "com.kagi.kagimacOS"]),
    ("app.zen-browser.zen", &["zen", "app.zen-browser.zen"]),
    (
        "com.duckduckgo.macos.browser",
        &["com.duckduckgo.macos.browser"],
    ),
];
/// The browser a cache name belongs to, by its bundle identifier.
fn browser_of(name: &str) -> Option<&'static str> {
    let known = |known: &&str| {
        name.eq_ignore_ascii_case(known) || (known.contains('.') && within(name, known))
    };
    BROWSERS
        .iter()
        .find(|(_, names)| names.iter().any(known))
        .map(|(bundle, _)| *bundle)
}
pub(super) fn browser(name: &str) -> bool {
    browser_of(name).is_some()
}
/// An entry of `Library/Caches/Google` that is Chrome's: `Chrome`, `Chrome Canary`, ….
pub(super) fn chrome(name: &str) -> bool {
    name.starts_with("Chrome")
}
/// The application a cache or log folder belongs to, by bundle identifier: a folder named
/// after one, a browser the table knows, or Chrome in `Library/Caches/Google`.
pub(super) fn bundle(name: &str, in_google: bool) -> Option<String> {
    if in_google {
        return chrome(name).then(|| match name {
            "Chrome Canary" => "com.google.Chrome.canary".to_owned(),
            _ => "com.google.Chrome".to_owned(),
        });
    }
    if identifier(name) {
        return Some(name.to_owned());
    }
    browser_of(name).map(str::to_owned)
}
/// A name shaped like a bundle identifier: three or more parts of letters, digits and dashes,
/// the first a word, such as `com.example.player`. `loose.cache` is a file name.
fn identifier(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && parts[0].chars().all(|c| c.is_ascii_alphabetic())
}
/// The name is a bundle identifier under `stem`, such as `stem.beta`.
fn within(name: &str, stem: &str) -> bool {
    name.get(..stem.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(stem))
        && name[stem.len()..].starts_with(['.', '-'])
}

/// Caches of macOS itself, beside everything under `com.apple.`. They are listed but never part
/// of the default selection: the system fills them again in the background.
const APPLE: &[&str] = &[
    "AMSDataMigratorTool",
    "Animoji",
    "ARFileCache",
    "askpermissiond",
    "CloudKit",
    "com.apple",
    "FamilyCircle",
    "familycircled",
    "GameKit",
    "GeoServices",
    "JetPackCache",
    "LSMImageCache",
    "Metadata",
    "PassKit",
    "SiriTTS",
    "TrickPlay",
];
pub(super) fn apple(name: &str) -> bool {
    within(name, "com.apple") || APPLE.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// What the sweep does with a folder of `Library/Caches` that is more than a cache.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Care {
    /// Listed and held with this reason: only the program can clear it safely.
    Held(&'static str),
    /// Listed, but never part of the default selection.
    Unticked,
}
pub(super) const IDE: &str =
    "Здесь лежит не только кэш: локальная история IDE. Очистите его в самой программе.";
/// Names matched whole, or by their start when they end in `*`. Matched directly inside
/// `Library/Caches` and inside `Library/Caches/Google`.
const CARE: &[(&str, Care)] = &[
    // JetBrains IDEs keep the local history of every project in their cache folder.
    ("JetBrains", Care::Held(IDE)),
    // Android Studio does the same, in `Google/AndroidStudio…` and, in old versions, here.
    ("AndroidStudio*", Care::Held(IDE)),
    // Poetry keeps the virtual environments of projects here; they take a while to rebuild.
    ("pypoetry", Care::Unticked),
];
pub(super) fn care(name: &str) -> Option<&'static Care> {
    CARE.iter()
        .find(|(known, _)| match known.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => name.eq_ignore_ascii_case(known),
        })
        .map(|(_, care)| care)
}

/// Disk images and installer packages, by extension.
pub(super) fn installer(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["dmg", "pkg", "iso", "xip"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The names macOS gives screenshots and screen recordings, in English and in Russian.
const SHOTS: [&str; 5] = [
    "Screenshot",
    "Screen Shot",
    "Screen Recording",
    "Снимок экрана",
    "Запись экрана",
];
/// A screen capture by the mark macOS puts on it, or by its name.
pub(super) fn screenshot(path: &Path, name: &str) -> bool {
    SHOTS.iter().any(|start| name.starts_with(start)) || marked(path)
}
#[cfg(target_os = "macos")]
fn marked(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(file) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let name = c"com.apple.metadata:kMDItemIsScreenCapture";
    let size = unsafe {
        libc::getxattr(
            file.as_ptr(),
            name.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    size > 0
}
#[cfg(not(target_os = "macos"))]
fn marked(_: &Path) -> bool {
    false
}

/// Identities of the disk images mounted now, from `hdiutil info`.
pub(super) fn mounted() -> Result<Vec<(u64, u64)>, String> {
    let reply = crate::host::command("hdiutil", &["info", "-plist"], None, 15, 4 << 20)
        .and_then(|reply| reply.output())
        .map_err(|e| format!("Не удалось узнать подключённые образы: {e}."))?;
    Ok(image_paths(&String::from_utf8_lossy(&reply))
        .iter()
        .filter_map(|path| super::identity(path))
        .collect())
}
/// The `image-path` values of a property list, with the XML escapes undone.
pub(super) fn image_paths(plist: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut rest = plist;
    while let Some(at) = rest.find("<key>image-path</key>") {
        rest = &rest[at..];
        let value = rest
            .find("<string>")
            .and_then(|start| {
                let tail = &rest[start + 8..];
                Some(&tail[..tail.find("</string>")?])
            })
            .unwrap_or_default();
        let value = [
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&apos;", "'"),
        ]
        .iter()
        .fold(value.to_owned(), |text, (code, plain)| {
            text.replace(code, plain)
        })
        .replace("&amp;", "&");
        if !value.is_empty() {
            found.push(PathBuf::from(value));
        }
        rest = &rest[1..];
    }
    found
}
