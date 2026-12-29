//! The end of a run: its metrics line, the clean-up that removes its
//! worktree and moves its cards and artifacts into a compressed archive,
//! and the export that writes an archive back out as files.

use crate::artifacts::at;
use crate::card::board::{self, Cause, Event, WriteError};
use crate::card::entry::Entry;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use rusqlite::{OptionalExtension, params};

use crate::card::typed::Typed;
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::remote::{IssueTracker, ItemRef, refs};
use crate::run::check::{self, Logged};
use crate::run::record::RunKind;
use crate::store::{Board, Reader, Writer};

/// Why a run's metrics are refused: its CI is not known green.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiRefusal {
    /// No CI result is logged.
    NoCi,
    /// The last CI result is not green.
    CiRed,
}

impl CiRefusal {
    /// The word after `reason=`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            CiRefusal::NoCi => "no-ci",
            CiRefusal::CiRed => "ci-red",
        }
    }

    /// The `<verb>=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(self, verb: &'static str, slug: &str) -> Refusal {
        let r = Refusal::new(verb, self.as_str());
        match self {
            CiRefusal::NoCi => r.hint(format!(
                "record CI first: ferrule ci wait {slug}; on the user's word only: \
                 ferrule board log {slug} ci-waived -- <why>"
            )),
            CiRefusal::CiRed => r.hint(format!(
                "fix CI and rerun `ferrule ci wait {slug}`; on the user's word only: \
                 ferrule board log {slug} ci-waived -- <why>"
            )),
        }
    }
}

/// Why a clean-up refused before it changed anything.
#[derive(Debug)]
pub enum CleanupRefusal {
    /// The worktree is on no branch.
    DetachedHead,
    /// The worktree has changes.
    UncommittedChanges,
    /// The branch was never pushed.
    NoUpstream,
    /// The branch has commits its upstream lacks.
    UnpushedCommits,
    /// The run opened no PR and its issue is still open.
    IssueOpen(ItemRef),
    /// The run opened no PR and its issue's state could not be read.
    IssueUnreadable {
        /// The issue.
        issue: ItemRef,
        /// Why it could not be read.
        error: String,
    },
    /// `git worktree remove` failed.
    WorktreeRemoveFailed(git::GitError),
    /// `git branch -D` failed.
    BranchDeleteFailed(git::GitError),
}

impl CleanupRefusal {
    /// The reason word.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            CleanupRefusal::DetachedHead => "detached-head",
            CleanupRefusal::UncommittedChanges => "uncommitted-changes",
            CleanupRefusal::NoUpstream => "no-upstream",
            CleanupRefusal::UnpushedCommits => "unpushed-commits",
            CleanupRefusal::IssueOpen(_) => "issue-open",
            CleanupRefusal::IssueUnreadable { .. } => "issue-unreadable",
            CleanupRefusal::WorktreeRemoveFailed(_) => "worktree-remove-failed",
            CleanupRefusal::BranchDeleteFailed(_) => "branch-delete-failed",
        }
    }

    /// The `cleanup=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, slug: &str) -> Refusal {
        let r = Refusal::new("cleanup", self.as_str());
        match self {
            CleanupRefusal::DetachedHead => r.hint("check the run's branch out in its worktree"),
            CleanupRefusal::UncommittedChanges => {
                r.hint("commit them with `ferrule stage commit`, or ask the user, then push")
            }
            CleanupRefusal::NoUpstream | CleanupRefusal::UnpushedCommits => {
                r.hint(format!("push the branch: ferrule pr push {slug}"))
            }
            CleanupRefusal::IssueOpen(issue) => r
                .field("issue", issue.to_string())
                .hint("the issue still waits on this run: finish the run, or close the issue, then rerun"),
            CleanupRefusal::IssueUnreadable { issue, error } => {
                r.field("issue", issue.to_string()).detail(error).hint(format!(
                    "on the user's word only: ferrule board log {slug} issue-waived -- <why>"
                ))
            }
            CleanupRefusal::WorktreeRemoveFailed(e) => r.detail(&e.stderr).hint(
                "the shell guard refuses `git worktree remove`; ask the user to remove it, then rerun",
            ),
            CleanupRefusal::BranchDeleteFailed(e) => r
                .detail(&e.stderr)
                .hint("delete the branch by hand with `git branch -D`, then rerun"),
        }
    }
}

