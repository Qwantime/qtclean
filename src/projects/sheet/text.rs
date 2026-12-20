//! How a plan reads: sizes in the units Finder shows, names from the disk kept to one line,
//! and one line per step.
use super::{Kind, Step};
use std::path::Path;

/// Decimal units, as Finder and the app show them.
pub(crate) fn size(bytes: u64) -> String {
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
pub(crate) fn shown(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    text.chars().filter(|c| !hidden(*c)).take(400).collect()
}

impl Kind {
    pub(crate) fn noun(self) -> &'static str {
        match self {
            Self::Snapshot => "Снимок",
            Self::Export => "Выгрузка",
            Self::Container => "Контейнер",
            Self::Volume => "Том",
            Self::Image => "Образ",
            Self::Network => "Сеть",
            Self::Worktree => "Рабочая копия",
            Self::Leftover => "Остаток",
            Self::SessionLog => "Журнал сессий",
            Self::Folder => "Папка",
            Self::Docker => "Docker",
            Self::Part => "Часть проекта",
            Self::History => "История Git",
        }
    }
    /// The word after a count, for the kinds that are counted.
    pub(crate) fn counted(self) -> Option<&'static str> {
        Some(match self {
            Self::Container => "контейнеров",
            Self::Volume => "томов",
            Self::Image => "образов",
            Self::Network => "сетей",
            Self::Worktree => "рабочих копий",
            Self::Leftover => "остатков вне папки",
            Self::SessionLog => "журналов сессий",
            Self::Part => "частей проекта",
            Self::Snapshot | Self::Export | Self::Folder | Self::Docker | Self::History => {
                return None;
            }
        })
    }
}

impl Step {
    pub(crate) fn line(&self, root: &Path) -> String {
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
        let least = if self.partial {
            "не меньше "
        } else {
            ""
        };
        let weight = weight.map(|bytes| format!(" · {least}{}", size(bytes)));
        format!(
            "{} {place}{}: {}",
            self.kind.noun(),
            weight.unwrap_or_default(),
            self.effect
        )
    }
}
