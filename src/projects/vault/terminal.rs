//! The password line as the owner types it. At a terminal what is typed is not shown, and a
//! Ctrl-C or another request to stop while it is awaited ends the program with the terminal
//! as it was. From a pipe, as the app sends it, the line is taken as it comes.

use std::io::{self, BufRead};

#[cfg(unix)]
mod quiet {
    use std::sync::OnceLock;

    /// The terminal's settings from before what is typed was hidden.
    static SAVED: OnceLock<libc::termios> = OnceLock::new();
    const SIGNALS: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

    extern "C" fn end(_: libc::c_int) {
        // SAFETY: tcsetattr and _exit are safe to call inside a signal handler, and the saved
        // settings were stored before the handler was set.
        unsafe {
            if let Some(saved) = SAVED.get() {
                libc::tcsetattr(0, libc::TCSANOW, saved);
            }
            libc::_exit(130);
        }
    }

    /// While it lives, what is typed at the terminal on stdin is not shown.
    pub(super) struct Quiet {
        previous: [(libc::c_int, libc::sighandler_t); 4],
    }
    impl Quiet {
        /// `None` when stdin is no terminal.
        pub(super) fn start() -> Option<Self> {
            // SAFETY: the calls only read and set the terminal's settings and the handling of
            // three signals; the settings struct is the one the system fills.
            unsafe {
                if libc::isatty(0) != 1 {
                    return None;
                }
                let mut settings: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(0, &mut settings) != 0 {
                    return None;
                }
                let saved = *SAVED.get_or_init(|| settings);
                let handler = end as extern "C" fn(libc::c_int) as libc::sighandler_t;
                let previous = SIGNALS.map(|signal| {
                    let before = libc::signal(signal, handler);
                    // A signal this process was started to ignore stays ignored.
                    if before == libc::SIG_IGN {
                        libc::signal(signal, libc::SIG_IGN);
                    }
                    (signal, before)
                });
                let mut hidden = saved;
                hidden.c_lflag &= !libc::ECHO;
                libc::tcsetattr(0, libc::TCSANOW, &hidden);
                Some(Self { previous })
            }
        }
    }
    impl Drop for Quiet {
        fn drop(&mut self) {
            // SAFETY: puts back the settings and the handlers that were in place.
            unsafe {
                if let Some(saved) = SAVED.get() {
                    libc::tcsetattr(0, libc::TCSANOW, saved);
                }
                for (signal, handler) in self.previous {
                    libc::signal(signal, handler);
                }
            }
        }
    }
}

/// The first line of stdin, with what is typed hidden at a terminal.
pub fn typed() -> io::Result<String> {
    #[cfg(unix)]
    let quiet = quiet::Quiet::start();
    #[cfg(not(unix))]
    let quiet: Option<()> = None;
    if quiet.is_some() {
        eprint!("Пароль: ");
    }
    let mut line = String::new();
    let read = io::stdin().lock().read_line(&mut line);
    if quiet.is_some() {
        // The Enter that ended the line was not shown either.
        eprintln!();
    }
    drop(quiet);
    read.map(|_| line)
}
