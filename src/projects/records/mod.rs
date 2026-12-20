//! Records of projects. For a project the owner wants to keep only a record of, QtArchitect
//! writes one Markdown file in which every statement carries a reference: what the project
//! was, what was built, how it was structured, what is worth carrying on, how coding agents
//! were used in it and the mistakes. QtClean runs it as a program, gives it what the engine
//! already knows of the project, keeps the records in its own folder and notes each in
//! `records.json`, so the survey knows which project has one.
//!
//! QtClean writes nothing into the project and reads nothing of it for the record beyond the
//! survey and the heads of the session logs: the research is QtArchitect's.

mod context;
mod gather;
mod index;
mod look;
mod place;
mod program;
mod run;
mod settings;
mod settle;

pub(crate) use index::day;
#[cfg(test)]
pub(crate) use look::hang;

use super::scope::{Request, Snapshot};
use crate::model::now;
use context::Known;
use gather::Scratch;
use index::{Index, Last, Note};
use program::{error, failure};
use run::{Limits, Stops};
use serde::Serialize;
use serde_json::Value;
use settings::Settings;
use settle::Whose;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

/// What the owner chose for one record.
pub struct Options {
    /// Give QtArchitect the agent session logs the inventory links to the project.
    pub sessions: bool,
    /// `claude` or `codex`; QtArchitect's own default without it.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// QtArchitect does not take a ready answer from its cache.
    pub fresh: bool,
}

/// Whether QtArchitect is found, where and which version, and QtClean's folder for records
/// and exports. `warning` says what of the saved settings could not be taken.
#[derive(Serialize)]
pub struct Probe {
    found: bool,
    path: Option<PathBuf>,
    version: Option<String>,
    folder: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

/// What a record is given from beyond the records: the survey of the project, asked for only
/// once the record may start, and where the agents' programs QtArchitect may start lie.
pub struct Given<'a> {
    /// The project by groups, leftovers outside its folder included, as the survey prints it.
    pub survey: &'a dyn Fn() -> io::Result<Value>,
    /// The folders of the Claude Code and Codex the engine itself would start.
    pub agents: &'a [PathBuf],
}

/// The answer of a record, as it is printed, and the exit code it goes with.
pub struct Outcome {
    pub answer: Value,
    pub code: i32,
}

/// The survey's mark of a project's record: the newest whose file is there, or, when the disk
/// of the newest does not answer, that it is not known.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Mark {
    Present {
        file: PathBuf,
        at: u64,
        title: String,
        partial: bool,
    },
    Unknown {
        unknown: bool,
        file: PathBuf,
    },
}

/// The records whose files still lie where they were written, newest first, and those whose
/// disk does not answer. `warning` says what of the index or the settings could not be read.
#[derive(Serialize)]
pub struct Listing {
    /// The folder the records go to now.
    folder: PathBuf,
    records: Vec<Listed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}
#[derive(Serialize)]
struct Listed {
    /// The project folder's name.
    name: String,
    #[serde(flatten)]
    note: Note,
    /// The project is in the inventory; `null` when none was given.
    in_inventory: Option<bool>,
    /// The file's disk did not answer: whether it is still there is not known.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unknown: bool,
}

