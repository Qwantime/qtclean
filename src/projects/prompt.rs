//! What the engine writes for a coding agent to read, or for a terminal: every name from the
//! disk as one bounded line, and the words of a brief. A brief is written in English: the same
//! facts cost about half the tokens of Russian, and the agent answers in Russian anyway.

/// A finding id is 64 hex digits. The agent reads and types the first eight.
const SHORT: usize = 8;

/// Not a control character, a line or paragraph separator, or a direction override.
pub(crate) fn printable(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
/// A name from the disk on its way into a prompt or a terminal: one line without control
/// or direction-override characters, bounded. A folder may be named anything, including a
/// line that reads like an instruction.
pub(crate) fn plain(text: &str, most: usize) -> String {
    text.chars().filter(|c| printable(*c)).take(most).collect()
}

pub(crate) fn short(id: &str) -> &str {
    id.get(..SHORT).unwrap_or(id)
}

/// Decimal units, as Finder and the app show them.
pub(crate) fn size(bytes: u64) -> String {
    let scaled =
        |unit: f64, digits: usize, name: &str| format!("{:.*} {name}", digits, bytes as f64 / unit);
    match bytes {
        1_000_000_000.. => scaled(1e9, 2, "GB"),
        1_000_000.. => scaled(1e6, 1, "MB"),
        _ => scaled(1e3, 0, "KB"),
    }
}

pub(crate) fn ago(then: u64, now: u64) -> String {
    match now.saturating_sub(then) {
        s @ ..3600 => format!("{} min ago", s / 60),
        s @ ..172_800 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}
