use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub struct Reply {
    tool: String,
    code: Option<i32>,
    bytes: Vec<u8>,
}
impl Reply {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
    pub(crate) fn code(&self) -> Option<i32> {
        self.code
    }
    pub fn output(self) -> io::Result<Vec<u8>> {
        match self.code {
            Some(0) => Ok(self.bytes),
            Some(code) => Err(io::Error::other(format!(
                "{} завершился с кодом {code}",
                self.tool
            ))),
            None => Err(io::Error::other(format!("{} был прерван", self.tool))),
        }
    }
}

/// All clients collect bounded evidence. Never read user input or invoke a shell.
pub fn command(
    tool: &str,
    args: &[&str],
    cwd: Option<&Path>,
    seconds: u64,
    cap: usize,
) -> io::Result<Reply> {
    let mut proc = Command::new(tool);
    let path = if cfg!(target_os = "macos") {
        OsString::from(
            "/usr/bin:/usr/sbin:/bin:/sbin:/opt/homebrew/bin:/usr/local/bin:/Applications/Docker.app/Contents/Resources/bin",
        )
    } else {
        std::env::var_os("PATH").unwrap_or_default()
    };
    proc.args(args)
        .env_clear()
        .env("PATH", path)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = std::env::home_dir() {
        proc.env("HOME", home);
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        proc.env("SystemRoot", root);
    }
    if let Some(cwd) = cwd {
        proc.current_dir(cwd);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        proc.process_group(0);
    }
    let mut child = proc.spawn()?;
    let mut pipe = child.stdout.take().unwrap();
    let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        pipe.by_ref().take(cap as u64 + 1).read_to_end(&mut out)?;
        if out.len() > cap {
            return Err(io::Error::other("ответ превысил лимит"));
        }
        Ok(out)
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut status = None;
    loop {
        if status.is_none() {
            status = child.try_wait()?;
        }
        if status.is_some() && reader.is_finished() {
            break;
        }
        if Instant::now() >= deadline {
            #[cfg(unix)]
            // Only signal the private group created for this invocation.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{tool} не ответил за {seconds} с"),
            ));
        }
        thread::sleep(Duration::from_millis(4));
    }
    Ok(Reply {
        tool: tool.into(),
        code: status.and_then(|s| s.code()),
        bytes: reader
            .join()
            .map_err(|_| io::Error::other("ошибка чтения"))??,
    })
}

pub fn git(cwd: &Path, args: &[&str]) -> io::Result<Reply> {
    let mut opts = vec![
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        "core.hooksPath=/dev/null",
    ];
    opts.extend_from_slice(args);
    command("git", &opts, Some(cwd), 12, 32 * 1024 * 1024)
}

/// In the C locale lsof prints a byte outside printable ASCII as `\xNN` and a backslash as
/// `\\`. Without decoding, a path with non-Latin letters would never match.
fn unescape(name: &[u8]) -> Vec<u8> {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(name.len());
    let mut rest = name;
    while let Some((&first, tail)) = rest.split_first() {
        match (first, tail) {
            (b'\\', [b'x', high, low, more @ ..]) if hex(*high).zip(hex(*low)).is_some() => {
                out.push(hex(*high).unwrap_or(0) << 4 | hex(*low).unwrap_or(0));
                rest = more;
            }
            (b'\\', [b'\\', more @ ..]) => {
                out.push(b'\\');
                rest = more;
            }
            _ => {
                out.push(first);
                rest = tail;
            }
        }
    }
    out
}

pub struct Activity(Vec<PathBuf>);
impl Activity {
    #[cfg(test)]
    pub(crate) fn fixed(paths: &[&Path]) -> Self {
        Self(paths.iter().map(|p| p.to_path_buf()).collect())
    }
    pub fn observe() -> io::Result<Self> {
        #[cfg(unix)]
        {
            // A user's cwd and mapped/open files are local evidence of use.
            let uid = unsafe { libc::getuid() }.to_string();
            let out = command(
                "lsof",
                &["-nP", "-a", "-u", &uid, "-F0n"],
                None,
                12,
                16 * 1024 * 1024,
            )?
            .output()?;
            use std::os::unix::ffi::OsStrExt;
            let paths: Vec<_> = out
                .split(|b| *b == 0)
                .filter_map(|field| {
                    let field = field.strip_prefix(b"\n").unwrap_or(field);
                    let path = unescape(field.strip_prefix(b"n")?);
                    path.starts_with(b"/")
                        .then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&path)))
                })
                .collect();
            if paths.is_empty() {
                return Err(io::Error::other("список открытых файлов недоступен"));
            }
            Ok(Self(paths))
        }
        #[cfg(not(unix))]
        {
            Err(io::Error::other("проверка открытых файлов недоступна"))
        }
    }
    pub fn uses(&self, root: &Path) -> bool {
        self.0.iter().any(|p| p.starts_with(root))
    }
}

#[cfg(test)]
mod tests {
    use super::unescape;

    #[test]
    fn lsof_names_with_non_latin_letters_are_decoded() {
        let printed = br"/Users/a/Work/\xd0\xbf\xd1\x80/back\\slash/x41";
        assert_eq!(
            unescape(printed),
            "/Users/a/Work/пр/back\\slash/x41".as_bytes()
        );
        assert_eq!(unescape(br"/tail\x4"), br"/tail\x4");
    }
}
