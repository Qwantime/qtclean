//! The Git store of a project against the real `git`: a bare repository in the test's folder
//! plays the server, a restic repository there plays the archive. Git runs without the owner's
//! global or system settings, and nothing outside the test's folder is touched. The fixture is
//! in `tests/history/place.rs`.
#![cfg(unix)]
#[path = "history/place.rs"]
mod place;
use place::{
    Idle, LABEL, LIFT, NOWHERE, Place, files, pick, progress_is_json, refused, text, traces,
};
use qtclean::{
    history::{self, Depth, Moment, Way},
    model::digest,
    vault,
};
use serde_json::{Value, json};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// Every file of the Git directory with its length and the time it was written.
fn stored(root: &Path) -> Vec<(std::path::PathBuf, u64, std::time::SystemTime)> {
    let walk = walkdir::WalkDir::new(root.join(".git")).sort_by_file_name();
    let files = walk.into_iter().map(Result::unwrap);
    let files = files.filter(|entry| entry.file_type().is_file());
    let stated = files.map(|entry| {
        let meta = entry.metadata().unwrap();
        (entry.into_path(), meta.len(), meta.modified().unwrap())
    });
    stated.collect()
}

#[test]
fn the_cut_keeps_the_history_only_the_way_the_owner_was_told() {
    let place = Place::new();
    // Everything is on the server, but the owner was told the archive would keep it.
    let shop = place.pushed("shop", 3);
    let why = place
        .shallow_by(&shop, Way::Bundle)
        .unwrap_err()
        .to_string();
    let expected = "Способ изменился: в плане история сохранялась в архив, а сейчас её \
                    подтверждает сервер. Запросите план заново.";
    assert_eq!(why, expected);
    assert_eq!(traces(&shop), [false; 4]);
    // The server is gone since the plan, and the archive is not there either.
    place.archive_elsewhere();
    let away = place.path("server away");
    fs::rename(place.server("shop"), &away).unwrap();
    let why = place.shallow(&shop).unwrap_err().to_string();
    assert!(why.starts_with("Истории нет ни на сервере"), "{why}");
    assert_eq!(traces(&shop), [false; 4]);
    assert_eq!(place.count(&shop, "--all"), 3);
}

#[test]
fn a_look_tells_what_the_store_holds_and_what_may_be_done_with_it() {
    let place = Place::new();
    let empty = place.project("empty");
    fs::create_dir_all(&empty).unwrap();
    let none = history::look(&empty, &place.config(), Depth::Full, &[]).unwrap();
    assert!(none.is_none());

    // A repository of its own with one commit, which no server and no archive holds.
    let alone = place.alone("alone", 1);
    let store = place.look(&alone);
    eprintln!("a fresh repository: {store}");
    let facts = ["commits", "tips", "shallow", "remote", "pushed", "stashes"];
    assert_eq!(pick(&store, &facts), json!([1, 1, false, null, false, 0]));
    assert_eq!(pick(&store, &["held", "cut"]), json!([null, null]));
    assert!(store["bytes"].as_u64() > Some(0), "{store}");
    let loose = store["loose"].as_u64() > Some(0) && store["packs"] == 0;
    assert!(loose, "{store}");
    assert_eq!(store["garbage_bytes"], 0);
    assert_eq!(store["can_shallow"], refused(NOWHERE, LIFT));

    // Everything is on the server, and the server answers.
    let shop = place.pushed("shop", 3);
    let store = place.look(&shop);
    eprintln!("everything pushed: {store}");
    let facts = ["commits", "remote", "pushed", "shallow"];
    assert_eq!(pick(&store, &facts), json!([3, "origin", true, false]));
    // main, origin/main and HEAD are one commit.
    assert_eq!(store["tips"], 1);
    assert_eq!(store["can_shallow"]["way"], "remote", "{store}");
    let note = store["can_shallow"]["note"].as_str().unwrap();
    assert!(note.contains("origin"), "{note}");

    // One commit only this Mac has.
    place.commit(&shop, "draft.txt", "unpushed");
    let store = place.look(&shop);
    assert_eq!(pick(&store, &["pushed", "tips"]), json!([false, 2]));
    assert_eq!(store["can_shallow"], refused(NOWHERE, LIFT));

    // A stash needs its parents.
    fs::write(shop.join("notes.txt"), "changed").unwrap();
    place.git(&shop, &["stash", "-q"]);
    let store = place.look(&shop);
    assert_eq!(store["stashes"], 1);
    assert_eq!(store["can_shallow"]["lift"], "Примените или удалите stash");

    // A shallow clone has no history to cut.
    let url = format!("file://{}", text(&place.server("shop")));
    let clone = ["clone", "-q", "--depth", "1", &url, "thin"];
    place.git(&place.path("home/Work"), &clone);
    let thin = place.look(&place.project("thin"));
    assert_eq!(pick(&thin, &["shallow", "commits"]), json!([true, 1]));
    assert!(thin["can_shallow"]["refused"].is_string(), "{thin}");

    // A folder of a larger repository and a linked checkout are not stores of their own.
    fs::create_dir(shop.join("part")).unwrap();
    let part = history::look(&shop.join("part"), &place.config(), Depth::Full, &[]);
    let part = part.unwrap();
    assert!(part.is_none());
    place.git(&shop, &["worktree", "add", "-q", "../shop-wt", "-b", "wt"]);
    let linked = history::look(&place.project("shop-wt"), &place.config(), Depth::Full, &[]);
    assert!(linked.unwrap().is_none());
}

