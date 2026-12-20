//! What becomes of one chosen row in a plan: the step that cuts it, in one of the plan's
//! phases, or the stay that says why it does not go.
use super::{Act, Step, Store};
use crate::{
    owner::Decision,
    projects::{
        sheet::{Kind, Place, Stay},
        trim::{
            Choice,
            look::{
                Look, history,
                rows::{How, Row, Section, State},
            },
        },
    },
};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

const REMOVE: &str =
    "Убрать рабочую копию Git (git worktree remove): она чистая и слита в основную.";
const LIFTED: &str = "Он под замком, это подтверждение снимает замок.";
/// Why a cut of the history that was ticked without its lock lifted stays.
const KEPT: &str =
    "Историю обрезают только по слову владельца на этой строке: снимите с неё замок.";

/// What a move to the Trash says it does.
fn effect_of(row: &Row) -> String {
    let locked = row.state == State::Locked;
    let lifted = if locked {
        format!(" {LIFTED}")
    } else {
        String::new()
    };
    match row.step {
        Kind::Leftover if row.plain => {
            format!("В Корзину: остаток вне папки проекта, найденный только по имени.{lifted}")
        }
        Kind::Leftover => format!(
            "В Корзину: остаток вне папки проекта под идентификатором, который проект объявляет \
             своим.{lifted}"
        ),
        Kind::SessionLog if locked => format!("В Корзину: журнал сессий агента. {LIFTED}"),
        Kind::SessionLog => "В Корзину: журнал сессий агента.".into(),
        _ if locked => format!("В Корзину. {LIFTED}"),
        _ if row.restorable => "В Корзину. Его вернёт установка или сборка.".into(),
        _ => "В Корзину.".into(),
    }
}
/// What a step or a stay is called: its path, or its name.
pub(super) fn place(row: &Row) -> Place {
    match (&row.path, &row.name) {
        (Some(path), _) => Place::Path(path.clone()),
        (None, name) => Place::Name(name.clone().unwrap_or_default()),
    }
}

/// What becomes of one chosen row: a step in one of the plan's phases, with what it does and
/// what the owner's checks said about its object, or a stay.
pub(super) enum Outcome {
    Step {
        phase: usize,
        step: Step,
        act: Act,
        cautions: Vec<String>,
    },
    Stay(Stay),
}
/// `lifted`: the owner unlocked this very row. A locked row goes only then, and an owner's
/// lock is lifted by `unlocked`, the owner's decision with the lock lifted.
pub(super) fn outcome(row: &Row, lifted: bool, unlocked: Option<Decision>) -> Outcome {
    let stay = |reason: Option<String>| {
        let name = match place(row) {
            Place::Path(path) => path.display().to_string(),
            Place::Name(name) => name,
        };
        let reason = reason.unwrap_or_else(|| "Движок не отпускает объект.".into());
        Outcome::Stay(Stay {
            kind: row.step,
            name,
            reason,
        })
    };
    if row.state == State::Locked && !lifted && row.section == Section::History {
        return stay(Some(KEPT.into()));
    }
    if row.state == State::Held || row.state == State::Locked && !lifted {
        return stay(row.reason.clone());
    }
    let (phase, effect, act) = match &row.how {
        How::Checkout(checkout) => match (&checkout.linked.ticket, &checkout.discard) {
            (Some(ticket), _) => (0, REMOVE.into(), Act::Remove(ticket.clone())),
            (None, Some(ticket)) => {
                let branch = checkout.branch.as_deref();
                let branch = branch.map(|b| format!(" Ветка {b} остаётся в репозитории."));
                let with = if checkout.unsaved {
                    " вместе с несохранённой работой"
                } else {
                    ""
                };
                let effect = format!(
                    "В Корзину{with}, затем Git забывает эту рабочую копию (git worktree \
                     remove).{} Файлы можно вернуть из Корзины. Копия под замком, это \
                     подтверждение снимает замок.",
                    branch.unwrap_or_default()
                );
                (1, effect, Act::Discard(ticket.clone()))
            }
            (None, None) => return stay(row.reason.clone()),
        },
        How::Store { way, .. } => {
            let store = match (row.kind.as_str(), way) {
                (history::COMPACT, _) => Store::Compact,
                (history::SHALLOW, Some(way)) => Store::Shallow(*way),
                _ => return stay(row.reason.clone()),
            };
            let note = row.reason.clone().unwrap_or_default();
            let effect = history::effect(&row.kind, Some(&note));
            (3, effect, Act::Store(store, note))
        }
        _ => {
            let (unlock, token) = match (&row.token, unlocked) {
                (Some(token), _) => (false, token.clone()),
                (
                    None,
                    Some(Decision {
                        token: Some(token), ..
                    }),
                ) => (true, token),
                (None, Some(decision)) => return stay(decision.reason),
                (None, None) => return stay(row.reason.clone()),
            };
            (2, effect_of(row), Act::Trash { unlock, token })
        }
    };
    // What packing or cutting the history frees is known once it is done: the size of the
    // whole store would read as what goes.
    let bytes = row.bytes.filter(|_| row.section != Section::History);
    let trash = matches!(act, Act::Trash { .. } | Act::Discard(_));
    let step = Step::new(row.step, place(row), bytes, &effect)
        .trashing(trash)
        .lifting(row.state == State::Locked);
    Outcome::Step {
        phase,
        step,
        act,
        cautions: row.cautions.clone(),
    }
}