/// Why a run's end did not go through.
#[derive(Debug)]
pub enum Error {
    /// The run has no card.
    Card,
    /// CI is not known green.
    Ci(CiRefusal),
    /// A clean-up refused before it changed anything.
    Refused(CleanupRefusal),
    /// A file could not be read, written or removed.
    Io(std::io::Error),
    /// The state database failed.
    Sql(rusqlite::Error),
    /// A rejected log line and every other cause without a variant of its own.
    Board(WriteError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Card => f.write_str("the run has no card"),
            Error::Ci(r) => write!(f, "CI refused: {}", r.as_str()),
            Error::Refused(r) => write!(f, "refused: {}", r.as_str()),
            Error::Io(e) => write!(f, "{e}"),
            Error::Sql(e) => write!(f, "state database: {e}"),
            Error::Board(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Sql(e) => Some(e),
            Error::Board(e) => Some(e),
            Error::Card | Error::Ci(_) | Error::Refused(_) => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

impl From<WriteError> for Error {
    fn from(e: WriteError) -> Self {
        match e.cause {
            Cause::NoCard => Error::Card,
            Cause::Sql(s) => Error::Sql(s),
            cause @ (Cause::Exists
            | Cause::BadId
            | Cause::Field(_)
            | Cause::Rejected(_)
            | Cause::Refused { .. }) => Error::Board(WriteError {
                card: e.card,
                cause,
            }),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Lines that `pick` keeps.
fn count(events: &[Event], pick: impl Fn(Typed) -> bool) -> usize {
    events.iter().filter(|e| pick(e.typed())).count()
}

/// `stop kind=<k>` lines.
fn stops(events: &[Event], kind: &str) -> usize {
    count(
        events,
        |t| matches!(t, Typed::Stop { kind: Some(k), .. } if k == kind),
    )
}

/// The run's last `ci=` value. `waived` when a `ci-waived` line follows the
/// last `ci=` line, `-` when a `ci-waived` line exists and no `ci=` line at all.
fn ci(events: &[Event]) -> Result<String, CiRefusal> {
    let mut last = None;
    let mut waived_after = false;
    for e in events {
        match e.typed() {
            Typed::Ci(v) => {
                last = Some(v.to_owned());
                waived_after = false;
            }
            Typed::CiWaived => waived_after = true,
            _ => {}
        }
    }
    match last {
        None if waived_after => Ok("-".to_owned()),
        None => Err(CiRefusal::NoCi),
        Some(_) if waived_after => Ok("waived".to_owned()),
        Some(v) if v == "0" => Ok(v),
        Some(_) => Err(CiRefusal::CiRed),
    }
}

/// Whether a run's metrics line needs a known-green CI result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiCheck {
    /// The run's CI must be known green.
    Required,
    /// The run needs no CI result. Its line records `ci=-`.
    Exempt,
}

/// The run's metrics line, recorded (replacing a line for the same run and
/// start) unless its CI is not known green.
pub fn metrics(w: &Writer<'_>, slug: &str, now: &str) -> Result<String, Error> {
    record(w, slug, now, CiCheck::Required)
}

/// The run's metrics line as [`metrics`] records it. With `check` exempt the
/// CI value is `-` and no CI result is needed.
pub fn record(w: &Writer<'_>, slug: &str, now: &str, check: CiCheck) -> Result<String, Error> {
    if w.state(slug)?.is_none() {
        return Err(Error::Card);
    }
    let parent = w.events(slug, &[])?;
    let stages = w.stages(slug)?;
    let mut stage_events = Vec::new();
    for card in &stages {
        stage_events.extend(w.events(&card.id, &[])?);
    }
    let start = parent
        .iter()
        .chain(&stage_events)
        .map(|e| e.at.as_str())
        .filter(|at| board::valid_stamp(at))
        .min()
        .unwrap_or("-")
        .to_owned();
    let first_red = stage_events
        .iter()
        .filter(|e| board::valid_stamp(&e.at) && matches!(e.typed(), Typed::TestRed { .. }))
        .map(|e| e.at.as_str())
        .min()
        .unwrap_or("-");
    let epic = w.field(slug, "kind")?.as_deref() == Some("epic");
    let kind = w.field(slug, "kind")?.unwrap_or_else(|| "plain".to_owned());
    let ci = if epic || check == CiCheck::Exempt {
        "-".to_owned()
    } else {
        ci(&parent).map_err(Error::Ci)?
    };
    let overturned: u64 = parent
        .iter()
        .filter_map(|e| match e.typed() {
            Typed::Overturned { count } => count,
            _ => None,
        })
        .sum();
    let design = |c: check::Check| {
        let mut sum = (0u64, 0u64, 0u64, 0u64);
        for e in &parent {
            if let Typed::DesignCheck {
                scope: Some(s),
                findings,
                changed,
                fixed,
            } = e.typed()
                && check::Check::parse(s) == Some(c)
            {
                sum.0 += 1;
                sum.1 += findings.unwrap_or(0);
                sum.2 += changed.unwrap_or(0);
                sum.3 += fixed.unwrap_or(0);
            }
        }
        format!("{}/{}/{}/{}", sum.0, sum.1, sum.2, sum.3)
    };
    let comprehension = design(check::Check::Comprehension);
    let zoom_out = design(check::Check::ZoomOut);
    let reads = count(&stage_events, |t| {
        matches!(t, Typed::Read { path: Some(_) })
    });
    let reviews = reviews(&parent);
    let time = phase_times(&parent, &stage_events, &start);
    let metrics_line = format!(
        "{slug} start={start} end={now} first-red={first_red} stages={} stops={} question={} approval={} stage={} blocked={} replans={} overturned={overturned} reads={reads} comprehension={comprehension} zoom-out={zoom_out} kind={kind} reviews={reviews} time={time} ci={ci}",
        stages.len(),
        count(&parent, |t| matches!(t, Typed::Stop { kind: Some(_), .. })),
        stops(&parent, "question"),
        stops(&parent, "approval"),
        stops(&parent, "stage"),
        stops(&parent, "blocked"),
        count(&parent, |t| matches!(t, Typed::Replan { from: Some(_) })),
    );
    w.conn().execute(
        "INSERT INTO metrics (run, start, line) VALUES (?1, ?2, ?3)
         ON CONFLICT (run, start) DO UPDATE SET line = excluded.line",
        params![slug, start, metrics_line],
    )?;
    Ok(metrics_line)
}

/// `plan:<a>,stage:<b>,batch:<c>,branch:<d>`: the plan-review lines and the
/// `review=` lines by scope, anything but stage or batch counting as branch.
fn reviews(parent: &[Event]) -> String {
    let (mut plan, mut stage, mut batch, mut branch) = (0, 0, 0, 0);
    for e in parent {
        match e.typed() {
            Typed::PlanReview(_) => plan += 1,
            Typed::Review { scope, .. } => match scope {
                Some("stage") => stage += 1,
                Some("batch") => batch += 1,
                _ => branch += 1,
            },
            _ => {}
        }
    }
    format!("plan:{plan},stage:{stage},batch:{batch},branch:{branch}")
}

/// `brief:<m>,arch:<m>,plan:<m>,stages:<m>,branch:<m>,pr:<m>`: whole minutes
/// each phase took, from the end of the previous present phase (the run's
/// `start` for the first) to its own end, never below 0. `-` for a phase
/// with no end.
fn phase_times(parent: &[Event], stage_events: &[Event], start: &str) -> String {
    let minutes = |e: &Event| board::stamp_minutes(&e.at);
    let earliest = |es: Vec<&Event>| es.into_iter().filter_map(minutes).min();
    let latest = |es: Vec<&Event>| es.into_iter().filter_map(minutes).max();
    let approved = |gates: &[&str]| {
        parent
            .iter()
            .filter(|e| matches!(e.typed(), Typed::Approved(g) if gates.contains(&g)))
            .collect::<Vec<_>>()
    };
    let spawned: Vec<&Event> = parent
        .iter()
        .filter(|e| e.name == "spawn" && matches!(e.arg("agent"), Some("architect" | "planner")))
        .collect();
    let brief = earliest(approved(&["gate1"]).into_iter().chain(spawned).collect());
    let arch = earliest(approved(&["arch", "epic"]));
    let plan = earliest(approved(&["gate2"]));
    let stages = latest(
        stage_events
            .iter()
            .filter(|e| matches!(e.typed(), Typed::Commit { .. }))
            .collect(),
    );
    let branch = latest(
        parent
            .iter()
            .filter(|e| {
                !matches!(e.arg("scope"), Some("stage" | "batch"))
                    && matches!(e.typed(), Typed::Review { result, .. } if result.settles())
            })
            .collect(),
    );
    let pr = latest(
        parent
            .iter()
            .filter(|e| matches!(e.typed(), Typed::Ci(_)))
            .collect(),
    );
    let mut prev = board::stamp_minutes(start);
    let mut out = Vec::new();
    for (name, end) in [
        ("brief", brief),
        ("arch", arch),
        ("plan", plan),
        ("stages", stages),
        ("branch", branch),
        ("pr", pr),
    ] {
        match (end, prev) {
            (Some(end), Some(from)) => {
                out.push(format!("{name}:{}", (end - from).max(0)));
                prev = Some(end);
            }
            (Some(end), None) => {
                out.push(format!("{name}:0"));
                prev = Some(end);
            }
            (None, _) => out.push(format!("{name}:-")),
        }
    }
    out.join(",")
}

/// Every metrics line recorded, oldest run first.
pub fn metrics_log(r: &Reader<'_>) -> rusqlite::Result<Vec<String>> {
    let conn = r.conn();
    let mut st = conn.prepare("SELECT line FROM metrics ORDER BY start, run")?;
    st.query_map([], |r| r.get(0))?.collect()
}

fn compress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(data)?;
    z.finish()
}

fn decompress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    ZlibDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

/// Every file below `dir` as `(path relative to dir, contents)`. Symbolic
/// links are skipped, never followed: a link to an ancestor would loop and
/// one to a file outside the run would archive it.
fn files_below(dir: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                pending.push(path);
            } else {
                let rel = path
                    .strip_prefix(dir)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, std::fs::read(&path)?));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The worktree's checks: nothing uncommitted, nothing unpushed. Returns its
/// branch.
fn worktree_clean(wt: &Path) -> Result<String, CleanupRefusal> {
    let branch = git::branch(wt).ok_or(CleanupRefusal::DetachedHead)?;
    if !git::out(wt, &["status", "--porcelain"]).is_some_and(|s| s.is_empty()) {
        return Err(CleanupRefusal::UncommittedChanges);
    }
    if git::commit(wt, "@{upstream}").is_none() {
        return Err(CleanupRefusal::NoUpstream);
    }
    if git::out(wt, &["rev-list", "--count", "@{upstream}..HEAD"]).as_deref() != Some("0") {
        return Err(CleanupRefusal::UnpushedCommits);
    }
    Ok(branch)
}

/// What a clean-up did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    /// The archive written, `None` when there was nothing to archive.
    pub archive: Option<i64>,
    /// An earlier clean-up had archived the run and only its git and file
    /// steps were left, which this one finished.
    pub resumed: bool,
    /// The issue the run references, when it has one.
    pub issue: Option<ItemRef>,
}

/// The issue a run references: the one it filed, else the one it was
/// started with.
pub(crate) fn issue_ref(r: &Reader<'_>, slug: &str) -> rusqlite::Result<Option<ItemRef>> {
    for key in ["issue", "named-issue"] {
        let field = r.field(slug, key)?;
        if let Some(i) = refs(field.as_deref()).into_iter().next() {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// What the board alone says of the run's CI result. `None` when the state
/// of its issue decides.
fn settled(r: &Reader<'_>, layout: &Layout, slug: &str) -> Result<Option<CiCheck>, Error> {
    if matches!(
        r.run(layout, slug).kind()?,
        RunKind::Epic | RunKind::Request
    ) {
        return Ok(Some(CiCheck::Exempt));
    }
    if r.field(slug, "pr")?.is_some_and(|p| !p.is_empty()) {
        return Ok(Some(CiCheck::Required));
    }
    let waived = r
        .events(slug, &[])?
        .iter()
        .any(|e| e.typed() == Typed::IssueWaived);
    Ok(waived.then_some(CiCheck::Exempt))
}

/// Whether the run's CI result is needed: not for an epic, a request run, a
/// run without a PR and without an open issue, or one whose issue the user
/// waived. Refuses a run without a PR whose issue is open or unreadable.
fn ci_check(
    db: &Board,
    layout: &Layout,
    slug: &str,
    issue: Option<&ItemRef>,
    tracker: &dyn IssueTracker,
) -> Result<CiCheck, Error> {
    if let Some(check) = db.read(|r| settled(r, layout, slug))? {
        return Ok(check);
    }
    let Some(issue) = issue else {
        return Ok(CiCheck::Exempt);
    };
    match tracker.view(issue) {
        Ok(i) if i.open => Err(Error::Refused(CleanupRefusal::IssueOpen(issue.clone()))),
        Ok(_) => Ok(CiCheck::Exempt),
        Err(e) => Err(Error::Refused(CleanupRefusal::IssueUnreadable {
            issue: issue.clone(),
            error: e.to_string(),
        })),
    }
}

/// An archive whose worktree, branch or run directory is still to remove.
pub(crate) struct Pending {
    pub(crate) id: i64,
    pub(crate) worktree: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) run_dir: bool,
    pub(crate) abandoned: bool,
}

pub(crate) fn pending(r: &Reader<'_>, slug: &str) -> rusqlite::Result<Option<Pending>> {
    r.conn()
        .query_row(
            "SELECT id, pending_worktree, pending_branch, pending_run_dir, abandoned FROM archives
         WHERE run = ?1 AND (pending_worktree IS NOT NULL OR pending_branch IS NOT NULL
                             OR pending_run_dir <> 0)
         ORDER BY id DESC LIMIT 1",
            [slug],
            |r| {
                Ok(Pending {
                    id: r.get(0)?,
                    worktree: r.get(1)?,
                    branch: r.get(2)?,
                    run_dir: r.get::<_, i64>(3)? != 0,
                    abandoned: r.get::<_, i64>(4)? != 0,
                })
            },
        )
        .optional()
}

/// Runs `sql`, which clears one pending mark of archive `id`.
fn clear(w: &Writer<'_>, sql: &str, id: i64) -> rusqlite::Result<()> {
    w.conn().execute(sql, [id])?;
    Ok(())
}

/// Removes the scratch checkout and the worktree, deletes the branch and
/// removes the run directory, each only when it is still there, and clears
/// the archive's pending mark of every step done, so that a rerun finishes
/// the rest.
fn finish(db: &mut Board, layout: &Layout, slug: &str, todo: &Pending) -> Result<(), Error> {
    super::scratch::remove(layout, slug)
        .map_err(|e| Error::Refused(CleanupRefusal::WorktreeRemoveFailed(e)))?;
    if let Some(wt) = &todo.worktree {
        let wt = Path::new(wt);
        if wt.is_dir() {
            let mut remove = vec![OsStr::new("worktree"), OsStr::new("remove")];
            if todo.abandoned {
                remove.push(OsStr::new("--force"));
            }
            remove.push(wt.as_os_str());
            git::run(&layout.root, &remove)
                .map_err(|e| Error::Refused(CleanupRefusal::WorktreeRemoveFailed(e)))?;
        }
        db.write(|w| {
            clear(
                w,
                "UPDATE archives SET pending_worktree = NULL WHERE id = ?1",
                todo.id,
            )
        })?;
    }
    if let Some(branch) = &todo.branch {
        let _ = git::ok(&layout.root, &["worktree", "prune"]);
        let exists = git::ok(
            &layout.root,
            &[
                "rev-parse",
                "-q",
                "--verify",
                &format!("refs/heads/{branch}"),
            ],
        );
        if exists {
            git::run(&layout.root, &["branch", "-D", branch])
                .map_err(|e| Error::Refused(CleanupRefusal::BranchDeleteFailed(e)))?;
        }
        db.write(|w| {
            clear(
                w,
                "UPDATE archives SET pending_branch = NULL WHERE id = ?1",
                todo.id,
            )
        })?;
    }
    if todo.run_dir {
        let run_dir = layout.run_dir(slug);
        if run_dir.is_dir() {
            std::fs::remove_dir_all(&run_dir)?;
        }
        db.write(|w| {
            clear(
                w,
                "UPDATE archives SET pending_run_dir = 0 WHERE id = ?1",
                todo.id,
            )
        })?;
    }
    Ok(())
}

/// Cleans up a finished run: refuses while the worktree holds work its PR
/// would not carry, or the run's CI is not green. A request run, an epic and
/// a run without a PR whose issue is not open need no CI result, and a run
/// without a PR refuses while its issue is open or cannot be read, unless
/// an `issue-waived` line is logged. Else, in one transaction,
/// records the metrics and archives and deletes the cards and artifacts,
/// marking the worktree, the local branch and the run directory as still to
/// remove, and then removes them. A rerun after a failure there finishes
/// only what the archive still marks. Returns what was done.
pub fn cleanup(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    now: &str,
    tracker: &dyn IssueTracker,
) -> Result<Cleaned, Error> {
    if let Some(id) = resume(db, layout, slug)? {
        return Ok(Cleaned {
            archive: Some(id),
            resumed: true,
            issue: None,
        });
    }
    let wt = db.read(|r| r.run(layout, slug).worktree())?;
    let branch = if wt.is_dir() {
        Some(worktree_clean(&wt).map_err(Error::Refused)?)
    } else {
        None
    };
    let issue = db.read(|r| issue_ref(r, slug))?;
    let check = ci_check(db, layout, slug, issue.as_ref(), tracker)?;
    let worktree = branch.as_ref().map(|_| wt.to_string_lossy().into_owned());
    let archive = seal(
        db,
        layout,
        slug,
        now,
        Seal {
            worktree,
            branch,
            check,
            abandoned: false,
            checks: vec![],
        },
    )?;
    Ok(Cleaned {
        archive,
        resumed: false,
        issue,
    })
}

/// Finishes the latest archive's pending steps. Its id when one was pending.
pub(crate) fn resume(db: &mut Board, layout: &Layout, slug: &str) -> Result<Option<i64>, Error> {
    let Some(todo) = db.read(|r| pending(r, slug))? else {
        return Ok(None);
    };
    finish(db, layout, slug, &todo)?;
    Ok(Some(todo.id))
}

/// The latest archive of `slug` when it is abandoned.
pub(crate) fn last_abandoned(r: &Reader<'_>, slug: &str) -> rusqlite::Result<Option<i64>> {
    let row: Option<(i64, i64)> = r
        .conn()
        .query_row(
            "SELECT id, abandoned FROM archives WHERE run = ?1 ORDER BY id DESC LIMIT 1",
            [slug],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(id, abandoned)| (abandoned != 0).then_some(id)))
}

/// The issue the run referenced, read off archive `id`'s card file.
pub(crate) fn archived_issue(
    r: &Reader<'_>,
    id: i64,
    slug: &str,
) -> Result<Option<ItemRef>, Error> {
    let data: Option<Vec<u8>> = r
        .conn()
        .query_row(
            "SELECT data FROM archive_files WHERE archive = ?1 AND path = ?2",
            params![id, format!("cards/{slug}.md")],
            |r| r.get(0),
        )
        .optional()?;
    let Some(data) = data else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(&decompress(&data)?).into_owned();
    let card = board::parse_card(&text);
    for key in ["issue", "named-issue"] {
        let field = card
            .fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str());
        if let Some(i) = refs(field).into_iter().next() {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// One archive of a run, with the cards its card files held.
pub(crate) struct ArchivedRun {
    pub run: String,
    pub at: String,
    pub abandoned: bool,
    /// `(card id, parsed card file)`: the run card first when archived, then
    /// stage cards in stage order.
    pub cards: Vec<(String, board::CardFile)>,
}

/// Archives of `run` (every run when `None`), oldest first.
pub(crate) fn archived_runs(r: &Reader<'_>, run: Option<&str>) -> Result<Vec<ArchivedRun>, Error> {
    let conn = r.conn();
    let rows: Vec<(i64, String, String, bool)> = {
        let mut st = conn.prepare(
            "SELECT id, run, archived_at, abandoned FROM archives
             WHERE (?1 IS NULL OR run = ?1) ORDER BY id",
        )?;
        st.query_map([run], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for (id, run, at, abandoned) in rows {
        let files: Vec<(String, Vec<u8>)> = {
            let mut st = conn.prepare(
                "SELECT path, data FROM archive_files WHERE archive = ?1 AND path LIKE 'cards/%'",
            )?;
            st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut cards: Vec<(Option<u32>, String, board::CardFile)> = Vec::new();
        for (path, data) in files {
            let card = path
                .strip_prefix("cards/")
                .and_then(|p| p.strip_suffix(".md"))
                .unwrap_or(&path);
            let parsed = board::CardId::parse(card);
            if parsed.run != run {
                continue;
            }
            let n = parsed.stage.and_then(|s| s.parse::<u32>().ok());
            let text = String::from_utf8_lossy(&decompress(&data)?).into_owned();
            cards.push((n, card.to_owned(), board::parse_card(&text)));
        }
        cards.sort_by_key(|(n, _, _)| n.map_or(0, |n| n + 1));
        out.push(ArchivedRun {
            run,
            at,
            abandoned,
            cards: cards.into_iter().map(|(_, id, f)| (id, f)).collect(),
        });
    }
    Ok(out)
}

/// What `seal` archives besides the cards and run files.
pub(crate) struct Seal {
    pub worktree: Option<String>,
    pub branch: Option<String>,
    pub check: CiCheck,
    /// Logs `abandoned` in the transaction and sets `archives.abandoned`.
    pub abandoned: bool,
    /// `design-check` lines logged in the transaction before `abandoned`.
    pub checks: Vec<Logged>,
}

/// One transaction: [design-check lines], [abandoned line], metrics, archive row with pending
/// marks, cards deleted. Then `finish`. `None` when nothing was archived.
pub(crate) fn seal(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    now: &str,
    s: Seal,
) -> Result<Option<i64>, Error> {
    let run_dir = layout.run_dir(slug);
    let artifacts = if run_dir.is_dir() {
        files_below(&run_dir)?
    } else {
        Vec::new()
    };
    let todo = Pending {
        id: 0,
        worktree: s.worktree,
        branch: s.branch,
        run_dir: run_dir.is_dir(),
        abandoned: s.abandoned,
    };
    let id = db.write(|w| -> Result<Option<i64>, Error> {
        let has_parent = w.state(slug)?.is_some();
        if has_parent {
            for l in &s.checks {
                w.record(slug, &Entry::DesignCheck(l.clone()), now)?;
            }
            if s.abandoned {
                w.record(slug, &Entry::Abandoned, now)?;
            }
            record(w, slug, now, s.check)?;
        }
        let mut cards: Vec<String> = Vec::new();
        if has_parent {
            cards.push(slug.to_owned());
        }
        cards.extend(w.stages(slug)?.into_iter().map(|card| card.id));
        if cards.is_empty() && !run_dir.is_dir() {
            return Ok(None);
        }
        w.conn().execute(
            "INSERT INTO archives (run, archived_at, pending_worktree, pending_branch, pending_run_dir, abandoned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![slug, now, todo.worktree, todo.branch, todo.run_dir, s.abandoned],
        )?;
        let id = w.conn().last_insert_rowid();
        let put = |path: String, data: &[u8]| -> Result<(), Error> {
            w.conn().execute(
                "INSERT INTO archive_files (archive, path, data) VALUES (?1, ?2, ?3)",
                params![id, path, compress(data)?],
            )?;
            Ok(())
        };
        for card in &cards {
            let text = w.show(card)?.unwrap_or_default();
            put(format!("cards/{card}.md"), text.as_bytes())?;
        }
        for (rel, data) in &artifacts {
            put(format!("artifacts/{rel}"), data)?;
        }
        for card in &cards {
            w.remove(card)?;
        }
        Ok(Some(id))
    })?;
    let todo = Pending {
        id: id.unwrap_or(0),
        ..todo
    };
    finish(db, layout, slug, &todo)?;
    Ok(id)
}

/// A run's archives as `(id, archived_at)`, oldest first.
pub fn archives(r: &Reader<'_>, slug: &str) -> rusqlite::Result<Vec<(i64, String)>> {
    let conn = r.conn();
    let mut st = conn.prepare("SELECT id, archived_at FROM archives WHERE run = ?1 ORDER BY id")?;
    st.query_map([slug], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Writes archive `id` of run `slug` (its latest when `None`) below `dest`.
/// Returns the archive written, `None` when the run has none.
pub fn export(
    r: &Reader<'_>,
    slug: &str,
    id: Option<i64>,
    dest: &Path,
) -> Result<Option<(i64, PathBuf)>, Error> {
    let conn = r.conn();
    let id = match id {
        Some(id) => conn
            .query_row(
                "SELECT id FROM archives WHERE id = ?1 AND run = ?2",
                params![id, slug],
                |r| r.get(0),
            )
            .optional()?,
        None => conn.query_row("SELECT max(id) FROM archives WHERE run = ?1", [slug], |r| {
            r.get::<_, Option<i64>>(0)
        })?,
    };
    let Some(id) = id else {
        return Ok(None);
    };
    let mut st =
        conn.prepare("SELECT path, data FROM archive_files WHERE archive = ?1 ORDER BY path")?;
    let files: Vec<(String, Vec<u8>)> = st
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (rel, data) in files {
        if rel.split('/').any(|c| c == ".." || c.is_empty()) {
            continue;
        }
        let path = dest.join(&rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| at(parent, e))?;
        }
        std::fs::write(&path, decompress(&data)?).map_err(|e| at(&path, e))?;
    }
    Ok(Some((id, dest.to_path_buf())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::testing as board;

    fn ev(lines: &[&str]) -> Vec<Event> {
        lines.iter().map(|b| Event::parsed(b)).collect()
    }

    /// RU-R-061, RU-R-062, RU-R-063, RU-R-064, RU-E-033 — the last `ci=` line
    /// and a newer `ci-waived` line decide the CI value; a waiver alone passes.
    #[test]
    fn ut_ci_last_value_and_newer_waiver() {
        assert_eq!(ci(&ev(&["ci=0"])), Ok("0".into()));
        assert_eq!(ci(&ev(&["ci=0", "ci=1"])), Err(CiRefusal::CiRed));
        assert_eq!(ci(&ev(&["ci=1", "ci-waived x"])), Ok("waived".into()));
        assert_eq!(ci(&ev(&["ci-waived x", "ci=1"])), Err(CiRefusal::CiRed));
        assert_eq!(ci(&ev(&["ci-waived x"])), Ok("-".into()));
        assert_eq!(ci(&ev(&[])), Err(CiRefusal::NoCi));
        assert_eq!(ci(&ev(&["ci-waived x", "ci=0"])), Ok("0".into()));
        assert_eq!(
            ci(&ev(&["ci-waived x", "ci=1", "ci-waived y"])),
            Ok("waived".into())
        );
    }

    #[test]
    fn ut_metrics_count_stops_by_key_not_position() {
        let mut s = Board::memory().unwrap();
        board::create(&mut s, "r", board::State::Open, &[], "t").unwrap();
        let at = "2026-10-04T11:50";
        board::insert_body(&mut s, "r", at, "stop gate=gate4 kind=approval");
        board::insert_body(&mut s, "r", at, "stop kind=question gate=gate2");
        board::insert_body(&mut s, "r", at, "note stop kind=blocked");
        board::log(&mut s, "r", "ci=0", &[], at).unwrap();
        let line = s.write(|w| metrics(w, "r", "2026-10-04T12:00")).unwrap();
        assert!(
            line.contains(" stops=2 question=1 approval=1 stage=0 blocked=0 "),
            "{line}"
        );
    }

    /// Pins that the metrics line prints an empty `kind` field as stored,
    /// and `plain` only when there is no field.
    #[test]
    fn ut_metrics_keep_an_empty_kind() {
        for (fields, kind) in [
            (&[("kind", "")][..], " kind= reviews="),
            (&[], " kind=plain reviews="),
        ] {
            let mut s = card(fields, &[]);
            let now = "2026-10-04T12:00";
            let line = s.write(|w| record(w, "r", now, CiCheck::Exempt)).unwrap();
            assert!(line.contains(kind), "{line}");
        }
    }

    #[test]
    fn ut_stamps() {
        assert!(board::valid_stamp("2026-10-04T11:50"));
        assert!(!board::valid_stamp("2026-10-04"));
    }

    #[test]
    fn ut_compression_round_trips() {
        let data = b"---\nid: x\n---\n".repeat(50);
        let z = compress(&data).unwrap();
        assert!(z.len() < data.len());
        assert_eq!(decompress(&z).unwrap(), data);
    }

    use crate::remote::ItemRef;
    use crate::remote::fake::FakeTracker;

    fn card(fields: &[(&str, &str)], events: &[&str]) -> Board {
        let mut s = Board::memory().unwrap();
        let f: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        board::create(&mut s, "r", board::State::Open, &f, "t").unwrap();
        for e in events {
            board::insert_body(&mut s, "r", "2026-10-04T11:50", e);
        }
        s
    }

    fn decide(s: &Board, t: &FakeTracker) -> Result<CiCheck, Error> {
        let issue = s.read(|r| issue_ref(r, "r")).unwrap();
        let layout = Layout::new(PathBuf::new());
        ci_check(s, &layout, "r", issue.as_ref(), t)
    }

    fn is_exempt(r: &Result<CiCheck, Error>) -> bool {
        matches!(r, Ok(CiCheck::Exempt))
    }

    /// RU-R-001 — a request run needs no CI check and no host call.
    #[test]
    fn ut_request_run_needs_no_ci_check() {
        let s = card(&[("kind", "request"), ("issue", "12")], &[]);
        let t = FakeTracker::default();
        t.0.borrow_mut().open.push((12, "t".into()));
        assert!(is_exempt(&decide(&s, &t)));
        assert!(t.calls().is_empty());
    }

    /// RU-R-002 — a run without a PR and without an issue needs no CI check;
    /// a PR makes it required.
    #[test]
    fn ut_run_without_pr_or_issue_is_exempt() {
        let t = FakeTracker::default();
        assert!(is_exempt(&decide(&card(&[], &[]), &t)));
        let s = card(&[("pr", "34")], &[]);
        assert!(matches!(decide(&s, &t), Ok(CiCheck::Required)));
    }

    /// Pins that an empty `pr` field makes no CI result needed.
    #[test]
    fn ut_an_empty_pr_field_needs_no_ci() {
        let t = FakeTracker::default();
        assert!(is_exempt(&decide(&card(&[("pr", "")], &[]), &t)));
    }

    /// RU-R-002, RU-R-003 — a closed issue exempts, an open one refuses; the
    /// named issue counts as the reference.
    #[test]
    fn ut_closed_issue_is_exempt_open_refuses() {
        let t = FakeTracker::default();
        assert!(is_exempt(&decide(&card(&[("issue", "12")], &[]), &t)));
        t.0.borrow_mut().open.push((12, "t".into()));
        for key in ["issue", "named-issue"] {
            let got = decide(&card(&[(key, "12")], &[]), &t);
            assert!(
                matches!(&got, Err(Error::Refused(CleanupRefusal::IssueOpen(i)))
                    if i == &ItemRef::from(12)),
                "{key}: {got:?}"
            );
        }
    }

    /// RU-R-005, RU-E-002 — an `issue-waived` line skips reading the issue,
    /// even while it is open.
    #[test]
    fn ut_issue_waiver_skips_the_issue_state() {
        let t = FakeTracker::default();
        t.0.borrow_mut().open.push((12, "t".into()));
        let s = card(&[("issue", "12")], &["issue-waived approved"]);
        assert!(is_exempt(&decide(&s, &t)));
        assert!(t.calls().is_empty());
    }

    /// RU-R-012 — an exempt record writes `ci=-`; a required one without a
    /// CI result refuses.
    #[test]
    fn ut_record_exempt_writes_ci_dash() {
        let mut s = card(&[], &[]);
        let line = s
            .write(|w| record(w, "r", "2026-10-04T12:00", CiCheck::Exempt))
            .unwrap();
        assert!(line.ends_with(" ci=-"), "{line}");
        let got = s.write(|w| record(w, "r", "2026-10-04T12:00", CiCheck::Required));
        assert!(matches!(got, Err(Error::Ci(CiRefusal::NoCi))), "{got:?}");
    }

    fn sealed(abandoned: bool, fields: &[(&str, &str)]) -> (Board, Option<i64>) {
        let mut s = card(fields, &[]);
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let spec = Seal {
            worktree: None,
            branch: None,
            check: CiCheck::Exempt,
            abandoned,
            checks: vec![],
        };
        let id = super::seal(&mut s, &layout, "r", "2026-10-04T12:00", spec).unwrap();
        (s, id)
    }

    /// BO-R-029 — a clean-up line that is rejected fails as a board write,
    /// not as a run file.
    #[test]
    fn ut_a_rejected_cleanup_line_is_a_board_error() {
        let mut s = card(&[], &[]);
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let spec = Seal {
            worktree: None,
            branch: None,
            check: CiCheck::Exempt,
            abandoned: true,
            checks: vec![],
        };
        let late = "2026-10-05T09:00".repeat(12);
        let e = super::seal(&mut s, &layout, "r", &late, spec).unwrap_err();
        assert!(matches!(e, Error::Board(_)), "{e}");
        assert!(
            e.to_string().starts_with("the log refused its own line: "),
            "{e}"
        );
    }

    /// BO-R-028 — archives list oldest first, each with its run card before
    /// its stage cards in numeric stage order; a slug filter narrows them.
    #[test]
    fn ut_archived_runs_oldest_first_with_cards_in_stage_order() {
        let mut s = Board::memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let seal_at = |s: &mut Board, slug: &str, at: &str, abandoned: bool| {
            let spec = Seal {
                worktree: None,
                branch: None,
                check: CiCheck::Exempt,
                abandoned,
                checks: vec![],
            };
            super::seal(s, &layout, slug, at, spec).unwrap();
        };
        for id in ["r.s10", "r.s2", "r"] {
            board::create(&mut s, id, board::State::Open, &[], "t").unwrap();
        }
        seal_at(&mut s, "r", "2026-10-04T12:00", true);
        board::create(&mut s, "q", board::State::Done, &[], "t").unwrap();
        seal_at(&mut s, "q", "2026-10-04T12:05", false);
        board::create(&mut s, "r", board::State::InReview, &[], "t").unwrap();
        seal_at(&mut s, "r", "2026-10-04T12:10", false);

        let all = s.read(|r| archived_runs(r, None)).unwrap();
        let heads: Vec<_> = all
            .iter()
            .map(|a| (a.run.as_str(), a.at.as_str(), a.abandoned))
            .collect();
        assert_eq!(
            heads,
            [
                ("r", "2026-10-04T12:00", true),
                ("q", "2026-10-04T12:05", false),
                ("r", "2026-10-04T12:10", false),
            ]
        );
        let ids: Vec<_> = all[0].cards.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["r", "r.s2", "r.s10"]);
        let ids: Vec<_> = all[2].cards.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["r"]);
        let only = s.read(|r| archived_runs(r, Some("r"))).unwrap();
        assert_eq!(only.len(), 2);
        assert!(
            s.read(|r| archived_runs(r, Some("none")))
                .unwrap()
                .is_empty()
        );
    }

    fn archived_card(s: &mut Board, id: i64) -> String {
        let data: Vec<u8> = s
            .raw()
            .query_row(
                "SELECT data FROM archive_files WHERE archive = ?1 AND path = 'cards/r.md'",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        String::from_utf8(decompress(&data).unwrap()).unwrap()
    }

    /// Fixture for the abandon command: an abandoned seal logs the event,
    /// marks the archive and records `ci=-`.
    #[test]
    fn ut_seal_abandoned_logs_and_marks_the_archive() {
        let (mut s, id) = sealed(true, &[]);
        let id = id.unwrap();
        let flag: i64 = s
            .raw()
            .query_row("SELECT abandoned FROM archives WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(flag, 1);
        assert!(archived_card(&mut s, id).contains("abandoned"));
        let lines = s.read(metrics_log).unwrap();
        assert!(lines[0].ends_with(" ci=-"), "{lines:?}");
        assert!(board::state(&s, "r").unwrap().is_none());
        assert_eq!(s.read(|r| last_abandoned(r, "r")).unwrap(), Some(id));
    }

    /// Fixture for cleanup: a plain seal is not abandoned.
    #[test]
    fn ut_seal_for_cleanup_is_not_abandoned() {
        let (mut s, id) = sealed(false, &[]);
        let id = id.unwrap();
        let flag: i64 = s
            .raw()
            .query_row("SELECT abandoned FROM archives WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(flag, 0);
        assert!(!archived_card(&mut s, id).contains("abandoned"));
        assert_eq!(s.read(|r| last_abandoned(r, "r")).unwrap(), None);
    }

    /// Fixture for the abandon rerun: the issue is read off the archived card.
    #[test]
    fn ut_archived_issue_reads_the_archived_card() {
        let (s, id) = sealed(true, &[("issue", "12")]);
        let got = s.read(|r| archived_issue(r, id.unwrap(), "r")).unwrap();
        assert_eq!(got, Some(ItemRef::from(12)));
    }
}