#[test]
fn what_holds_a_store_is_said_with_what_lifts_it_and_nothing_is_done() {
    let place = Place::new();
    // A look says it; compacting refuses with the same sentence; the cut refuses with it too.
    let held = |root: &Path, sign: &str| {
        let store = place.look(root);
        let said = store["held"].as_str().unwrap_or_else(|| panic!("{store}"));
        assert!(said.contains(sign), "{said}");
        let reason = store["can_shallow"]["refused"].as_str().unwrap();
        assert_eq!(history::compact(root).unwrap_err().to_string(), said);
        let cut = place.shallow(root).unwrap_err().to_string();
        assert!(cut.starts_with(reason), "{cut}");
        said.to_owned()
    };

    // A rebase that stopped on a conflict in a linked checkout.
    let rebased = place.pushed("rebased", 2);
    let add = [
        "worktree",
        "add",
        "-q",
        "../rebased-wt",
        "-b",
        "topic",
        "HEAD~1",
    ];
    place.git(&rebased, &add);
    let linked = place.project("rebased-wt");
    place.commit(&linked, "notes.txt", "theirs");
    place.commit(&rebased, "notes.txt", "ours");
    assert!(
        !place
            .run(&linked, &["rebase", "-q", "main"])
            .status
            .success()
    );
    let said = held(&rebased, "перебазирование");
    assert!(said.contains(text(&linked)), "{said}");

    // A lock that Git left on the index.
    let locked = place.pushed("locked", 1);
    fs::write(locked.join(".git/index.lock"), "").unwrap();
    held(&locked, "index.lock");

    // A gc that runs now: the process its gc.pid names is alive.
    let packing = place.pushed("packing", 1);
    let pid = format!("{} somehost", std::process::id());
    fs::write(packing.join(".git/gc.pid"), pid).unwrap();
    held(&packing, "git gc");

    // A partial clone: some objects are only on the server.
    let server = place.server("locked");
    place.git(&server, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", text(&server));
    let clone = ["clone", "-q", "--filter=blob:none", &url, "partial"];
    place.git(&place.path("home/Work"), &clone);
    held(&place.project("partial"), "частичный клон");

    // A commit replaced by another.
    let replaced = place.pushed("replaced", 2);
    place.git(&replaced, &["replace", "HEAD", "HEAD~1"]);
    held(&replaced, "refs/replace");

    // A checkout Git calls prunable, as on a disk that is not connected. Its HEAD and index
    // count only while Git remembers it, so nothing may make Git forget it.
    let unplugged = place.pushed("unplugged", 2);
    let add = [
        "worktree",
        "add",
        "-q",
        "--detach",
        "../unplugged-wt",
        "HEAD~1",
    ];
    place.git(&unplugged, &add);
    fs::rename(place.project("unplugged-wt"), place.path("disk away")).unwrap();
    held(&unplugged, "unplugged-wt");
    let listed = place.git(&unplugged, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains("unplugged-wt") && listed.contains("prunable"));

    // A process at work in the project.
    let busy = place.pushed("busy", 1);
    let idle = Idle::in_folder(&busy);
    held(&busy, "«sleep»");
    drop(idle);
}

#[test]
fn compacting_packs_the_store_and_keeps_every_commit_a_ref_reaches() {
    let place = Place::new();
    let shop = place.pushed("shop", 5);
    place.git(&shop, &["tag", "-a", "v1", "-m", "v1", "HEAD~2"]);
    place.git(&shop, &["checkout", "-q", "-b", "side", "HEAD~3"]);
    place.commit(&shop, "side.txt", "side");
    place.git(&shop, &["checkout", "-q", "main"]);
    fs::write(shop.join("notes.txt"), "kept in the stash").unwrap();
    place.git(&shop, &["stash", "-q"]);
    // A commit dropped by a reset: its reflog entry is new, so it stays a week.
    let dropped = place.commit(&shop, "dropped.txt", "dropped");
    place.git(&shop, &["reset", "-q", "--hard", "HEAD~1"]);
    // Two objects nothing reaches: one written a month ago goes, a fresh one stays.
    let object = |content: &str| {
        let file = place.path(content);
        fs::write(&file, content).unwrap();
        let id = place.git(&shop, &["hash-object", "-w", text(&file)]);
        let stored = shop.join(format!(".git/objects/{}/{}", &id[..2], &id[2..]));
        (stored, id)
    };
    let (old_file, old) = object("old garbage");
    let (_, fresh) = object("fresh garbage");
    let month_ago = Command::new("touch")
        .args(["-t", "202001010000", text(&old_file)])
        .status()
        .unwrap();
    assert!(month_ago.success());
    let reachable = place.git(&shop, &["rev-list", "--all"]);
    let before = place.look(&shop);

    let packed = serde_json::to_value(history::compact(&shop).unwrap()).unwrap();
    eprintln!("compact: {packed}");
    let smaller = packed["after"].as_u64() <= packed["before"].as_u64();
    assert!(smaller, "{packed}");
    assert_eq!(packed["before"], before["bytes"]);
    assert_eq!(place.git(&shop, &["rev-list", "--all"]), reachable);
    place.git(&shop, &["fsck", "--no-progress"]);
    let exists = |id: &str| place.run(&shop, &["cat-file", "-e", id]).status.success();
    assert!(!exists(&old) && exists(&fresh) && exists(&dropped));
    // Newer Git keeps the fresh object in a pack of its own, older Git keeps it loose.
    let after = place.look(&shop);
    let fewer = after["loose"].as_u64() < before["loose"].as_u64();
    assert!(fewer, "{after}");
    assert!(after["packs"].as_u64() >= Some(1), "{after}");
    assert_eq!(after["stashes"], 1);

    // An unfinished merge holds the store, and nothing is done.
    place.git(&shop, &["checkout", "-q", "-b", "other", "HEAD~1"]);
    place.commit(&shop, "notes.txt", "theirs");
    place.git(&shop, &["checkout", "-q", "main"]);
    place.commit(&shop, "notes.txt", "ours");
    assert!(!place.run(&shop, &["merge", "-q", "other"]).status.success());
    let store = place.look(&shop);
    let held = store["held"].as_str().unwrap();
    let told = held.contains("слияние") && held.contains("git merge --abort");
    assert!(told, "{held}");
    assert_eq!(store["can_shallow"]["refused"], "Не завершено слияние Git");
    let refusal = history::compact(&shop).unwrap_err().to_string();
    assert_eq!(refusal, held);
}

#[test]
fn the_history_on_the_server_is_cut_to_the_tips_and_comes_back() {
    let place = Place::new();
    let shop = place.pushed("shop", 6);
    place.git(&shop, &["tag", "-a", "v1", "-m", "first release", "HEAD~3"]);
    place.git(&shop, &["checkout", "-q", "-b", "side", "HEAD~2"]);
    place.commit(&shop, "side.txt", "one");
    place.commit(&shop, "side.txt", "two");
    place.git(&shop, &["checkout", "-q", "main"]);
    let add = ["worktree", "add", "-q", "../shop-wt", "-b", "wt", "HEAD~1"];
    place.git(&shop, &add);
    let linked = place.project("shop-wt");
    place.commit(&linked, "linked.txt", "in the linked checkout");
    place.git(&shop, &["push", "-q", "origin", "side", "wt", "v1"]);
    // Work in progress that the cut must not touch.
    fs::write(shop.join("notes.txt"), "edited, not committed").unwrap();
    fs::write(shop.join("scratch.txt"), "untracked").unwrap();
    fs::write(linked.join("linked.txt"), "edited there").unwrap();
    let commits = place.count(&shop, "--all");
    let state = |root: &Path| {
        let head = place.git(root, &["rev-parse", "HEAD"]);
        let status = place.git(root, &["status", "--porcelain"]);
        (head, status, files(root))
    };
    let (main_before, linked_before) = (state(&shop), state(&linked));
    let side = place.git(&shop, &["rev-parse", "side"]);
    let old = place.git(&shop, &["rev-parse", "main~4"]);
    // Packed first, so a commit-graph of the whole history is there before the cut, and the
    // cut follows at once: its pack was written in the second the cut starts.
    history::compact(&shop).unwrap();
    assert!(shop.join(".git/objects/info/commit-graph").exists());
    let store = place.look(&shop);
    assert_eq!(store["can_shallow"]["way"], "remote", "{store}");
    place.pack_just_written(&shop);

    let mut progress = Vec::new();
    let cut = history::shallow(&shop, &place.config(), &[], Way::Remote, &mut progress).unwrap();
    let cut = serde_json::to_value(cut).unwrap();
    eprintln!("cut: {cut}");
    progress_is_json(&progress);
    let shape = pick(&cut, &["way", "commits_before", "snapshots"]);
    assert_eq!(shape, json!(["remote", commits, []]));
    assert!(cut["after"].as_u64() < cut["before"].as_u64(), "{cut}");
    assert_eq!(place.count(&shop, "HEAD"), 1);
    // What lay below the boundary is gone from the store, not only hidden.
    assert!(!place.exists(&shop, &old));
    assert_eq!(state(&shop), main_before);
    assert_eq!(state(&linked), linked_before);
    assert_eq!(place.git(&shop, &["rev-parse", "side"]), side);
    assert_eq!(place.count(&shop, "side"), 1);
    assert_eq!(traces(&shop), [true, true, false, false]);
    let note = place.note(&shop);
    let written = pick(&note, &["way", "remote", "url", "commits", "snapshots"]);
    let url = place.server("shop");
    assert_eq!(written, json!(["remote", "origin", url, commits, []]));
    let tips = note["tips"].as_array().unwrap();
    let shallow = fs::read_to_string(shop.join(".git/shallow")).unwrap();
    assert_eq!(shallow.lines().collect::<Vec<_>>(), *tips);
    let store = place.look(&shop);
    let counted = pick(&store, &["shallow", "commits"]);
    assert_eq!(counted, json!([true, tips.len()]));
    assert_eq!(store["cut"], note);
    assert!(store["can_shallow"]["refused"].is_string(), "{store}");
    place.git(&shop, &["fsck", "--no-progress"]);

    // A server that does not answer brings nothing back and leaves the cut as it was.
    let (server, away) = (place.server("shop"), place.path("server away"));
    fs::rename(&server, &away).unwrap();
    let failed = place.restore(&shop).unwrap_err();
    assert!(failed.to_string().contains("с сервера origin"), "{failed}");
    assert_eq!(traces(&shop), [true, true, false, false]);
    assert_eq!(place.count(&shop, "HEAD"), 1);
    fs::rename(&away, &server).unwrap();

    // A restore stopped while the boundary was set aside. A look writes nothing: it says the
    // restore was stopped and holds the store, at a glance and in full.
    let (boundary, aside) = (shop.join(".git/shallow"), shop.join(".git/shallow.qtclean"));
    fs::rename(&boundary, &aside).unwrap();
    let before = stored(&shop);
    let stopped = "Возврат истории был прерван: нажмите «Вернуть историю» ещё раз.";
    for depth in [Depth::Quick, Depth::Full] {
        let store = place.look_at(&shop, depth);
        assert_eq!(store["held"], stopped, "{store}");
        let refused = store["can_shallow"]["refused"].as_str().unwrap();
        assert_eq!(refused, "Возврат истории был прерван");
    }
    assert_eq!(traces(&shop), [false, true, false, true]);
    assert_eq!(
        stored(&shop),
        before,
        "a look writes nothing into the store"
    );
    // Packing puts it back before it packs, under its lock.
    history::compact(&shop).unwrap();
    assert_eq!(traces(&shop), [true, true, false, false]);
    assert_eq!(place.count(&shop, "HEAD"), 1);
    // And so does the next restore before it asks the server.
    fs::rename(&boundary, &aside).unwrap();

    // The app's button: the project of the inventory, the history from the server.
    let home = place.path("home");
    let report = json!({
        "schema": 1, "scan_id": "scan-1", "roots": [home.join("Work")], "findings": [],
        "projects": [{"id": digest(shop.as_os_str().as_encoded_bytes()), "path": shop, "links": []}],
    });
    let saved = place.path("last.json");
    fs::write(&saved, report.to_string()).unwrap();
    let project = report["projects"][0]["id"].as_str().unwrap();
    let button = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_qtclean"));
        command.env("HOME", &home).arg("history-restore");
        command.args(["--report", text(&saved), "--scan", "scan-1"]);
        command.args(["--project", project, "--config", text(&place.config())]);
        command.output().unwrap()
    };
    let back = button();
    let said = String::from_utf8_lossy(&back.stderr);
    assert!(back.status.success(), "{said}");
    progress_is_json(&back.stderr);
    let restored: Value = serde_json::from_slice(&back.stdout).unwrap();
    assert_eq!(restored, json!({"commits": commits}));
    assert_eq!(place.count(&shop, "--all"), commits);
    assert!(place.exists(&shop, &old));
    assert_eq!(traces(&shop), [false; 4]);
    assert_eq!(state(&shop), main_before);
    assert_eq!(state(&linked), linked_before);
    place.git(&shop, &["fsck", "--no-progress"]);
    assert_eq!(place.look(&shop)["can_shallow"]["way"], "remote");
    // Once more there is nothing to bring back.
    let again = button();
    assert!(!again.status.success() && again.stdout.is_empty());
    let why = String::from_utf8_lossy(&again.stderr);
    assert!(why.contains("не обрезал"), "{why}");
}

