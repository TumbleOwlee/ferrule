//! `stage commit`: a commit on the run's branch, never on the main branch,
//! of a stage card in review, with `commit=<sha>` logged on the card.

use crate::card::entry::Entry;
use std::path::Path;

use crate::card::board::{self, CardId, State};
use crate::card::typed::Name;
use crate::git;
use crate::hook::attribution;
use crate::refusal::Refusal;
use crate::run::testproof::{self, Skipped, TestChanges, TestCheck};
use crate::run::{Error, gauntlet};
use crate::store::Board;

/// What `commit` is asked to commit.
#[derive(Debug, Clone, Copy)]
pub struct CommitArgs<'a> {
    /// The stage card, none outside a run.
    pub card: Option<&'a str>,
    /// The commit message.
    pub message: &'a str,
    /// Paths to stage before the nothing-staged check.
    pub add: &'a [String],
}

/// Why nothing was committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitRefused {
    /// HEAD is on the main branch, named.
    Main(String),
    /// No board, or no such card.
    Card,
    /// The card is not in review: its state.
    State(State),
    /// HEAD is not the run's branch, named.
    Branch(String),
    /// A rebase is in progress in the worktree.
    Rebasing,
    /// A merge is in progress in the worktree.
    Merging,
    /// `git commit` failed.
    Git,
    /// `--add`: git cannot stage this path, the first such; nothing was staged.
    Add {
        /// The path as given.
        path: String,
    },
    /// The index equals HEAD: HEAD's short sha, and whether the worktree holds changes.
    NothingStaged {
        /// The short sha of HEAD.
        head: String,
        /// The worktree holds unstaged changes.
        dirty: bool,
    },
    /// `--adopt`: the worktree holds changes.
    Dirty,
    /// `--adopt`: the sha is not HEAD; HEAD's short sha.
    NotHead {
        /// The short sha of HEAD.
        head: String,
    },
    /// `--adopt`: HEAD has this many parents, not one.
    Merge {
        /// The number of parents.
        parents: usize,
    },
    /// `--adopt`: HEAD is already logged as `commit=` on this card of the run.
    Adopted {
        /// The card that logged it.
        card: String,
    },
    /// `--adopt`: this commit between the branch point and HEAD^ is logged on no card (short sha).
    Unlogged {
        /// The commit's short sha.
        sha: String,
    },
    /// `--adopt`: the branch point of HEAD with the base branch cannot be found.
    NoMergeBase,
    /// New tests with neither a `test-red` failure nor a `test-pins` mark on the card.
    TestUnproven {
        /// The tests' names.
        tests: Vec<String>,
    },
    /// Removed or rewritten tests no `--replaced <old>=<new>` names.
    TestUnreplaced {
        /// The tests' names.
        tests: Vec<String>,
    },
    /// `--adopt`: the message carries attribution trailers.
    Trailers,
}