/// One sentence of several, or none.
fn joined(said: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let said: Vec<String> = said.into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// Says whether QtArchitect is found, without running anything but its `--version`. A folder
/// or a program given here goes into the settings first; an empty path brings back the
/// default, whatever was saved before.
pub fn probe(
    config: &Path,
    home: &Path,
    folder: Option<&Path>,
    program: Option<&Path>,
) -> io::Result<Probe> {
    let (mut settings, mut wrong) = Settings::load(config);
    if folder.is_some() || program.is_some() {
        settings.choose(folder, program)?;
        // A program chosen is run only to ask what it is, and kept only if it is QtArchitect.
        let chosen = program.filter(|path| !path.as_os_str().is_empty());
        if let Some(chosen) = chosen {
            program::version(chosen)?;
        }
        settings.save(config)?;
        // What was chosen again, and a file written anew, is wrong no more.
        wrong.file = None;
        wrong.folder.take_if(|_| folder.is_some());
        wrong.program.take_if(|_| program.is_some());
    }
    let path = program::find(&settings, home).ok();
    let version = path.as_deref().map(program::version);
    // A program found that does not answer as QtArchitect is shown, but not found.
    let other = version
        .as_ref()
        .and_then(|v| v.as_ref().err())
        .map(|e| e.to_string());
    let version = version.and_then(Result::ok);
    Ok(Probe {
        found: version.is_some(),
        version,
        path,
        folder: settings.folder(home),
        warning: joined([wrong.said(), other]),
    })
}

/// Has QtArchitect write the record of the request's project into the records folder.
/// Progress lines go to `progress` as they come. Refuses in words before anything runs; after
/// that the outcome is QtArchitect's answer, a failure with its sentence for the owner too.
pub fn record(
    request: &Request,
    options: &Options,
    given: &Given,
    progress: Box<dyn Write + Send>,
) -> io::Result<Outcome> {
    // From here on every request to stop is counted instead of ending the engine.
    let stops = Stops::start();
    match recorded(request, options, given, progress, &stops) {
        // A step the owner's stop cut short before QtArchitect started: what he gets is the
        // stop.
        Err(e) if e.kind() == io::ErrorKind::Interrupted && stops.asked() > 0 => {
            let stopped = error("cancelled", "Запись остановлена до запуска QtArchitect.");
            Ok(failure(stopped, None, options.provider.as_deref()))
        }
        done => done,
    }
}
/// The record, once the engine counts the requests to stop.
fn recorded(
    request: &Request,
    options: &Options,
    given: &Given,
    progress: Box<dyn Write + Send>,
    stops: &Stops,
) -> io::Result<Outcome> {
    let (settings, wrong) = Settings::load(request.config);
    if let Some(said) = wrong.said() {
        return Err(io::Error::other(said));
    }
    let program = program::find(&settings, request.home)?;
    // A program that stopped being QtArchitect is not run with a project.
    program::version(&program)?;
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let project = snapshot.project(request.project)?;
    let root = project.path.clone();
    // The survey refuses a project the engine may not look at; nothing is made before it.
    let survey = (given.survey)()?;
    let sessions = options.sessions.then(|| gather::logs(&snapshot, project));
    let volumes = gather::volumes(&survey);
    let (archives, facts) = gather::archives(request.config, &root, &volumes);
    let known = Known {
        archives,
        facts,
        sessions,
    };
    let context = context::context(&survey, request.home, known);
    let folder = gather::folder(&settings, request.home, &root)?;
    let at = now();
    let (mut place, damage) = {
        let _lock = index::lock(request.config)?;
        let (index, damage) = Index::read(request.config)?;
        (place::place(&index, &folder, &root, &day(at))?, damage)
    };
    let whose = Whose {
        project: &project.id,
        root: &root,
        at,
        shelf: &folder,
    };
    let provider = options.provider.as_deref();
    let mut outcome = (|| {
        let scratch = Scratch::new()?;
        let written = scratch.write(&serde_json::to_vec(&context)?)?;
        if stops.asked() > 0 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let command = command(
            &program,
            request.home,
            &root,
            &place.draft,
            &written,
            given.agents,
            options,
        );
        let limits = Limits {
            all: run::LIMIT,
            grace: run::GRACE,
        };
        let ended = run::run(command, &|| stops.asked(), limits, progress)?;
        drop(scratch);
        settle::settle(ended, request.config, &place, whose, provider)
    })();
    if let Ok(done) = &mut outcome {
        if done.code == 0 {
            place.keep();
        }
        // Notes of the index that could not be read are said whatever the record came to.
        if done.answer.get("warning").is_none()
            && let Some(warning) = damage.said(None)
        {
            done.answer["warning"] = warning.into();
        }
    }
    outcome
}

/// `qt-architect record` for the project at `root`, writing the draft, with the context file
/// and the owner's choices.
fn command(
    program: &Path,
    home: &Path,
    root: &Path,
    draft: &Path,
    given: &Path,
    agents: &[PathBuf],
    options: &Options,
) -> std::process::Command {
    let mut command = program::command(program, home, agents);
    command.arg("record").arg(root);
    command.arg("--out").arg(draft).arg("--context").arg(given);
    let chosen = [
        ("--provider", &options.provider),
        ("--model", &options.model),
        ("--effort", &options.effort),
    ];
    for (flag, value) in chosen {
        if let Some(value) = value {
            command.arg(flag).arg(value);
        }
    }
    if options.fresh {
        command.arg("--fresh");
    }
    command
}

/// The records QtClean noted whose files still exist, newest first, and those whose disk does
/// not answer. With an inventory each says whether its project is still in it. Changes
/// nothing: what cannot be read is reported.
pub fn list(config: &Path, home: &Path, inventory: Option<(&Path, &str)>) -> io::Result<Listing> {
    let (settings, wrong) = Settings::load(config);
    let (index, damage) = Index::read(config)?;
    let snapshot = inventory.map(|(report, scan)| Snapshot::load(report, scan));
    let snapshot = snapshot.transpose()?;
    let shelf = settings.records(home);
    let mut away = 0;
    let listed = index.listed().into_iter().filter(|listed| {
        let file = &listed.note.file;
        let kept = match listed.unknown {
            // Its disk does not answer: its place is judged by its path as written.
            true => file.starts_with(&shelf) && file.extension() == Some("md".as_ref()),
            false => index::shelved(file, &shelf),
        };
        away += usize::from(!kept);
        kept
    });
    let records: Vec<Listed> = listed
        .map(|listed| {
            let note = listed.note;
            Listed {
                name: note
                    .root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                in_inventory: snapshot.as_ref().map(|s| s.project(&note.project).is_ok()),
                unknown: listed.unknown,
                note: note.clone(),
            }
        })
        .collect();
    let away = (away > 0).then(|| {
        format!("Записок не в папке «Записки» или не в формате .md: {away}; они не показаны.")
    });
    Ok(Listing {
        folder: shelf,
        records,
        warning: joined([wrong.said(), damage.said(None), away]),
    })
}

/// The newest record of the project at `root` whose file still exists, for the survey, or
/// that it is not known because its disk does not answer. An index that cannot be read knows
/// no record.
pub(crate) fn last(config: &Path, home: &Path, root: &Path) -> Option<Mark> {
    let index = Index::load(config);
    let shelf = Settings::load(config).0.records(home);
    match index.last(root, &|file| index::shelved(file, &shelf)) {
        Last::None => None,
        Last::Present(note) => Some(Mark::Present {
            file: note.file.clone(),
            at: note.at,
            title: note.title.clone(),
            partial: note.partial,
        }),
        Last::Unknown(note) => Some(Mark::Unknown {
            unknown: true,
            file: note.file.clone(),
        }),
    }
}

/// QtClean's own folder for records and exports: the owner's data, which no trim takes.
pub(crate) fn folder(config: &Path, home: &Path) -> PathBuf {
    Settings::load(config).0.folder(home)
}