#[test]
fn commits_made_while_the_server_is_asked_stay_above_the_boundary() {
    let place = Place::new();
    let shop = place.pushed("shop", 4);
    let checked = place.git(&shop, &["rev-parse", "HEAD"]);
    let commits = place.count(&shop, "--all");
    place.settle();
    // An agent commits twice once the server has confirmed the tips.
    let mut made = Vec::new();
    let mut agent = |moment| {
        if moment == Moment::Checked {
            made.push(place.commit(&shop, "agent.txt", "one"));
            made.push(place.commit(&shop, "agent.txt", "two"));
        }
    };
    let config = place.config();
    let cut = history::shallow_with(
        &shop,
        &config,
        &[],
        Way::Remote,
        &mut io::sink(),
        &mut agent,
    )
    .unwrap();
    assert_eq!(cut.way, Way::Remote);
    assert_eq!(place.note(&shop)["tips"], json!([checked]));
    assert_eq!(place.count(&shop, "HEAD"), 3);
    let exists = |id: &str| place.run(&shop, &["cat-file", "-e", id]).status.success();
    assert!(made.iter().all(|id| exists(id)), "{made:?}");
    place.git(&shop, &["fsck", "--no-progress"]);

    // The remote is gone by its name; the address the note kept still brings the history back,
    // while a terminal works in the project: a restore only adds.
    place.git(&shop, &["remote", "remove", "origin"]);
    let terminal = Idle::in_folder(&shop);
    let back = place.restore(&shop).unwrap();
    drop(terminal);
    assert_eq!(back.commits, commits + 2);
    assert_eq!(place.count(&shop, "HEAD"), commits + 2);
    assert_eq!(traces(&shop), [false; 4]);
    assert!(
        place
            .git(&shop, &["for-each-ref", "refs/qtclean-history/"])
            .is_empty()
    );
    place.git(&shop, &["fsck", "--no-progress"]);
}

