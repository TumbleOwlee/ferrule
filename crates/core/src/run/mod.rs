//! The run commands that answer from the board and git alone: verifying a
//! reported commit, reconciling cards with git, and the stage-stop
//! decision.

pub mod abandon;
pub mod archive;
pub mod check;
pub mod ci;
pub mod commit;
pub mod diverged;
pub mod gate;
pub mod gauntlet;
pub mod handle;
pub mod ids;
pub mod inspect;
pub mod live;
pub mod merge;
pub mod next;
pub mod preflight;
pub mod push;
pub mod rebase;
pub mod rebuild;
pub mod record;
pub mod scratch;
pub mod steps;
pub mod stops;
pub mod testproof;
pub mod tier;

use crate::artifacts::Artifact;
use crate::card::board::{Cause, State, WriteError};
use crate::card::entry::Entry;
use std::ffi::OsStr;
use std::path::Path;

use crate::card::typed::Name;
use crate::config::Config;
use crate::project::Layout;
use crate::store::{Board, Reader};
use crate::{artifacts, git};

/// A run command's failure that is not an answer.
#[derive(Debug)]
pub enum Error {
    /// The run or stage has no card.
    Card,
    /// A rejected log line and every other cause without a variant of its own.
    Board(WriteError),
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Card => f.write_str("the run or stage has no card"),
            Error::Board(e) => write!(f, "{e}"),
            Error::Sql(e) => write!(f, "state database: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Card => None,
            Error::Board(e) => Some(e),
            Error::Sql(e) => Some(e),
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

/// Why a reported commit is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mismatch {
    /// The run or the stage has no card.
    Card,
    /// The worktree has no such commit.
    Missing,
    /// The run's branch does not contain it.
    OffBranch,
    /// It is not the card's last `commit=`.
    CardCommit,
}

impl Mismatch {
    /// The word after `mismatch=`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Mismatch::Card => "card",
            Mismatch::Missing => "missing",
            Mismatch::OffBranch => "off-branch",
            Mismatch::CardCommit => "card-commit",
        }
    }
}

/// Makes `wt` a worktree on `branch`: reused when it already is one, else
/// added after a prune, on the existing `branch` or a new one cut from
/// `start`.
///
/// # Errors
/// [`git::GitError`] when git cannot add it.
pub fn ensure_worktree(
    layout: &Layout,
    wt: &Path,
    branch: &str,
    start: &str,
) -> Result<(), git::GitError> {
    let root = &layout.root;
    if wt.is_dir()
        && git::toplevel(wt).is_some_and(|top| same_dir(&top, wt))
        && git::branch(wt).as_deref() == Some(branch)
    {
        return Ok(());
    }
    let _ = git::ok(root, &["worktree", "prune"]);
    let wt = wt.as_os_str();
    let branch_ref = format!("refs/heads/{branch}");
    if git::ok(root, &["rev-parse", "--verify", "-q", &branch_ref]) {
        let add = [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-q"),
            wt,
            OsStr::new(branch),
        ];
        git::run(root, &add)?;
    } else {
        let add = [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-q"),
            OsStr::new("-b"),
            OsStr::new(branch),
            wt,
            OsStr::new(start),
        ];
        git::run(root, &add)?;
    }
    Ok(())
}

/// Checks an implementer's reported commit: it exists in the worktree, the
/// run's branch contains it, and it is the stage card's last `commit=`.
pub fn sha_check(
    r: &Reader<'_>,
    layout: &Layout,
    slug: &str,
    sid: &str,
    sha: &str,
) -> rusqlite::Result<Result<(), Mismatch>> {
    let card = format!("{slug}.{sid}");
    if r.state(slug)?.is_none() || r.state(&card)?.is_none() {
        return Ok(Err(Mismatch::Card));
    }
    let wt = r.run(layout, slug).worktree()?;
    let Some(full) = git::commit(&wt, sha) else {
        return Ok(Err(Mismatch::Missing));
    };
    let branch = r.field(slug, "branch")?.unwrap_or_default();
    let on_branch = !branch.is_empty()
        && git::out(&wt, &["branch", "--contains", &full]).is_some_and(|out| {
            out.lines()
                .any(|l| l.get(2..).is_some_and(|name| name == branch))
        });
    if !on_branch {
        return Ok(Err(Mismatch::OffBranch));
    }
    let logged = r.last_value(&card, Name::Commit)?;
    if logged.and_then(|l| git::commit(&wt, &l)).as_deref() != Some(full.as_str()) {
        return Ok(Err(Mismatch::CardCommit));
    }
    Ok(Ok(()))
}

