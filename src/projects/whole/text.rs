//! The plan as the owner reads it before confirming: totals first, then what Git holds that
//! exists nowhere else, one line per step, what stays and what stands in the way.
use super::{
    keep::Keep,
    plan::{Kind, Plan},
};
use crate::{
    model::Limit,
    projects::{
        libraries::Evidence,
        sheet::{shown, size},
    },
};

/// A caution names this many folders, and then how many more there are.
const NAMED: usize = 3;

/// So many mentions are quoted; then how many more there are.
const QUOTED: usize = 5;
/// A mention is quoted up to this many characters.
const MENTION: usize = 80;

/// What the plan says of other projects' manifests: each that mentions a path to this project,
/// with the mention, five at most and then how many more; and those that could not be read.
pub(super) fn mentioned(evidence: &Evidence) -> Vec<String> {
    let quoted = |mention: &str| {
        let mention = shown(mention);
        match mention.char_indices().nth(MENTION) {
            Some((at, _)) => format!("{}…", &mention[..at]),
            None => mention,
        }
    };
    let mut lines: Vec<String> = evidence
        .mentions
        .iter()
        .take(QUOTED)
        .map(|(file, mention)| {
            let (file, word) = (shown(&file.display().to_string()), quoted(&mention.word));
            if mention.built {
                format!(
                    "В {file} путь, собранный из переменных, заканчивается именем этой папки: \
                     «{word}»."
                )
            } else {
                format!(
                    "В {file} упоминается путь к этому проекту: «{word}». Проверьте, не зависит \
                     ли тот проект от этой папки."
                )
            }
        })
        .collect();
    if evidence.mentions.len() > QUOTED {
        lines.push(format!("и ещё {}", evidence.mentions.len() - QUOTED));
    }
    let unread: Vec<String> = evidence
        .unread
        .iter()
        .map(|file| shown(&file.display().to_string()))
        .collect();
    let mut named = unread
        .iter()
        .take(NAMED)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if unread.len() > NAMED {
        named += &format!(" и ещё {}", unread.len() - NAMED);
    }
    match unread.len() {
        0 => {}
        1 => lines.push(format!(
            "Манифест {named} не читается: по нему зависимость не проверена."
        )),
        _ => lines.push(format!(
            "Манифесты {named} не читаются: по ним зависимость не проверена."
        )),
    }
    lines
}
/// The line of the plan that says how far other projects' manifests were searched.
fn searched(manifests: usize, limits: &[Limit]) -> String {
    let word = match (manifests % 10, manifests % 100) {
        (_, 11..=14) => "манифестов",
        (1, _) => "манифест",
        (2..=4, _) => "манифеста",
        _ => "манифестов",
    };
    let short = limits.iter().map(|limit| match limit {
        Limit::Depth => "опись не заходила глубже 8 уровней",
        Limit::Cap => "опись остановилась на 120 000 папок",
        Limit::Unreadable => "часть папок описи не прочитана",
        Limit::Older => "опись сделана прежней версией и называет не все манифесты",
    });
    let short: Vec<&str> = short.collect();
    let tail = if short.is_empty() {
        String::new()
    } else {
        format!("; {}", short.join("; "))
    };
    format!("Зависимости: просмотрено {manifests} {word} других проектов{tail}.")
}

impl Plan {
    /// Where what Git holds is kept once the folder is gone.
    fn kept(&self, many: bool) -> &'static str {
        match (&self.keep, many) {
            (Keep::Archive, true) => "Всё это сохранит снимок.",
            (Keep::Archive, false) => "их сохранит снимок",
            (Keep::Export(_), true) => "Всё это есть в выгрузке.",
            (Keep::Export(_), false) => "они есть в выгрузке",
            (Keep::Nothing, true) => "Снимка нет: всё это уйдёт в Корзину вместе с папкой.",
            (Keep::Nothing, false) => "без снимка они уйдут в Корзину вместе с папкой",
        }
    }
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
            // A sum with a size measured in part is a size at least that large too.
            let least = if of_kind().any(|step| step.partial) {
                "не меньше "
            } else {
                ""
            };
            if let Some(word) = kind.counted().filter(|_| count > 0) {
                line += &format!(" · {word} {count}");
                if bytes > 0 {
                    line += &format!(" ({least}{})", size(bytes));
                }
            }
        }
        line
    }
    /// How far other projects' manifests were searched for this one, in one line.
    pub fn dependencies(&self) -> String {
        searched(self.checked.manifests, &self.limits)
    }
    /// What exists only in this folder's repository, and what keeps it.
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
                 самой папке изменённых файлов {}, неотслеживаемых {}: {}.",
                shown(larger),
                number(git.changed),
                number(git.untracked),
                self.kept(false),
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
             stash {}. {}",
            number(git.changed),
            number(git.untracked),
            number(git.local_only_commits),
            number(git.stashes),
            self.kept(true),
        ))
    }
    /// One line per step, counts and sizes first. Without a snapshot the first line says so.
    pub fn describe(&self) -> String {
        let mut lines = vec![];
        if self.keep == Keep::Nothing {
            lines.push(
                "Ничего не сохраняется: снимка нет. Папка проекта, рабочие копии Git, остатки и \
                 журналы уходят в Корзину и возвращаются оттуда, пока Корзина не очищена. \
                 Объекты Docker остаются на месте."
                    .to_owned(),
            );
        }
        lines.push(self.totals());
        lines.extend(self.git_warning());
        let (left, outside) = match &self.keep {
            Keep::Archive => (
                self.archive.excluded.iter().map(|e| &e.path).collect(),
                "снимка",
            ),
            Keep::Export(_) => (
                self.export.iter().flat_map(|e| &e.excluded).collect(),
                "выгрузки",
            ),
            Keep::Nothing => (vec![], ""),
        };
        let left = left.into_iter().map(|path| {
            let inside = path.strip_prefix(&self.root);
            shown(&inside.unwrap_or(path).display().to_string())
        });
        let left: Vec<String> = left.collect();
        if !left.is_empty() {
            lines.push(format!("Вне {outside}: {}.", left.join(", ")));
        }
        lines.extend(self.cautions.iter().cloned());
        lines.push(self.dependencies());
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