#[test]
fn what_the_owner_writes_during_the_cut_survives_it() {
    let place = Place::new();
    let shop = place.pushed("shop", 3);
    place.settle();
    // While the boundary is checked, an editor saves a file and a tool writes a blob and a
    // commit whose branch it has not moved yet.
    let mut written = Vec::new();
    let mut owner = |moment| {
        if moment == Moment::Drawn {
            fs::write(shop.join("notes.txt"), "autosaved").unwrap();
            let blob = place.git(&shop, &["hash-object", "-w", "notes.txt"]);
            let commit = [
                "commit-tree",
                "HEAD^{tree}",
                "-p",
                "HEAD",
                "-m",
                "in flight",
            ];
            written.extend([blob, place.git(&shop, &commit)]);
        }
    };
    let config = place.config();
    history::shallow_with(
        &shop,
        &config,
        &[],
        Way::Remote,
        &mut io::sink(),
        &mut owner,
    )
    .unwrap();
    assert_eq!(place.count(&shop, "HEAD"), 1);
    assert_eq!(
        fs::read_to_string(shop.join("notes.txt")).unwrap(),
        "autosaved"
    );
    for id in &written {
        assert!(
            place.run(&shop, &["cat-file", "-e", id]).status.success(),
            "{id}"
        );
    }
    // The tool moves its branch: the commit and everything it needs are there.
    place.git(&shop, &["update-ref", "refs/heads/main", &written[1]]);
    place.git(&shop, &["fsck", "--no-progress"]);
    assert_eq!(place.count(&shop, "HEAD"), 2);
}

#[test]
fn a_detached_head_of_the_project_survives_the_cut_and_the_restore() {
    let place = Place::new();
    let shop = place.pushed("shop", 4);
    place.git(&shop, &["checkout", "-q", "--detach", "HEAD~1"]);
    let head = place.git(&shop, &["rev-parse", "HEAD"]);
    place.settle();
    assert_eq!(place.shallow(&shop).unwrap().way, Way::Remote);
    assert_eq!(place.git(&shop, &["rev-parse", "HEAD"]), head);
    assert_eq!(place.count(&shop, "HEAD"), 1);
    assert!(place.git(&shop, &["status", "--porcelain"]).is_empty());
    place.restore(&shop).unwrap();
    assert_eq!(place.git(&shop, &["rev-parse", "HEAD"]), head);
    assert_eq!(place.count(&shop, "HEAD"), 3);
    place.git(&shop, &["fsck", "--no-progress"]);
}

