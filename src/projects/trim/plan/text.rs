//! The plan as the owner reads it before confirming: what it frees first, then one line per
//! step, what stays and what stands in the way. Every name from the disk stays one line.
use super::Plan;
use crate::projects::sheet::{Kind, shown, size};

impl Plan {
    fn totals(&self) -> String {
        let mut line = format!("Разобрать проект {}", shown(&self.project));
        if let Some(bytes) = self.frees {
            line += &format!(" · освободится {}", size(bytes));
        }
        let kinds = [Kind::Worktree, Kind::Part, Kind::SessionLog, Kind::Leftover];
        for kind in kinds {
            let count = self.steps.iter().filter(|step| step.kind == kind).count();
            if let Some(word) = kind.counted().filter(|_| count > 0) {
                line += &format!(" · {word} {count}");
            }
        }
        line
    }
    /// One line per step, the total first.
    pub fn describe(&self) -> String {
        let mut lines = vec![self.totals()];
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
        let root = format!("{}/", self.root.display());
        lines.extend(self.stays.iter().map(|stay| {
            let name = stay.name.strip_prefix(&root).unwrap_or(&stay.name);
            format!(
                "Останется: {} {} — {}",
                stay.kind.noun().to_lowercase(),
                shown(name),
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