/// Disagreements between a run's cards and git, and the first stage not
/// done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciled {
    /// `<row> <detail>` per disagreement.
    pub differ: Vec<String>,
    /// `s<n>`, or `None` when every stage is done.
    pub next: Option<String>,
}

pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Card = intent, git = fact: the worktree once `gate2` is set, the branch,
/// every stage's `commit=`, every done stage having one, and the last
/// `gauntlet=pass` sha on the branch.
pub fn reconcile(r: &Reader<'_>, layout: &Layout, slug: &str) -> Result<Reconciled, Error> {
    if r.state(slug)?.is_none() {
        return Err(Error::Card);
    }
    let root = &layout.root;
    let mut differ = Vec::new();
    let branch = r.field(slug, "branch")?.filter(|b| !b.is_empty());
    let wt = r.run(layout, slug).worktree()?;
    if r.field(slug, "gate2")?.is_some_and(|g| !g.is_empty()) {
        let registered = git::out(root, &["worktree", "list", "--porcelain"]).is_some_and(|out| {
            out.lines()
                .filter_map(|l| l.strip_prefix("worktree "))
                .any(|p| same_dir(Path::new(p), &wt))
        });
        if !registered || !wt.is_dir() {
            differ.push(format!("worktree {} missing", wt.display()));
        }
    }
    let branch_ref = branch.as_ref().map(|b| format!("refs/heads/{b}"));
    let on_branch = match (&branch, &branch_ref) {
        (Some(b), Some(r)) => {
            let exists = git::commit(root, r).is_some();
            if !exists {
                differ.push(format!("branch {b} missing"));
            }
            exists
        }
        _ => false,
    };
    let contains = |sha: &str| {
        on_branch
            && branch_ref
                .as_ref()
                .is_some_and(|r| git::is_ancestor(root, sha, r))
    };
    let mut next = None;
    for card in r.stages(slug)? {
        let (n, state) = (card.n, card.state);
        match card.commit {
            Some(sha) => {
                if git::commit(root, &sha).is_none() {
                    differ.push(format!("commit s{n} {sha} does not exist"));
                } else if let Some(b) = &branch
                    && !contains(&sha)
                {
                    differ.push(format!("commit s{n} {sha} not on {b}"));
                }
            }
            None if state == State::Done => differ.push(format!("done s{n} has no commit")),
            None => {}
        }
        if state != State::Done && next.is_none() {
            next = Some(format!("s{n}"));
        }
    }
    if let (Some(g), Some(b)) = (r.verified_shas(slug)?.pop(), &branch)
        && !contains(&g)
    {
        differ.push(format!("verified {g} not on {b}"));
    }
    Ok(Reconciled { differ, next })
}

/// Why a stage stops for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The review left a decision to the user.
    NeedsUser,
    /// A verification failed. What it was.
    Verification(String),
    /// The PR has this many open review threads.
    PrThreads(u32),
    /// The plan marks the stage to stop.
    PlanMarked,
}

impl Stop {
    /// The rule number logged as `stop=<n>`.
    #[must_use]
    pub fn rule(&self) -> u8 {
        match self {
            Stop::NeedsUser => 1,
            Stop::Verification(_) => 2,
            Stop::PrThreads(_) => 3,
            Stop::PlanMarked => 5,
        }
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.rule();
        match self {
            Stop::NeedsUser => write!(f, "stop={n} reason=needs-user"),
            Stop::Verification(what) => write!(f, "stop={n} reason=verification detail=\"{what}\""),
            Stop::PrThreads(t) => write!(f, "stop={n} reason=pr-threads detail=\"{t} threads\""),
            Stop::PlanMarked => write!(f, "stop={n} reason=plan-marked"),
        }
    }
}