#[test]
fn the_history_is_not_cut_when_it_could_not_be_brought_back() {
    let place = Place::new();
    let untouched = |root: &Path, commits: u64| {
        assert_eq!(traces(root), [false; 4]);
        assert_eq!(place.count(root, "--all"), commits);
    };
    let refusal = |root: &Path| place.shallow(root).unwrap_err().to_string();
    // Work that is neither on the server nor in an archive.
    let shop = place.pushed("shop", 3);
    place.commit(&shop, "draft.txt", "only here");
    assert_eq!(refusal(&shop), format!("{NOWHERE}. {LIFT}."));
    untouched(&shop, 4);

    // A stash.
    let stashed = place.pushed("stashed", 2);
    fs::write(stashed.join("notes.txt"), "half done").unwrap();
    place.git(&stashed, &["stash", "-q"]);
    let why = refusal(&stashed);
    assert!(why.ends_with("Примените или удалите stash."), "{why}");
    // The stash is two commits: the working tree and the index.
    untouched(&stashed, 4);

    // Already shallow.
    let url = format!("file://{}", text(&place.server("shop")));
    let clone = ["clone", "-q", "--depth", "1", &url, "thin"];
    place.git(&place.path("home/Work"), &clone);
    let thin = place.project("thin");
    assert!(refusal(&thin).contains("неглубокая копия"));
    assert_eq!(place.count(&thin, "--all"), 1);

    // A linked checkout on a commit that no branch or tag reaches.
    let loose = place.pushed("loose", 2);
    let add = ["worktree", "add", "-q", "--detach", "../loose-wt"];
    place.git(&loose, &add);
    place.commit(&place.project("loose-wt"), "lost.txt", "on no branch");
    let why = refusal(&loose);
    let told = why.contains("loose-wt") && why.contains("Создайте там ветку");
    assert!(told, "{why}");
    assert!(!loose.join(".git/shallow").exists());

    // The server lost a branch that this Mac still thinks it has.
    let lost = place.pushed("lost", 2);
    place.git(&lost, &["checkout", "-q", "-b", "gone"]);
    place.commit(&lost, "gone.txt", "pushed, then deleted on the server");
    place.git(&lost, &["push", "-q", "origin", "gone"]);
    place.git(&place.server("lost"), &["branch", "-D", "gone"]);
    let store = place.look(&lost);
    assert_eq!(store["pushed"], true);
    assert_eq!(store["can_shallow"], refused(NOWHERE, LIFT));
    assert_eq!(refusal(&lost), format!("{NOWHERE}. {LIFT}."));
    untouched(&lost, 3);

    // Notes and the refs a filter-branch keeps are refs no server has: only an archive could
    // keep their history.
    let noted = place.pushed("noted", 2);
    place.git(&noted, &["notes", "add", "-m", "reviewed", "HEAD"]);
    assert_eq!(place.look(&noted)["can_shallow"], refused(NOWHERE, LIFT));
    let filtered = place.pushed("filtered", 2);
    let tree = "HEAD^{tree}";
    let rewritten = place.git(
        &filtered,
        &["commit-tree", tree, "-p", "HEAD~1", "-m", "old"],
    );
    let original = ["update-ref", "refs/original/refs/heads/main", &rewritten];
    place.git(&filtered, &original);
    assert_eq!(place.look(&filtered)["can_shallow"], refused(NOWHERE, LIFT));
}

#[test]
fn a_server_that_shares_this_store_is_not_somewhere_else() {
    let place = Place::new();
    let nowhere = |root: &Path| {
        let store = place.look(root);
        assert_eq!(pick(&store, &["pushed", "remote"]), json!([true, "origin"]));
        assert_eq!(store["can_shallow"], refused(NOWHERE, LIFT), "{store}");
    };
    // A linked checkout of the store itself, named as its server.
    let shop = place.alone("shop", 3);
    place.git(&shop, &["worktree", "add", "-q", "../shop-wt", "-b", "wt"]);
    place.git(
        &shop,
        &["remote", "add", "origin", text(&place.project("shop-wt"))],
    );
    place.git(&shop, &["fetch", "-q", "origin"]);
    nowhere(&shop);

    // The store itself, by its file:// address.
    let me = place.alone("me", 2);
    place.git(
        &me,
        &["remote", "add", "origin", &format!("file://{}", text(&me))],
    );
    place.git(&me, &["fetch", "-q", "origin"]);
    nowhere(&me);

    // A bare repository that takes its objects from this store (git clone --shared).
    let lender = place.alone("lender", 2);
    let shared = place.path("servers/shared.git");
    let clone = [
        "clone",
        "-q",
        "--bare",
        "--shared",
        text(&lender),
        text(&shared),
    ];
    place.git(&place.root, &clone);
    place.git(&lender, &["remote", "add", "origin", text(&shared)]);
    place.git(&lender, &["fetch", "-q", "origin"]);
    nowhere(&lender);

    // A shallow bare clone kept here as a backup holds no history either.
    let kept = place.alone("kept", 3);
    let backup = place.path("servers/kept.git");
    let url = format!("file://{}", text(&kept));
    place.git(
        &place.root,
        &["clone", "-q", "--bare", "--depth", "1", &url, text(&backup)],
    );
    assert!(backup.join("shallow").exists());
    place.git(&kept, &["remote", "add", "origin", text(&backup)]);
    place.git(&kept, &["fetch", "-q", "origin"]);
    nowhere(&kept);
}

