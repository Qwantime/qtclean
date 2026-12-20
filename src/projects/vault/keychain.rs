//! The repository password lives in the macOS login keychain. It reaches the keychain through
//! the input of `/usr/bin/security` and reaches restic through the output of the same tool:
//! never through arguments, the environment or this program's own output.

use super::process::{Feed, Sink, run, tool};
use std::{
    io::{self, BufRead},
    time::Duration,
};

const TOOL: &str = "/usr/bin/security";
const LIMIT: Option<Duration> = Some(Duration::from_secs(30));
/// An export asks for a password at least as long.
pub(super) const SHORTEST: usize = 12;
const LONGEST: usize = 256;

/// The keychain service of the items. Tests name their own so they never meet a real item.
fn service() -> String {
    std::env::var("QTCLEAN_VAULT_KEYCHAIN")
        .ok()
        .filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        .unwrap_or_else(|| "dev.qtclean.vault".into())
}

/// One line of the owner's input, accepted only if the keychain will hand it to restic letter
/// for letter. `security` prints any other password as hexadecimal digits, and restic trims
/// spaces at the ends: the repository would then open with a password nobody typed.
pub(super) fn read(input: &mut dyn BufRead) -> io::Result<String> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let password = line.trim_end_matches(['\n', '\r']);
    let length = password.chars().count();
    if length < SHORTEST {
        return Err(io::Error::other(format!(
            "Пароль хранилища должен быть не короче {SHORTEST} символов."
        )));
    }
    if length > LONGEST
        || password != password.trim()
        || !password.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    {
        return Err(io::Error::other(format!(
            "Пароль хранилища составляют латинские буквы, цифры и знаки, не длиннее {LONGEST} \
             символов и без пробелов по краям: другой пароль связка ключей передаст restic в \
             изменённом виде."
        )));
    }
    Ok(password.into())
}

/// Adds the item for this repository or replaces its password. The command goes to the tool's
/// input, and the password in it is spelled in hexadecimal digits, so no quoting can break.
pub(super) fn store(repo: &str, password: &str) -> io::Result<()> {
    let digits: String = password.bytes().map(|b| format!("{b:02x}")).collect();
    let line = format!(
        "add-generic-password -U -s \"{}\" -a \"{repo}\" -X {digits}\n",
        service()
    );
    let mut command = tool(TOOL);
    command.arg("-i");
    let ended = run(command, Feed::Text(line.as_bytes()), Sink::Nowhere, LIMIT)?;
    if ended.code == Some(0) {
        Ok(())
    } else {
        // The tool's own words are left out: they may quote the command.
        Err(io::Error::other("Связка ключей не приняла пароль."))
    }
}

/// Whether the keychain already has a password for this repository. The password itself is
/// not read.
pub(super) fn holds(repo: &str) -> io::Result<bool> {
    let mut command = tool(TOOL);
    command.args(["find-generic-password", "-s", &service(), "-a", repo]);
    match run(command, Feed::Nothing, Sink::Nowhere, LIMIT)?.code {
        Some(0) => Ok(true),
        // The tool's code for "no such item".
        Some(44) => Ok(false),
        _ => Err(io::Error::other("Связка ключей не ответила.")),
    }
}

/// The command restic runs to learn the password. Restic splits it into words itself and
/// knows quotes but no escapes, which is why a repository string may not contain a quote.
pub(super) fn command(repo: &str) -> String {
    format!(
        "{TOOL} find-generic-password -s \"{}\" -a \"{repo}\" -w",
        service()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> io::Result<String> {
        read(&mut text.as_bytes())
    }

    #[test]
    fn only_a_password_the_keychain_returns_unchanged_is_accepted() {
        assert_eq!(typed("correct horse 42!\n").unwrap(), "correct horse 42!");
        assert_eq!(typed("twelve-chars\r\nignored\n").unwrap(), "twelve-chars");
        let short = typed("elevenchars\n").unwrap_err().to_string();
        assert!(short.contains("не короче 12"), "{short}");
        assert!(typed("").is_err());
        for changed in [
            "пароль-из-кириллицы\n",
            " leading-space-1\n",
            "trailing-space-1 \n",
            "tab\tinside-123\n",
        ] {
            let reason = typed(changed).unwrap_err().to_string();
            assert!(reason.contains("в изменённом виде"), "{reason}");
        }
        assert!(typed(&"a".repeat(LONGEST + 1)).is_err());
    }

    #[test]
    fn restic_is_told_where_the_password_is_and_never_the_password() {
        let asked = command("/Users/a/My Backups/it's");
        assert_eq!(
            asked,
            "/usr/bin/security find-generic-password -s \"dev.qtclean.vault\" \
             -a \"/Users/a/My Backups/it's\" -w"
        );
    }
}