/// Changed lines and files in `wt` since `base`, untracked files included.
pub(crate) fn diff_size(wt: &Path, base: &str) -> Option<(usize, usize)> {
    let numstat = git::out(wt, &["diff", "--numstat", base])?;
    let (mut lines, mut files) = (0, 0);
    for l in numstat.lines().filter(|l| !l.is_empty()) {
        let mut cols = l.split('\t');
        let add: usize = cols.next().and_then(|c| c.parse().ok()).unwrap_or(0);
        let del: usize = cols.next().and_then(|c| c.parse().ok()).unwrap_or(0);
        lines += add + del;
        files += 1;
    }
    let untracked =
        git::out(wt, &["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default();
    // `-z`: git quotes non-ASCII paths otherwise.
    for u in untracked.split('\0').filter(|l| !l.is_empty()) {
        // `wc -l`: newlines, not lines.
        lines += std::fs::read(wt.join(u)).map_or(0, |b| b.split(|&c| c == b'\n').count() - 1);
        files += 1;
    }
    Some((lines, files))
}

/// The commit a stage's diff starts from: the newest `commit=` of a stage
/// before `me`, else the branch point with `main`. The run's newest merge
/// head instead when it follows that base on the branch and `me` has no
/// commit at or before it. `None` when none names a commit.
pub fn stage_base(
    r: &Reader<'_>,
    wt: &Path,
    slug: &str,
    me: u32,
    main: &str,
) -> rusqlite::Result<Option<String>> {
    let base = r
        .stages(slug)?
        .into_iter()
        .rev()
        .filter(|card| card.n < me)
        .find_map(|card| card.commit);
    let base = base.or_else(|| git::merge_base(wt, "HEAD", main));
    let base = base.filter(|b| git::commit(wt, b).is_some());
    let Some(b) = base.as_deref() else {
        return Ok(None);
    };
    let Some(m) = r.last_value(slug, Name::Merge)? else {
        return Ok(base);
    };
    let mine = r.last_value(&format!("{slug}.s{me}"), Name::Commit)?;
    let own_before = mine.is_some_and(|c| git::is_ancestor(wt, &c, &m));
    if !own_before && git::is_ancestor(wt, b, &m) && git::is_ancestor(wt, &m, "HEAD") {
        return Ok(Some(m));
    }
    Ok(base)
}

/// Whether a green stage reviewed on its own, once clean, stops for approval.
/// `None` means it auto-continues. s0 never stops.
fn decide(
    r: &Reader<'_>,
    layout: &Layout,
    slug: &str,
    me: u32,
    threads: u32,
) -> rusqlite::Result<Option<Stop>> {
    if me == 0 {
        return Ok(None);
    }
    let sid = format!("s{me}");
    let run = layout.run(slug);
    if run.needs_user() {
        return Ok(Some(Stop::NeedsUser));
    }
    if let Some(what) = run
        .text(Artifact::PlanSummary)
        .and_then(|s| artifacts::verification(&s, &sid))
    {
        return Ok(Some(Stop::Verification(what)));
    }
    if threads > 0 {
        return Ok(Some(Stop::PrThreads(threads)));
    }
    if r.stage(slug, me)?.is_some_and(|s| s.stop) {
        return Ok(Some(Stop::PlanMarked));
    }
    Ok(None)
}

/// The stage-stop decision for `s<n>`, logged on its card as `stop=<rule>`
/// or `auto=yes`.
pub fn stage_stop(
    db: &mut Board,
    layout: &Layout,
    _config: &Config,
    slug: &str,
    me: u32,
    threads: u32,
    now: &str,
) -> Result<Option<Stop>, Error> {
    let card = format!("{slug}.s{me}");
    if db.read(|r| r.state(&card))?.is_none() {
        return Err(Error::Card);
    }
    let stop = db.read(|r| decide(r, layout, slug, me, threads))?;
    let entry = match &stop {
        Some(s) => Entry::StageStop { rule: s.rule() },
        None => Entry::Auto,
    };
    db.write(|w| Ok::<_, Error>(w.record(&card, &entry, now)?))?;
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board;

    /// BO-R-029 — a stop decision whose line is rejected is not a missing
    /// card.
    #[test]
    fn ut_rejected_line_is_no_missing_card() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_owned());
        let mut db = Board::memory().unwrap();
        db.write(|w| {
            w.create("demo", board::State::InProgress, &[], "t")?;
            w.create("demo.s1", board::State::InReview, &[], "t")
        })
        .unwrap();
        let late = "2026-10-05T09:00".repeat(12);
        let e = stage_stop(&mut db, &layout, &Config::default(), "demo", 1, 0, &late).unwrap_err();
        assert!(
            matches!(
                e,
                Error::Board(WriteError {
                    cause: Cause::Rejected(_),
                    ..
                })
            ),
            "{e}"
        );
        assert!(e.to_string().contains("reason=length"), "{e}");
    }
}