#[test]
fn neither_a_remote_nor_a_setting_of_the_store_makes_git_run_a_program() {
    let place = Place::new();
    let marker = place.path("ran");
    let script = place.path("program.sh");
    let body = format!("#!/bin/sh\ntouch '{}'\nexit 1\n", text(&marker));
    fs::write(&script, body).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    // The remote's upload-pack is the repository's own setting: the check uses Git's.
    let shop = place.pushed("shop", 2);
    place.git(
        &shop,
        &["config", "remote.origin.uploadpack", text(&script)],
    );
    assert_eq!(place.look(&shop)["can_shallow"]["way"], "remote");
    // A remote that would run a command, or a helper program, is no server.
    let ext = place.pushed("ext", 2);
    let command = format!("ext::{} %S", text(&script));
    place.git(&ext, &["remote", "set-url", "origin", &command]);
    assert_eq!(place.look(&ext)["can_shallow"], refused(NOWHERE, LIFT));
    let helper = place.pushed("helper", 2);
    place.git(
        &helper,
        &[
            "remote",
            "set-url",
            "origin",
            &format!("{} %S", text(&script)),
        ],
    );
    place.git(&helper, &["config", "remote.origin.vcs", "ext"]);
    assert_eq!(place.look(&helper)["can_shallow"], refused(NOWHERE, LIFT));
    assert!(!marker.exists());
    // A packing hook of the store's own holds it: packing would run that program.
    let hooked = place.pushed("hooked", 2);
    place.git(&hooked, &["config", "gc.recentObjectsHook", text(&script)]);
    let held = place.look(&hooked)["held"].as_str().unwrap().to_owned();
    assert!(held.contains("gc.recentObjectsHook"), "{held}");
    assert_eq!(history::compact(&hooked).unwrap_err().to_string(), held);
    assert!(!marker.exists());
}

#[test]
fn another_operation_on_the_store_is_waited_for_and_then_refused() {
    let place = Place::new();
    let shop = place.pushed("shop", 2);
    history::compact(&shop).unwrap();
    // The lock stays where it is: only the system lets go of it, when its process ends.
    let lock = shop.join(".git/qtclean-history.lock");
    assert!(lock.exists());
    let other = fs::File::open(&lock).unwrap();
    other.lock().unwrap();
    let began = Instant::now();
    let refusal = history::compact(&shop).unwrap_err().to_string();
    let message = "QtClean уже работает с этим хранилищем: дождитесь окончания.";
    assert_eq!(refusal, message);
    assert!(
        began.elapsed() >= Duration::from_secs(1),
        "it waited a little first"
    );
    assert_eq!(place.shallow(&shop).unwrap_err().to_string(), message);
    assert_eq!(place.restore(&shop).unwrap_err().to_string(), message);
    let store = place.look(&shop);
    let held = store["held"].as_str().unwrap();
    assert!(held.starts_with("QtClean уже работает"), "{held}");
    assert!(store["can_shallow"]["refused"].is_string(), "{store}");
    drop(other);
    history::compact(&shop).unwrap();
    assert!(lock.exists());
    assert_eq!(place.look(&shop)["held"], Value::Null);
}

#[test]
fn a_restore_finds_the_boundary_set_aside_beside_another_one() {
    let place = Place::new();
    let shop = place.pushed("shop", 4);
    let other = place.alone("other", 0);
    place.commit(&other, "other.txt", "one");
    place.commit(&other, "other.txt", "two");
    place.settle();
    place.shallow(&shop).unwrap();
    // A later shallow fetch draws a boundary of its own.
    let url = format!("file://{}", text(&other));
    place.git(
        &shop,
        &[
            "fetch",
            "-q",
            "--depth",
            "1",
            &url,
            "main:refs/heads/foreign",
        ],
    );
    let foreign = place.git(&shop, &["rev-parse", "foreign"]);
    // A restore from the archive stopped after it had set the whole boundary aside and drawn
    // the other one alone.
    let (boundary, aside) = (shop.join(".git/shallow"), shop.join(".git/shallow.qtclean"));
    fs::rename(&boundary, &aside).unwrap();
    fs::write(&boundary, format!("{foreign}\n")).unwrap();
    // The next restore puts the whole boundary back first, lifts its own and keeps the other.
    assert_eq!(place.restore(&shop).unwrap().commits, 5);
    assert_eq!(
        fs::read_to_string(&boundary).unwrap(),
        format!("{foreign}\n")
    );
    assert_eq!(traces(&shop), [true, false, false, false]);
    assert_eq!(place.count(&shop, "main"), 4);
    place.git(&shop, &["fsck", "--no-progress"]);
}

#[test]
fn a_store_that_lends_its_objects_or_borrows_them_is_not_cut() {
    let place = Place::new();
    let config = place.config();
    let shop = place.pushed("shop", 3);
    let user = place.project("user");
    let clone = ["clone", "-q", "--shared", text(&shop), "user"];
    place.git(&place.path("home/Work"), &clone);
    // The other projects of the inventory, one of them gone since the scan.
    let others = [place.project("gone"), user.clone(), shop.clone()];
    let refusal =
        history::shallow(&shop, &config, &others, Way::Remote, &mut io::sink()).unwrap_err();
    let expected = format!(
        "Проект {} берёт объекты из этого хранилища (git clone --shared). Сначала выполните в \
         нём git repack -a -d и удалите .git/objects/info/alternates.",
        text(&user)
    );
    assert_eq!(refusal.to_string(), expected);
    assert_eq!(traces(&shop), [false; 4]);
    // The board says it before the click, also at a glance.
    for depth in [Depth::Quick, Depth::Full] {
        let store = history::look(&shop, &config, depth, &others)
            .unwrap()
            .unwrap();
        let store = serde_json::to_value(store).unwrap();
        let said = pick(&store["can_shallow"], &["refused", "lift"]);
        let said = format!(
            "{}. {}.",
            said[0].as_str().unwrap(),
            said[1].as_str().unwrap()
        );
        assert_eq!(said, expected);
    }

    // The borrower itself.
    let store = place.look(&user);
    let reason = store["can_shallow"]["refused"].as_str().unwrap();
    assert!(reason.contains("alternates"), "{store}");
    let why = place.shallow(&user).unwrap_err().to_string();
    assert!(why.contains("alternates"), "{why}");
    assert_eq!(traces(&user), [false; 4]);
}