impl CommitRefused {
    /// The `commit=refused` line; `card` is the stage card asked for.
    #[must_use]
    pub fn refusal(&self, card: Option<&str>) -> Refusal {
        match self {
            CommitRefused::Main(main) => Refusal::new("commit", "main")
                .field("branch", main)
                .hint(format!(
                    "commit on the run's branch, not {main}: `ferrule gate approve <slug> gate2` creates it and its worktree; with --no-run, check out another branch first"
                )),
            CommitRefused::Card => Refusal::card("commit"),
            CommitRefused::State(st) => Refusal::new("commit", "state")
                .field("state", st)
                .hint(format!(
                    "move the card to inreview first: `ferrule board move {} inreview`",
                    card.unwrap_or("<card>")
                )),
            CommitRefused::Branch(want) => Refusal::new("commit", "branch")
                .field("want", want)
                .hint(format!(
                    "check out {want}, the run's branch, and commit there"
                )),
            CommitRefused::Rebasing => Refusal::new("commit", "rebasing").hint(
                "a rebase is in progress in the worktree: resolve and GIT_EDITOR=true git rebase --continue, then ferrule run rebase <slug>; or git rebase --abort",
            ),
            CommitRefused::Merging => Refusal::new("commit", "merging").hint(
                "a merge is in progress in the worktree: resolve the conflicts, stage them, then run the same ferrule run merge <slug> again; or git merge --abort",
            ),
            CommitRefused::Git => Refusal::new("commit", "git")
                .hint("git commit failed; read the message git prints on stderr"),
            CommitRefused::Add { path } => Refusal::new("commit", "add")
                .field("path", path)
                .hint(format!(
                    "git cannot stage `{path}`: check that it exists, is inside the worktree and is not ignored"
                )),
            CommitRefused::NothingStaged { head, dirty } => {
                Refusal::new("commit", "nothing-staged")
                    .field("head", head)
                    .hint(if *dirty {
                        "the worktree holds changes that are not staged: stage them with `git add`, then commit again".to_owned()
                    } else {
                        format!(
                            "the worktree is clean: the changes may already be committed, check `git log` and report head={head} if they are"
                        )
                    })
            }
            CommitRefused::Dirty => Refusal::new("commit", "dirty").hint(format!(
                "the worktree holds changes: commit them with `ferrule stage commit {} -m <msg>` or discard them",
                card.unwrap_or("<card>")
            )),
            CommitRefused::NotHead { head } => Refusal::new("commit", "not-head")
                .field("head", head)
                .hint(format!(
                    "adopt the branch's HEAD: `--adopt {head}`; commits before it must be logged on a card first"
                )),
            CommitRefused::Merge { parents } => Refusal::new("commit", "merge")
                .field("parents", parents)
                .hint("a merge commit cannot be adopted: report the stage blocked"),
            CommitRefused::Adopted { card } => Refusal::new("commit", "adopted")
                .field("card", card)
                .hint(format!(
                    "HEAD is already logged as commit= on {card}: nothing to adopt, report the stage's status"
                )),
            CommitRefused::Unlogged { sha } => Refusal::new("commit", "unlogged")
                .field("sha", sha)
                .hint(format!(
                    "commit {sha} before HEAD is logged on no card of the run: report the stage blocked"
                )),
            CommitRefused::NoMergeBase => Refusal::new("commit", "no-merge-base").hint(
                "the branch point of HEAD with the main branch cannot be found: report the stage blocked",
            ),
            CommitRefused::TestUnproven { tests } => Refusal::new("commit", "test-unproven")
                .field("tests", tests.join(","))
                .hint(format!(
                    "record each test's failure with `ferrule stage red {card} <test>` (a mutation proof: add `--mutation <text>`) or mark it with `ferrule stage pins {card} <test> -- <what it pins>`",
                    card = card.unwrap_or("<card>")
                )),
            CommitRefused::TestUnreplaced { tests } => Refusal::new("commit", "test-unreplaced")
                .field("tests", tests.join(","))
                .hint(
                    "name each replacement with `--replaced <old>=<new>`; a rewritten test may name itself and then needs a proof",
                ),
            CommitRefused::Trailers => Refusal::new("commit", "trailers").hint(
                "the message carries attribution trailers: amend it with `git commit --amend` if it is not pushed, then adopt again",
            ),
        }
    }
}

/// A commit made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Committed {
    /// Its short sha.
    pub sha: String,
    /// The card `commit=` was logged on, or why it could not be.
    pub logged: Option<Result<String, String>>,
}

