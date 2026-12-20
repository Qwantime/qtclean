//! What a run of QtArchitect comes to. A record it says it wrote to the draft it was given takes
//! its name and is noted; anything else is a failure, said as it is: QtArchitect's own words, a
//! stop, the limit, a program that ended without an answer, or a file other than the one asked
//! for.

use super::{
    Outcome,
    index::{self, Index, Note},
    place::Place,
    program::{error, failure},
    run::{End, Ended, LIMIT},
};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Whose record it is: the project's id, its folder, when the run began, and the records
/// folder it belongs in.
pub(super) struct Whose<'a> {
    pub project: &'a str,
    pub root: &'a Path,
    pub at: u64,
    pub shelf: &'a Path,
}

/// The answer: the last line of stdout that is a JSON object.
fn answer(stdout: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(stdout);
    let mut lines = text.lines().rev();
    lines.find_map(|line| {
        serde_json::from_str::<Value>(line)
            .ok()
            .filter(Value::is_object)
    })
}

/// What the run comes to.
pub(super) fn settle(
    ended: Ended,
    config: &Path,
    place: &Place,
    whose: Whose,
    provider: Option<&str>,
) -> io::Result<Outcome> {
    let answer = answer(&ended.answer);
    // `"error": null` is no error.
    let refused = answer
        .as_ref()
        .map(|a| &a["error"])
        .filter(|e| !e.is_null());
    // QtArchitect's group was killed after the grace. Its agent runs in a group of its own,
    // which QtArchitect alone could have ended.
    let killed = match ended.killed {
        true => {
            " QtArchitect остановлен принудительно. Если запущенный им агент ещё работает, он \
             завершится сам по своему пределу времени."
        }
        false => "",
    };
    let usage = answer.as_ref().map_or(Value::Null, |a| a["usage"].clone());
    let ended_by = |kind: &str, message: String| {
        let mut said = error(kind, &message);
        said["usage"] = usage.clone();
        failure(said, None, provider)
    };
    match ended.end {
        End::Overtime => {
            let minutes = LIMIT.as_secs() / 60;
            let message = format!("QtArchitect работал дольше {minutes} минут и был остановлен.");
            return Ok(ended_by("overtime", message + killed));
        }
        // The owner's stop is what he gets, whatever QtArchitect answered while it ended.
        End::Stopped => {
            return Ok(ended_by(
                "cancelled",
                format!("Запись остановлена.{killed}"),
            ));
        }
        End::Finished => {}
    }
    if let (Some(answer), None, Some(0)) = (&answer, refused, ended.code) {
        return written(answer.clone(), config, place, whose, provider);
    }
    Ok(match answer {
        Some(answer) if refused.is_some() => failure(answer, ended.code, provider),
        _ => {
            let mut message = match ended.code {
                Some(code) => format!("QtArchitect завершился, не дав ответа (код {code})."),
                None => "QtArchitect завершился по сигналу, не дав ответа.".to_owned(),
            };
            if let Some(last) = ended.last {
                message = format!("{message} {}", crate::projects::prompt::plain(&last, 500));
            }
            failure(error("crashed", &message), None, provider)
        }
    })
}