#[test]
fn a_check_that_fails_before_the_prune_leaves_the_whole_history() {
    let place = Place::new();
    let shop = place.pushed("shop", 4);
    // A file of the last commit loses its object: the store was damaged before the cut.
    place.commit(&shop, "lost.txt", "an object that goes missing");
    place.git(&shop, &["push", "-q", "origin", "main"]);
    let id = place.git(&shop, &["rev-parse", "HEAD:lost.txt"]);
    fs::remove_file(shop.join(format!(".git/objects/{}/{}", &id[..2], &id[2..]))).unwrap();
    assert_eq!(place.look(&shop)["can_shallow"]["way"], "remote");

    let failure = place.shallow(&shop).unwrap_err().to_string();
    eprintln!("the failure: {failure}");
    let told = failure.contains("git fsck") && failure.contains("Ничего не потеряно");
    assert!(told, "{failure}");
    assert_eq!(traces(&shop), [false; 4]);
    assert_eq!(place.count(&shop, "--all"), 5);
    assert_eq!(place.count(&shop, "HEAD"), 5);
}

#[test]
fn a_boundary_that_cannot_be_taken_back_is_said_to_stay() {
    // Root writes into a folder without write permission.
    if unsafe { libc::getuid() } == 0 {
        return;
    }
    let place = Place::new();
    let shop = place.pushed("shop", 3);
    let git = shop.join(".git");
    let mode = |mode| fs::set_permissions(&git, fs::Permissions::from_mode(mode)).unwrap();
    // The owner commits, so the check fails, and the Git directory becomes read-only.
    let mut owner = |moment| {
        if moment == Moment::Drawn {
            place.commit(&shop, "late.txt", "late");
            mode(0o555);
        }
    };
    let config = place.config();
    let failed = history::shallow_with(
        &shop,
        &config,
        &[],
        Way::Remote,
        &mut io::sink(),
        &mut owner,
    );
    mode(0o755);
    let failed = failed.unwrap_err().to_string();
    assert!(failed.contains("Граница истории осталась"), "{failed}");
    assert!(!failed.contains("граница снята"), "{failed}");
    assert_eq!(traces(&shop), [true, true, false, false]);
    // Nothing was pruned, and the note says where the history is.
    assert_eq!(place.restore(&shop).unwrap().commits, 4);
    assert_eq!(traces(&shop), [false; 4]);
}

#[test]
fn a_quick_look_asks_neither_the_server_nor_the_archive() {
    let place = Place::new();
    // A server that would keep a full look waiting: nothing routes to this address.
    let far = place.alone("far", 2);
    place.git(
        &far,
        &["remote", "add", "origin", "ssh://git@192.0.2.1/far.git"],
    );
    place.git(&far, &["update-ref", "refs/remotes/origin/main", "main"]);
    let began = Instant::now();
    let quick = place.look_at(&far, Depth::Quick);
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(quick["can_shallow"]["way"], "remote", "{quick}");
    let note = quick["can_shallow"]["note"].as_str().unwrap();
    assert!(note.contains("после проверки сервера"), "{note}");

    // An archive that is set up but not there: a quick look reads only its settings.
    place.archive_elsewhere();
    let near = place.alone("near", 2);
    let quick = place.look_at(&near, Depth::Quick);
    assert_eq!(quick["can_shallow"]["way"], "bundle", "{quick}");
    let note = quick["can_shallow"]["note"].as_str().unwrap();
    assert!(note.contains("после проверки архива"), "{note}");
    let full = place.look_at(&near, Depth::Full);
    assert_eq!(full["can_shallow"], refused(NOWHERE, LIFT));
}