/// Commits the staged changes in `here` with `message` (attribution
/// lines stripped). With `card`, the card must be a stage in review on a
/// board and HEAD the run's branch; `commit=<sha>` is then logged on it.
///
/// # Errors
/// The board could not be read, or would reject one of the commit's lines;
/// nothing is committed then.
pub fn commit(
    db: Option<&mut Board>,
    here: &Path,
    main: &str,
    args: CommitArgs<'_>,
    tests: TestCheck<'_>,
    now: &str,
) -> Result<Result<Committed, CommitRefused>, Error> {
    let CommitArgs { card, message, add } = args;
    let branch = git::branch(here);
    if branch.as_deref() == Some(main) {
        return Ok(Err(CommitRefused::Main(main.to_owned())));
    }
    let mut on = None;
    if let Some(id) = card {
        match underway(here) {
            Some(git::Underway::Rebase) => return Ok(Err(CommitRefused::Rebasing)),
            Some(git::Underway::Merge) => return Ok(Err(CommitRefused::Merging)),
            None => {}
        }
        match stage_checks(db, id, branch.as_deref(), false)? {
            Ok(pair) => on = Some(pair),
            Err(r) => return Ok(Err(r)),
        }
    }
    if let Err(r) = stage_paths(here, add) {
        return Ok(Err(r));
    }
    if git::ok(here, &["diff", "--cached", "--quiet"]) && git::commit(here, "MERGE_HEAD").is_none()
    {
        let head = git::short(here, "HEAD").unwrap_or_default();
        let dirty = git::toplevel(here).is_none_or(|top| gauntlet::dirty(&top));
        return Ok(Err(CommitRefused::NothingStaged { head, dirty }));
    }
    let mut notes = Notes::default();
    if let Some((db, id)) = on.as_mut() {
        let diff = ["diff", "--cached", "--no-renames", "-U1000000"];
        match check_tests(db, here, id, tests, &diff)? {
            Ok(skipped) => notes.skipped = skipped,
            Err(r) => return Ok(Err(r)),
        }
        let staged = git::out(
            here,
            &["diff", "--cached", "--name-only", "--no-renames", "-z"],
        )
        .unwrap_or_default();
        notes.outside = outside_of(db, id, &staged)?;
    }
    let text = attribution::strip(message).unwrap_or_else(|| message.to_owned());
    if let Some((db, id)) = on.as_ref() {
        // The new head is not known yet: the old one stands in for it.
        let head = git::short(here, "HEAD").unwrap_or_else(|| "0000000".to_owned());
        let lines = entries(&head, tests.replaced, &notes);
        db.read(|r| lines.iter().try_for_each(|e| r.check(id, e, now)))?;
    }
    let dir = here.to_string_lossy();
    let args = ["-C", &dir, "commit", "-q", "-F", "-"];
    if crate::remote::run("git", &args, Some(&format!("{text}\n")), Path::new("")).is_err() {
        return Ok(Err(CommitRefused::Git));
    }
    let sha = git::short(here, "HEAD").unwrap_or_default();
    let logged = on.map(|(db, id)| log_commit(db, id, &sha, tests.replaced, &notes, now));
    Ok(Ok(Committed { sha, logged }))
}

/// Stages `add`: every path is dry-run first, so a path git cannot stage
/// refuses before anything is staged. A later refusal leaves them staged.
fn stage_paths(here: &Path, add: &[String]) -> Result<(), CommitRefused> {
    for p in add {
        if !git::ok(here, &["add", "--dry-run", "--", p]) {
            return Err(CommitRefused::Add { path: p.clone() });
        }
    }
    if let Some(first) = add.first() {
        let mut args = vec!["add", "--"];
        args.extend(add.iter().map(String::as_str));
        git::run(here, &args).map_err(|_| CommitRefused::Add {
            path: first.clone(),
        })?;
    }
    Ok(())
}

/// What a commit notes on the card besides `commit=`.
#[derive(Default)]
struct Notes {
    /// Touched paths outside the card's `files` list.
    outside: Vec<String>,
    /// Why the test checks were skipped for some or all tests.
    skipped: Option<Skipped>,
}

