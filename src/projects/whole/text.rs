//! The plan as the owner reads it before confirming: totals first, then what Git holds that
//! exists nowhere else, one line per step, what stays and what stands in the way.
use super::plan::{Kind, Plan, Step};
use std::path::Path;

/// Decimal units, as Finder and the app show them.
fn size(bytes: u64) -> String {
    let scaled = |unit: f64, digits: usize, name: &str| {
        format!("{:.*} {name}", digits, bytes as f64 / unit).replace('.', ",")
    };
    match bytes {
        1_000_000_000.. => scaled(1e9, 2, "ГБ"),
        1_000_000.. => scaled(1e6, 1, "МБ"),
        1_000.. => scaled(1e3, 0, "КБ"),
        _ => format!("{bytes} Б"),
    }
}
/// A name from the disk stays one line of the request, whatever it contains.
fn shown(text: &str) -> String {
    let hidden =
        |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars().filter(|c| !hidden(*c)).take(400).collect()
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Self::Snapshot => "Снимок",
            Self::Container => "Контейнер",
            Self::Volume => "Том",
            Self::Image => "Образ",
            Self::Network => "Сеть",
            Self::Worktree => "Рабочая копия",
            Self::Leftover => "Остаток",
            Self::SessionLog => "Журнал сессий",
            Self::Folder => "Папка",
            Self::Docker => "Docker",
        }
    }
    /// The word after a count, for the kinds that are counted.
    fn counted(self) -> Option<&'static str> {
        Some(match self {
            Self::Container => "контейнеров",
            Self::Volume => "томов",
            Self::Image => "образов",
            Self::Network => "сетей",
            Self::Worktree => "рабочих копий",
            Self::Leftover => "остатков вне папки",
            Self::SessionLog => "журналов сессий",
            Self::Snapshot | Self::Folder | Self::Docker => return None,
        })
    }
}

impl Step {
    fn line(&self, root: &Path) -> String {
        let place = match (&self.name, &self.path) {
            (Some(name), _) => shown(name),
            (None, Some(path)) if self.kind == Kind::Snapshot => {
                format!("в {}", shown(&path.display().to_string()))
            }
            // A path inside the project reads shorter from its root.
            (None, Some(path)) if path != root => shown(
                &path
                    .strip_prefix(root)
                    .unwrap_or(path)
                    .display()
                    .to_string(),
            ),
            (None, Some(path)) => shown(&path.display().to_string()),
            (None, None) => String::new(),
        };
        let weight = self.bytes.filter(|bytes| *bytes > 0);
        let weight = weight.map(|bytes| format!(" · {}", size(bytes)));
        format!(
            "{} {place}{}: {}",
            self.kind.noun(),
            weight.unwrap_or_default(),
            self.effect
        )
    }
}

impl Plan {
    fn totals(&self) -> String {
        let weight = self.bytes.map(|bytes| format!(" · {}", size(bytes)));
        let mut line = format!(
            "Удалить проект {} целиком{}",
            shown(&self.project),
            weight.unwrap_or_default()
        );
        let kinds = [
            Kind::Container,
            Kind::Volume,
            Kind::Image,
            Kind::Network,
            Kind::Worktree,
            Kind::Leftover,
            Kind::SessionLog,
        ];
        for kind in kinds {
            let of_kind = || self.steps.iter().filter(|step| step.kind == kind);
            let (count, bytes) = (of_kind().count(), of_kind().filter_map(|step| step.bytes));
            let bytes: u64 = bytes.sum();
            if let Some(word) = kind.counted().filter(|_| count > 0) {
                line += &format!(" · {word} {count}");
                if bytes > 0 {
                    line += &format!(" ({})", size(bytes));
                }
            }
        }
        line
    }
    /// What exists only in this folder's repository. The snapshot keeps all of it.
    pub fn git_warning(&self) -> Option<String> {
        let git = &self.git;
        if !git.repository {
            return None;
        }
        let number =
            |count: Option<usize>| count.map_or("неизвестно".into(), |n| n.to_string());
        if let Some(larger) = &git.enclosing {
            return Some(format!(
                "Git: папка входит в репозиторий {}, он остаётся на месте со своей историей. В \
                 самой папке изменённых файлов {}, неотслеживаемых {}: их сохранит снимок.",
                shown(larger),
                number(git.changed),
                number(git.untracked),
            ));
        }
        let counts = [
            git.changed,
            git.untracked,
            git.local_only_commits,
            git.stashes,
        ];
        if counts == [Some(0); 4] {
            return Some("Git: несохранённых изменений и неотправленных коммитов нет.".into());
        }
        Some(format!(
            "Git: изменённых файлов {}, неотслеживаемых {}, коммитов только на этом Mac {}, \
             stash {}. Всё это сохранит снимок.",
            number(git.changed),
            number(git.untracked),
            number(git.local_only_commits),
            number(git.stashes),
        ))
    }
    /// One line per step, counts and sizes first.
    pub fn describe(&self) -> String {
        let mut lines = vec![self.totals()];
        lines.extend(self.git_warning());
        let excluded = self.archive.excluded.iter().map(|excluded| {
            let inside = excluded.path.strip_prefix(&self.root);
            shown(&inside.unwrap_or(&excluded.path).display().to_string())
        });
        let excluded: Vec<String> = excluded.collect();
        if !excluded.is_empty() {
            lines.push(format!("Вне снимка: {}.", excluded.join(", ")));
        }
        let steps = self.steps.iter().enumerate();
        lines.extend(steps.map(|(at, step)| format!("{}. {}", at + 1, step.line(&self.root))));
        lines.extend(self.stays.iter().map(|stay| {
            format!(
                "Останется: {} {} — {}",
                stay.kind.noun().to_lowercase(),
                shown(&stay.name),
                shown(&stay.reason)
            )
        }));
        lines.extend(
            self.blockers
                .iter()
                .map(|blocker| format!("Мешает: {} {}", shown(&blocker.reason), blocker.lift)),
        );
        lines.join("\n")
    }
}