#[test]
fn the_history_goes_into_the_archive_and_comes_back_from_it() {
    let place = Place::new();
    if !place.archive() {
        return;
    }
    let config = place.config();
    let shop = place.pushed("shop", 5);
    // Refs that no server has: a note, the ref a filter-branch keeps, a tag, and a detached
    // HEAD with a commit of its own.
    place.git(&shop, &["notes", "add", "-m", "reviewed", "HEAD~1"]);
    let tree = "HEAD^{tree}";
    let rewritten = place.git(&shop, &["commit-tree", tree, "-p", "HEAD~2", "-m", "old"]);
    let original = ["update-ref", "refs/original/refs/heads/main", &rewritten];
    place.git(&shop, &original);
    place.git(&shop, &["tag", "-a", "v1", "-m", "v1", "HEAD~3"]);
    place.git(&shop, &["checkout", "-q", "--detach"]);
    let detached = place.commit(&shop, "detached.txt", "on no branch");
    // Somebody else pushes two commits, which a fetch brings in while the bundle is saved.
    let url = format!("file://{}", text(&place.server("shop")));
    place.git(&place.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = place.path("elsewhere");
    let fetched = [
        place.commit(&elsewhere, "remote.txt", "one"),
        place.commit(&elsewhere, "remote.txt", "two"),
    ];
    place.git(&elsewhere, &["push", "-q", "origin", "main"]);
    let commits = place.count(&shop, "--all");
    // Below every tip: v1 is on main~3.
    let old = place.git(&shop, &["rev-parse", "main~4"]);
    let store = place.look(&shop);
    assert_eq!(store["can_shallow"]["way"], "bundle", "{store}");
    place.settle();

    // The owner was told the server keeps it: the cut refuses and touches nothing.
    let told = place.shallow(&shop).unwrap_err().to_string();
    assert!(
        told.starts_with("Способ изменился: в плане история оставалась на сервере"),
        "{told}"
    );
    assert_eq!(traces(&shop), [false; 4]);

    let mut progress = Vec::new();
    let mut fetch = |moment| {
        if moment == Moment::Bundled {
            place.git(&shop, &["fetch", "-q", "origin"]);
        }
    };
    let cut =
        history::shallow_with(&shop, &config, &[], Way::Bundle, &mut progress, &mut fetch).unwrap();
    let cut = serde_json::to_value(cut).unwrap();
    eprintln!("cut into the archive: {cut}");
    progress_is_json(&progress);
    let shape = pick(&cut, &["way", "commits_before"]);
    assert_eq!(shape, json!(["bundle", commits]));
    let id = cut["snapshots"][0].as_str().unwrap();
    assert_eq!(place.git(&shop, &["rev-parse", "HEAD"]), detached);
    assert_eq!(place.count(&shop, "HEAD"), 1);
    assert!(!place.exists(&shop, &old));
    // The fetched commits arrived after the bundle: they sit above the boundary and stay.
    assert_eq!(place.git(&shop, &["rev-parse", "origin/main"]), fetched[1]);
    assert_eq!(place.count(&shop, "origin/main"), 3);
    assert_eq!(traces(&shop), [true, true, false, false]);
    place.git(&shop, &["fsck", "--no-progress"]);
    let refs = place.git(&shop, &["show-ref", "--head"]);

    // On the archive page the snapshot is the project's, with its label, marked as a history.
    let rows = serde_json::to_value(vault::snapshots(&config, Some("shop")).unwrap()).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    let row = pick(&rows[0], &["id", "kind", "project", "label"]);
    assert_eq!(row, json!([id, "history", "shop", LABEL]));
    assert!(
        rows[0]["tags"]
            .as_array()
            .unwrap()
            .contains(&json!("history"))
    );
    let proof = serde_json::to_value(vault::prove(&config, &[id]).unwrap()).unwrap();
    let proven = pick(&proof[0], &["checked", "errors"]);
    assert_eq!(proven, json!(["snapshot", 0]));

    let mut progress = Vec::new();
    let restored = history::restore(&shop, &config, &mut progress).unwrap();
    progress_is_json(&progress);
    assert_eq!(restored.commits, commits + 2);
    assert!(place.exists(&shop, &old));
    assert_eq!(place.git(&shop, &["rev-parse", "HEAD"]), detached);
    assert_eq!(place.count(&shop, "HEAD"), 6);
    assert_eq!(place.git(&shop, &["show-ref", "--head"]), refs);
    assert_eq!(place.git(&shop, &["notes", "show", "HEAD~2"]), "reviewed");
    assert_eq!(place.count(&shop, "refs/original/refs/heads/main"), 4);
    assert_eq!(traces(&shop), [false; 4]);
    assert!(
        place
            .git(&shop, &["for-each-ref", "refs/qtclean-history/"])
            .is_empty()
    );
    place.git(&shop, &["fsck", "--no-progress"]);

    // Cut again, and let the note name a bundle of another repository: the history does not
    // come back, the boundary is back in place, the note stays, and the message says so.
    place.settle();
    let again = place.shallow_by(&shop, Way::Bundle).unwrap();
    let other = place.alone("other", 0);
    place.commit(&other, "other.txt", "one");
    place.commit(&other, "other.txt", "two");
    let folder = place.path("foreign");
    fs::create_dir(&folder).unwrap();
    let bundle = folder.join("history.bundle");
    place.git(&other, &["bundle", "create", "-q", text(&bundle), "--all"]);
    let foreign = vault::keep_history(&config, &shop, &folder, &mut io::sink()).unwrap();
    let mut note = place.note(&shop);
    note["snapshots"] = json!(foreign.ids());
    fs::write(shop.join(".git/qtclean-history.json"), note.to_string()).unwrap();
    let boundary = fs::read_to_string(shop.join(".git/shallow")).unwrap();
    let failed = place.restore(&shop).unwrap_err().to_string();
    assert!(failed.contains("осталось обрезанным"), "{failed}");
    assert_eq!(
        fs::read_to_string(shop.join(".git/shallow")).unwrap(),
        boundary
    );
    assert_eq!(place.note(&shop), note);
    assert_eq!(traces(&shop), [true, true, false, false]);
    assert!(
        place
            .git(&shop, &["for-each-ref", "refs/qtclean-history/"])
            .is_empty()
    );
    assert_eq!(place.count(&shop, "HEAD"), 1);

    // With the right bundle the history comes back, and a boundary that a later shallow fetch
    // drew stays where it is.
    note["snapshots"] = json!(again.snapshots);
    fs::write(shop.join(".git/qtclean-history.json"), note.to_string()).unwrap();
    let url = format!("file://{}", text(&other));
    place.git(
        &shop,
        &[
            "fetch",
            "-q",
            "--depth",
            "1",
            &url,
            "main:refs/heads/foreign",
        ],
    );
    let foreign = place.git(&shop, &["rev-parse", "foreign"]);
    assert_eq!(place.restore(&shop).unwrap().commits, commits + 3);
    let left = fs::read_to_string(shop.join(".git/shallow")).unwrap();
    assert_eq!(left, format!("{foreign}\n"));
    assert_eq!(place.count(&shop, "foreign"), 1);
    assert_eq!(place.count(&shop, "HEAD"), 6);
    assert_eq!(traces(&shop), [true, false, false, false]);
    place.git(&shop, &["fsck", "--no-progress"]);

    // Forgetting the history's snapshot needs the app's own confirmation.
    let forget = |extra: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_qtclean"));
        command.args(["vault", "forget", "--snapshot", &again.snapshots[0]]);
        command.args(["--config", text(&config)]).args(extra);
        command.output().unwrap()
    };
    let denied = forget(&[]);
    assert!(!denied.status.success() && denied.stdout.is_empty());
    let why = String::from_utf8_lossy(&denied.stderr);
    let lost = "В этом снимке история Git проекта shop: без него её не вернуть.";
    assert_eq!(why.trim(), lost);
    let Err(library) = vault::forget(&config, &again.snapshots[0], false) else {
        panic!("the history's snapshot went without the flag");
    };
    assert_eq!(library.to_string(), lost);
    assert!(forget(&["--history"]).status.success());
    let rows = serde_json::to_value(vault::snapshots(&config, Some("shop")).unwrap()).unwrap();
    let ids: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert!(!ids.contains(&again.snapshots[0].as_str()), "{rows}");
}