/// The test check over the diff `diff` selects, limited to the files each
/// test command declares. `Ok(Some(skipped))` when no command is configured
/// or some command declares no test detection.
fn check_tests(
    db: &Board,
    here: &Path,
    card: &str,
    tests: TestCheck<'_>,
    diff: &[&str],
) -> rusqlite::Result<Result<Option<Skipped>, CommitRefused>> {
    if tests.commands.is_empty() {
        return Ok(Ok(Some(Skipped::NoCommand)));
    }
    let mut changes = TestChanges::default();
    let mut blind = Vec::new();
    let mut blind_any = false;
    for command in tests.commands.iter() {
        let Some(detect) = &command.detect else {
            blind_any = true;
            blind.extend(command.prefix().map(str::to_owned));
            continue;
        };
        let specs = detect.pathspecs();
        let mut args = diff.to_vec();
        args.push("--");
        args.extend(specs.iter().map(String::as_str));
        let text = git::out(here, &args).unwrap_or_default();
        let found = detect.changes(&text, command.prefix());
        changes.added.extend(found.added);
        changes.removed.extend(found.removed);
        changes.rewritten.extend(found.rewritten);
    }
    let skipped = blind_any.then_some(Skipped::NoDetection(blind));
    Ok(db
        .read(|r| testproof::check(r, card, &changes, tests.replaced))?
        .map(|()| skipped))
}

/// The paths of the NUL-separated `touched` outside the card's `files` list;
/// none when the card has no `files` field.
fn outside_of(db: &Board, card: &str, touched: &str) -> rusqlite::Result<Vec<String>> {
    let id = board::CardId::parse(card);
    let Some(n) = id.stage.and_then(|s| s.parse().ok()) else {
        return Ok(Vec::new());
    };
    let Some(allowed) = db.read(|r| r.stage(id.run, n))?.and_then(|s| s.files) else {
        return Ok(Vec::new());
    };
    Ok(touched
        .split('\0')
        .filter(|p| !p.is_empty() && !allowed.iter().any(|f| f == p))
        .map(str::to_owned)
        .collect())
}

/// What is stopped in the checkout `here` belongs to.
fn underway(here: &Path) -> Option<git::Underway> {
    let top = git::toplevel(here);
    git::underway(top.as_deref().unwrap_or(here))
}

fn log_commit(
    db: &mut Board,
    id: &str,
    sha: &str,
    replaced: &[(String, String)],
    notes: &Notes,
    now: &str,
) -> Result<String, String> {
    let entries = entries(sha, replaced, notes);
    let (first, rest) = entries.split_at(1);
    // Two writes: a refused note keeps the commit logged.
    for batch in [first, rest] {
        db.write(|w| batch.iter().try_for_each(|e| w.record(id, e, now)))
            .map_err(|e: board::WriteError| e.cause.to_string())?;
    }
    Ok(id.to_owned())
}

/// The commit's line, then one `test-replaced` per pair, one
/// `files-outside=` per outside path and `test-checks=skipped` when the test
/// checks were skipped.
fn entries(sha: &str, replaced: &[(String, String)], notes: &Notes) -> Vec<Entry> {
    let mut out = vec![Entry::Commit {
        sha: sha.to_owned(),
    }];
    out.extend(replaced.iter().map(|(old, new)| Entry::TestReplaced {
        old: old.clone(),
        new: new.clone(),
    }));
    out.extend(
        notes
            .outside
            .iter()
            .map(|path| Entry::FilesOutside { path: path.clone() }),
    );
    out.extend(notes.skipped.clone().map(Entry::TestChecksSkipped));
    out
}

/// The card and its state and, when asked or when the run names one, its branch.
fn stage_checks<'a>(
    db: Option<&'a mut Board>,
    card: &'a str,
    branch: Option<&str>,
    need_branch: bool,
) -> rusqlite::Result<Result<(&'a mut Board, &'a str), CommitRefused>> {
    let Some(db) = db else {
        return Ok(Err(CommitRefused::Card));
    };
    let run = CardId::parse(card).run;
    let (state, want) =
        db.read(|r| Ok::<_, rusqlite::Error>((r.state(card)?, r.field(run, "branch")?)))?;
    match state {
        None => return Ok(Err(CommitRefused::Card)),
        Some(State::InReview) => {}
        Some(other) => return Ok(Err(CommitRefused::State(other))),
    }
    match want.filter(|b| !b.is_empty()) {
        Some(want) if branch != Some(want.as_str()) => {
            return Ok(Err(CommitRefused::Branch(want)));
        }
        None if need_branch => return Ok(Err(CommitRefused::Branch(String::new()))),
        _ => {}
    }
    Ok(Ok((db, card)))
}