/// A record QtArchitect says it wrote: only the draft it was given counts. It takes the
/// record's name, is noted under the lock, and is printed with the engine's own `file`.
fn written(
    mut result: Value,
    config: &Path,
    place: &Place,
    whose: Whose,
    provider: Option<&str>,
) -> io::Result<Outcome> {
    let real = |path: &Path| path.canonicalize().ok();
    let out = result["out"].as_str().map(PathBuf::from);
    let (draft, reported) = (real(&place.draft), out.as_deref().and_then(real));
    if draft.is_none() || reported != draft {
        let out = out.map_or_else(|| "без пути".into(), |out| out.display().to_string());
        let asked = place.draft.display();
        let (kind, message) = match (draft, reported) {
            (None, None) => (
                "unwritten",
                format!("QtArchitect сообщил о записке в {out}, но её нет ни там, ни в {asked}."),
            ),
            _ => (
                "misplaced",
                format!("QtArchitect сообщил о записке в {out}, а записать её просили в {asked}."),
            ),
        };
        return Ok(failure(error(kind, &message), None, provider));
    }
    let file = &place.file;
    if let Err(e) = fs::rename(&place.draft, file) {
        let message = format!(
            "QtClean не смог положить записку на место {}: {e}",
            file.display()
        );
        return Ok(failure(error("unplaced", &message), None, provider));
    }
    let unnoted = |e: io::Error| {
        let file = file.display();
        io::Error::other(format!(
            "Записка {file} записана, но не отмечена в records.json: {e}"
        ))
    };
    // Only a record in its place is noted: nothing else is ever opened from the list.
    if !index::shelved(file, whose.shelf) {
        let message = format!(
            "QtClean не отметил записку {}: она не в папке записок или не в формате .md.",
            file.display()
        );
        return Ok(failure(error("unplaced", &message), None, provider));
    }
    let lock = index::lock(config).map_err(unnoted)?;
    let (mut index, damage) = Index::read(config).map_err(unnoted)?;
    index.note(Note::of(&result, whose.project, whose.root, file, whose.at));
    let aside = index.save(config, &lock, &damage).map_err(unnoted)?;
    if let Some(warning) = damage.said(aside.as_deref()) {
        result["warning"] = warning.into();
    }
    // The draft QtArchitect was told of has taken the record's name.
    result["out"] = json!(file);
    result["file"] = json!(file);
    Ok(Outcome {
        answer: result,
        code: 0,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::projects::records::{index::Damage, place};

    /// A run that ended as `end` with this answer, for a draft in a folder of the test's own.
    struct Bench {
        _dir: tempfile::TempDir,
        config: PathBuf,
        place: Place,
    }
    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let (config, folder) = (dir.path().join("app"), dir.path().join("Записки"));
            fs::create_dir_all(&folder).unwrap();
            let index = Index::default();
            let place = place::place(&index, &folder, Path::new("/w/harbor"), "2026-12-19");
            Self {
                place: place.unwrap(),
                config,
                _dir: dir,
            }
        }
        fn settle(&self, end: End, killed: bool, answer: Value) -> Value {
            let ended = Ended {
                code: Some(0),
                answer: format!("{answer}\n").into_bytes(),
                last: None,
                end,
                killed,
            };
            let shelf = self.place.file.parent().unwrap();
            let whose = Whose {
                project: "id",
                root: Path::new("/w/harbor"),
                at: 1,
                shelf,
            };
            let done = settle(ended, &self.config, &self.place, whose, None).unwrap();
            assert!(done.code != 0 || end == End::Finished, "{}", done.answer);
            done.answer
        }
        fn noted(&self) -> bool {
            Index::read(&self.config)
                .unwrap()
                .0
                .noted(&self.place.file)
                .is_some()
        }
    }

    /// Whatever QtArchitect answered while it ended, a stop is a stop, and nothing is noted.
    #[test]
    fn a_stopped_run_is_a_stop_whatever_qt_architect_answered() {
        let bench = Bench::new();
        fs::write(&bench.place.draft, "# harbor").unwrap();
        let answer = json!({"out": bench.place.draft, "title": "Гавань", "usage": {"cost_usd": 1}});
        let stopped = bench.settle(End::Stopped, false, answer.clone());
        assert_eq!(stopped["error"]["kind"], "cancelled");
        assert_eq!(stopped["usage"]["cost_usd"], 1);
        assert!(!bench.noted());
        // Killed after the grace: what is known of its agent is said, no more.
        let killed = bench.settle(End::Overtime, true, answer);
        let message = killed["error"]["message"].as_str().unwrap();
        let agent = "QtArchitect остановлен принудительно. Если запущенный им агент ещё \
                     работает, он завершится сам по своему пределу времени.";
        assert!(message.ends_with(agent), "{message}");
        assert_eq!(killed["error"]["kind"], "overtime");
    }

    /// Nothing written is no file written elsewhere, and the engine's own failure to put the
    /// record in place is the engine's.
    #[test]
    fn nothing_written_a_file_elsewhere_and_a_record_not_put_in_place_are_told_apart() {
        let bench = Bench::new();
        let nowhere = json!({"out": bench.place.draft, "title": "x"});
        let unwritten = bench.settle(End::Finished, false, nowhere);
        assert_eq!(unwritten["error"]["kind"], "unwritten", "{unwritten}");
        let elsewhere = bench.place.file.with_file_name("other.md");
        fs::write(&elsewhere, "# other").unwrap();
        let misplaced = bench.settle(End::Finished, false, json!({"out": elsewhere}));
        assert_eq!(misplaced["error"]["kind"], "misplaced", "{misplaced}");
        // The record's name is taken by a folder that holds something: it cannot go there.
        fs::write(&bench.place.draft, "# harbor").unwrap();
        fs::remove_file(&bench.place.file).unwrap();
        fs::create_dir_all(bench.place.file.join("inside")).unwrap();
        let written = json!({"out": bench.place.draft, "title": "Гавань"});
        let unplaced = bench.settle(End::Finished, false, written);
        assert_eq!(unplaced["error"]["kind"], "unplaced", "{unplaced}");
        assert_eq!(
            unplaced["said"],
            "QtClean не смог положить записку на место."
        );
        let message = unplaced["error"]["message"].as_str().unwrap();
        assert!(
            message.starts_with("QtClean не смог положить записку на место "),
            "{message}"
        );
        assert!(!bench.noted());
        assert_eq!(Damage::None.said(None), None);
    }

    #[test]
    fn the_answer_is_the_last_line_that_is_a_json_object() {
        let stdout = b"{\"out\":\"/a.md\"}\nnot json\n[1]\n\"text\"\n\n";
        assert_eq!(answer(stdout), Some(json!({"out": "/a.md"})));
        let stdout = b"{\"error\":{\"kind\":\"io\"}}\n{\"out\":\"/b.md\",\"error\":null}\n";
        assert_eq!(answer(stdout).unwrap()["out"], "/b.md");
        assert_eq!(answer(b"panicked\n"), None);
    }
}