impl Look<'_> {
    /// What becomes of each chosen row, decided as the move will decide it. A row that goes
    /// takes a row locked on its own below it only when the owner unlocked that one too, and
    /// otherwise stays and names it. A row inside a chosen one that goes is no step of its own:
    /// it goes with it.
    pub(super) fn fates(&mut self, choice: &Choice, chosen: BTreeSet<usize>) -> Vec<Outcome> {
        let chosen: Vec<usize> = chosen.into_iter().collect();
        // Decided as the move will decide them, also the children a listing decided already.
        for at in &chosen {
            (self.rows[*at].decided, self.rows[*at].search) = (None, None);
        }
        self.judge(&chosen);
        // A lock goes only on the owner's word on that very row. A lock of the owner's checks
        // is then lifted by asking them once more with it lifted.
        let unlock: BTreeSet<&str> = choice.unlock.iter().map(String::as_str).collect();
        let lifted = |at: usize| unlock.contains(self.rows[at].id.as_str());
        let asked = chosen.iter().copied().filter(|at| {
            let row = &self.rows[*at];
            lifted(*at)
                && row.state == State::Locked
                && row.token.is_none()
                && matches!(row.how, How::Owner { .. })
        });
        let asked: Vec<usize> = asked.collect();
        let mut unlocked: HashMap<usize, _> =
            asked.iter().copied().zip(self.unlocked(&asked)).collect();
        let outcomes = chosen.iter().map(|at| {
            (
                *at,
                outcome(&self.rows[*at], lifted(*at), unlocked.remove(at)),
            )
        });
        let outcomes = outcomes.map(|(at, outcome)| {
            let row = &self.rows[at];
            let (Outcome::Step { .. }, Some(path)) = (&outcome, row.path.as_deref()) else {
                return (at, outcome);
            };
            // The Git store's folder is Git's own: no row lies in it.
            if row.section == Section::History {
                return (at, outcome);
            }
            let inside = |other: &Path| other != path && other.starts_with(path);
            let locked = self.rows.iter().filter(|below| {
                below.own == State::Locked
                    && below.path.as_deref().is_some_and(inside)
                    && !unlock.contains(below.id.as_str())
            });
            let Some(inner) = locked.filter_map(|below| below.path.as_deref()).min() else {
                return (at, outcome);
            };
            let reason = format!(
                "Внутри {} под замком: откройте и его, если он тоже уходит.",
                self.shown(inner)
            );
            let name = path.display().to_string();
            let kind = row.step;
            (at, Outcome::Stay(Stay { kind, name, reason }))
        });
        let outcomes: Vec<(usize, Outcome)> = outcomes.collect();
        let going = outcomes
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Step { .. }));
        let going: BTreeSet<&str> = going.map(|(at, _)| self.rows[*at].id.as_str()).collect();
        let parents: HashMap<&str, &str> = (self.rows.iter())
            .filter_map(|row| Some((row.id.as_str(), row.parent.as_deref()?)))
            .collect();
        let taken = |at: usize| {
            let mut above = self.rows[at].parent.as_deref();
            while let Some(id) = above {
                if going.contains(id) {
                    return true;
                }
                above = parents.get(id).copied();
            }
            false
        };
        let kept = outcomes.into_iter().filter(|(at, _)| !taken(*at));
        kept.map(|(_, outcome)| outcome).collect()
    }
}