/// Logs `sha`, HEAD of the run's branch committed outside ferrule, as
/// `card`'s `commit=` after the `--adopt` checks; creates no commit.
///
/// # Errors
/// The board could not be read or rejects one of the lines; none is logged
/// then.
pub fn adopt(
    db: Option<&mut Board>,
    here: &Path,
    main: &str,
    card: &str,
    sha: &str,
    tests: TestCheck<'_>,
    now: &str,
) -> Result<Result<Committed, CommitRefused>, Error> {
    let branch = git::branch(here);
    if branch.as_deref() == Some(main) {
        return Ok(Err(CommitRefused::Main(main.to_owned())));
    }
    match underway(here) {
        Some(git::Underway::Rebase) => return Ok(Err(CommitRefused::Rebasing)),
        Some(git::Underway::Merge) => return Ok(Err(CommitRefused::Merging)),
        None => {}
    }
    let (db, id) = match stage_checks(db, card, branch.as_deref(), true)? {
        Ok(pair) => pair,
        Err(r) => return Ok(Err(r)),
    };
    if git::toplevel(here).is_none_or(|top| gauntlet::dirty(&top)) {
        return Ok(Err(CommitRefused::Dirty));
    }
    let head = git::commit(here, "HEAD").unwrap_or_default();
    let short = git::short(here, "HEAD").unwrap_or_default();
    if git::commit(here, sha).is_none_or(|full| full != head) {
        return Ok(Err(CommitRefused::NotHead { head: short }));
    }
    let parents = git::out(here, &["rev-list", "--parents", "-n1", "HEAD"])
        .map_or(0, |l| l.split_whitespace().count().saturating_sub(1));
    if parents != 1 {
        return Ok(Err(CommitRefused::Merge { parents }));
    }
    let run = CardId::parse(id).run;
    let events = db.read(|r| r.run_events(run, &[Name::Commit]))?;
    let mut logged = Vec::new();
    for e in &events {
        if let Some(full) = e.value.as_deref().and_then(|v| git::commit(here, v)) {
            if full == head {
                return Ok(Err(CommitRefused::Adopted {
                    card: e.card.clone(),
                }));
            }
            logged.push(full);
        }
    }
    let range = git::merge_base(here, "HEAD", main).map(|base| format!("{base}..HEAD^"));
    let earlier = range.and_then(|r| git::out(here, &["rev-list", "--reverse", &r]));
    let Some(earlier) = earlier else {
        return Ok(Err(CommitRefused::NoMergeBase));
    };
    if let Some(first) = earlier
        .split_whitespace()
        .find(|c| !logged.iter().any(|l| l == c))
    {
        let sha = git::short(here, first).unwrap_or_default();
        return Ok(Err(CommitRefused::Unlogged { sha }));
    }
    let mut notes = Notes::default();
    match check_tests(
        db,
        here,
        id,
        tests,
        &["diff", "HEAD^", "HEAD", "--no-renames", "-U1000000"],
    )? {
        Ok(skipped) => notes.skipped = skipped,
        Err(r) => return Ok(Err(r)),
    }
    let touched = git::out(
        here,
        &[
            "diff-tree",
            "-r",
            "--no-commit-id",
            "--name-only",
            "--no-renames",
            "-z",
            "HEAD",
        ],
    )
    .unwrap_or_default();
    notes.outside = outside_of(db, id, &touched)?;
    let message = git::out(here, &["log", "-1", "--format=%B", "HEAD"]).unwrap_or_default();
    if attribution::strip(&message).is_some() {
        return Ok(Err(CommitRefused::Trailers));
    }
    let lines = entries(&short, tests.replaced, &notes);
    db.write(|w| lines.iter().try_for_each(|e| w.record(id, e, now)))?;
    let logged = Some(Ok(id.to_owned()));
    Ok(Ok(Committed { sha: short, logged }))
}
