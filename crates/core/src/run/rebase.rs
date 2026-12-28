//! `run rebase`: the run's branch rebased onto its base, the stage commits
//! the cards logged mapped onto the rebased ones, and the rebase recorded
//! on the run card.

use crate::card::entry::Entry;
use std::path::{Path, PathBuf};

use crate::card::board::{State, WriteError};
use crate::card::typed::Name;
use crate::config::Config;
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::{Error, gauntlet};
use crate::store::Board;

/// What a rebase did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rebased {
    /// Mapped: the rebased HEAD (short), the number of `commit=` lines appended.
    Done {
        /// The rebased head, short sha.
        head: String,
        /// The number of `commit=` lines logged.
        mapped: usize,
    },
    /// The newest logged commit is already on the branch: nothing logged.
    Unchanged {
        /// The head, short sha.
        head: String,
    },
    /// Git stopped on a conflict. The rebase stays in progress.
    Conflict {
        /// The number of conflicted paths.
        paths: usize,
    },
}

impl std::fmt::Display for Rebased {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Rebased::Done { head, mapped } => write!(f, "rebase=done head={head} mapped={mapped}"),
            Rebased::Unchanged { head } => write!(f, "rebase=unchanged head={head}"),
            Rebased::Conflict { paths } => write!(
                f,
                "rebase=conflict paths={paths} hint=resolve the conflicts, stage them with git add or git rm, run GIT_EDITOR=true git rebase --continue, then run the same ferrule run rebase again"
            ),
        }
    }
}

/// Why nothing was rebased or mapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebaseRefused {
    /// The run has no card.
    Card,
    /// HEAD of the worktree is not the run's branch, named.
    Branch(String),
    /// The run has no worktree.
    NoWorktree,
    /// The worktree holds uncommitted or untracked changes.
    Dirty,
    /// This stage card is `inprogress`.
    State {
        /// The stage card's id.
        card: String,
    },
    /// A rebase or a merge is stopped in the worktree.
    InProgress(git::Underway),
    /// The branch point with the base cannot be found.
    NoMergeBase,
    /// The branch has a different number of commits than before the rebase.
    Count {
        /// The number before.
        old: usize,
        /// The number after.
        new: usize,
    },
    /// First differing position (1-based) and the two short shas.
    Mismatch {
        /// The position, from 1.
        at: usize,
        /// The commit there before the rebase.
        old: String,
        /// The commit there after the rebase.
        new: String,
    },
    /// A git command failed.
    Git(git::GitError),
}

impl RebaseRefused {
    /// The `rebase=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, slug: &str) -> Refusal {
        match self {
            RebaseRefused::Card => Refusal::card("rebase"),
            RebaseRefused::Branch(want) => Refusal::new("rebase", "branch")
                .field("want", want)
                .hint(format!(
                    "check out {want}, the run's branch, in the run's worktree"
                )),
            RebaseRefused::NoWorktree => Refusal::new("rebase", "no-worktree")
                .hint("the run's worktree is missing: `ferrule run reconcile` names it"),
            RebaseRefused::Dirty => Refusal::new("rebase", "dirty").hint(
                "the worktree holds changes: commit them through `ferrule stage commit` or discard them",
            ),
            RebaseRefused::State { card } => Refusal::new("rebase", "state")
                .field("card", card)
                .hint(format!(
                    "wait for {card} to reach inreview, then rebase again"
                )),
            RebaseRefused::InProgress(git::Underway::Rebase) => Refusal::new("rebase", "in-progress").hint(format!(
                "a rebase is already in progress: resolve the conflicts, stage them and run `GIT_EDITOR=true git rebase --continue`, or run `git rebase --abort`, then run `ferrule run rebase {slug}` again"
            )),
            RebaseRefused::InProgress(git::Underway::Merge) => Refusal::new("rebase", "in-progress").hint(format!(
                "a merge is in progress: resolve the conflicts, stage them and run the same ferrule run merge again, or run git merge --abort, then run `ferrule run rebase {slug}` again"
            )),
            RebaseRefused::NoMergeBase => Refusal::new("rebase", "no-merge-base").hint(
                "the branch point with the base cannot be found: ask the user",
            ),
            RebaseRefused::Count { old, new } => Refusal::new("rebase", "count")
                .field("old", old)
                .field("new", new)
                .hint(format!(
                    "the rebase dropped, squashed or added a commit: ask the user; `git reset --hard` to the newest commit= on the stage cards (`ferrule board show {slug}.s<n>`) restores the branch"
                )),
            RebaseRefused::Mismatch { at, old, new } => Refusal::new("rebase", "mismatch")
                .field("at", at)
                .field("old", old)
                .field("new", new)
                .hint(format!(
                    "the rebase reordered or reworded a stage commit: ask the user; `git reset --hard` to the newest commit= on the stage cards (`ferrule board show {slug}.s<n>`) restores the branch"
                )),
            RebaseRefused::Git(e) => Refusal::new("rebase", "git")
                .detail(&e.stderr)
                .hint("git failed: read its message, fix the cause, then run the rebase again"),
        }
    }
}

fn list(wt: &Path, tip: &str, base: &str) -> Option<Vec<String>> {
    let point = git::merge_base(wt, tip, base)?;
    let out = git::out(
        wt,
        &[
            "rev-list",
            "--reverse",
            "--no-merges",
            &format!("{point}..{tip}"),
        ],
    )?;
    Some(out.split_whitespace().map(str::to_owned).collect())
}

fn message(wt: &Path, rev: &str) -> String {
    git::out(wt, &["log", "-1", "--format=%B", rev]).unwrap_or_default()
}

/// Each logged `commit=` that sits in `old`, with the short sha of the
/// commit at its position in `new`, once per card and commit.
fn pairs(
    wt: &Path,
    events: &[crate::card::board::Event],
    old: &[String],
    new: &[String],
) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for e in events {
        let Some(full) = e.value.as_deref().and_then(|v| git::commit(wt, v)) else {
            continue;
        };
        let Some(i) = old.iter().position(|o| *o == full) else {
            continue;
        };
        let pair = (e.card.clone(), git::short(wt, &new[i]).unwrap_or_default());
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }
    pairs
}

/// A run's worktree and base, ready for a rebase.
pub(crate) struct Prepared {
    /// The run's worktree.
    pub wt: PathBuf,
    /// The named base, or `origin/<main branch>` after the fetch.
    pub base: String,
}

/// Why a run is not ready for a rebase.
pub(crate) enum Pre {
    Card,
    Branch(String),
    NoWorktree,
    Dirty,
    State { card: String },
    InProgress(git::Underway),
    Git(git::GitError),
}

impl From<Pre> for RebaseRefused {
    fn from(p: Pre) -> Self {
        match p {
            Pre::Card => RebaseRefused::Card,
            Pre::Branch(b) => RebaseRefused::Branch(b),
            Pre::NoWorktree => RebaseRefused::NoWorktree,
            Pre::Dirty => RebaseRefused::Dirty,
            Pre::State { card } => RebaseRefused::State { card },
            Pre::InProgress(u) => RebaseRefused::InProgress(u),
            Pre::Git(e) => RebaseRefused::Git(e),
        }
    }
}

/// The checks every base-moving command shares, in order: the card, the
/// worktree, a rebase or merge in progress, the branch, uncommitted changes,
/// an `inprogress` stage. Then the base, named or `origin/<main branch>`
/// after a fetch.
///
/// `concludable` is the merge command's flag: a merge in progress with no
/// conflicted path whose `MERGE_HEAD` the base contains passes, its staged
/// changes not counted as dirty. The rebase command passes false.
///
/// # Errors
/// The board could not be read.
pub(crate) fn prepare(
    db: &Board,
    layout: &Layout,
    config: &Config,
    slug: &str,
    base: Option<&str>,
    concludable: bool,
) -> Result<Result<Prepared, Pre>, Error> {
    let (state, wt, branch, stages) = db.read(|r| {
        Ok::<_, rusqlite::Error>((
            r.state(slug)?,
            r.run(layout, slug).worktree()?,
            r.field(slug, "branch")?,
            r.stages(slug)?,
        ))
    })?;
    if state.is_none() {
        return Ok(Err(Pre::Card));
    }
    if !wt.is_dir() {
        return Ok(Err(Pre::NoWorktree));
    }
    let underway = git::underway(&wt);
    let merging = concludable && underway == Some(git::Underway::Merge);
    if let Some(u) = underway {
        let conflicted = merging
            && git::out(&wt, &["diff", "--name-only", "--diff-filter=U"])
                .is_none_or(|s| !s.trim().is_empty());
        if !merging || conflicted {
            return Ok(Err(Pre::InProgress(u)));
        }
    }
    let branch = branch.unwrap_or_default();
    if git::branch(&wt).as_deref() != Some(&branch) {
        return Ok(Err(Pre::Branch(branch)));
    }
    let dirty = if merging {
        gauntlet::tree(&wt) != git::out(&wt, &["write-tree"])
    } else {
        gauntlet::dirty(&wt)
    };
    if dirty {
        return Ok(Err(Pre::Dirty));
    }
    if let Some(card) = stages.iter().find(|card| card.state == State::InProgress) {
        return Ok(Err(Pre::State {
            card: card.id.clone(),
        }));
    }
    let base = if let Some(b) = base {
        b.to_owned()
    } else {
        if let Err(e) = git::run(&wt, &["fetch", "-q", "origin", &config.main_branch]) {
            return Ok(Err(Pre::Git(e)));
        }
        format!("origin/{}", config.main_branch)
    };
    if merging && !git::is_ancestor(&wt, "MERGE_HEAD", &base) {
        return Ok(Err(Pre::InProgress(git::Underway::Merge)));
    }
    Ok(Ok(Prepared { wt, base }))
}

/// Whether the board would take the rebase's line, asked before git changes.
/// The short head stands in for the new one. Nothing is checked without a
/// logged commit that resolves, as such a rebase logs nothing.
fn check(
    db: &Board,
    wt: &Path,
    slug: &str,
    base: &str,
    events: &[crate::card::board::Event],
    now: &str,
) -> Result<(), Error> {
    let newest = events.last().and_then(|e| e.value.as_deref());
    let Some(old) = newest.and_then(|v| git::commit(wt, v)) else {
        return Ok(());
    };
    let entry = Entry::Rebase {
        head: git::short(wt, "HEAD").unwrap_or_default(),
        base: base.to_owned(),
        from: git::short(wt, &old).unwrap_or_default(),
    };
    db.read(|r| r.check(slug, &entry, now))?;
    Ok(())
}

/// Rebases run `slug`'s branch onto `onto` (default `origin/<main branch>`,
/// fetched first), then logs each stage commit's rebased twin on its card
/// and `rebase=` on the run card.
///
/// # Errors
/// The board could not be read or written.
pub fn rebase(
    db: &mut Board,
    layout: &Layout,
    config: &Config,
    slug: &str,
    onto: Option<&str>,
    now: &str,
) -> Result<Result<Rebased, RebaseRefused>, Error> {
    let Prepared { wt, base } = match prepare(db, layout, config, slug, onto, false)? {
        Ok(p) => p,
        Err(r) => return Ok(Err(r.into())),
    };
    let events = db.read(|r| r.run_events(slug, &[Name::Commit]))?;
    check(db, &wt, slug, &base, &events, now)?;
    if let Err(e) = git::run(&wt, &["rebase", "--no-autosquash", &base]) {
        if git::rebase_in_progress(&wt) {
            let paths = git::out(&wt, &["diff", "--name-only", "--diff-filter=U"])
                .map_or(0, |s| s.lines().count());
            return Ok(Ok(Rebased::Conflict { paths }));
        }
        return Ok(Err(RebaseRefused::Git(e)));
    }
    let head = git::short(&wt, "HEAD").unwrap_or_default();
    let Some(newest) = events.last().and_then(|e| e.value.as_deref()) else {
        return Ok(Ok(Rebased::Unchanged { head }));
    };
    let Some(old_head) = git::commit(&wt, newest) else {
        return Ok(Err(RebaseRefused::NoMergeBase));
    };
    if git::is_ancestor(&wt, &old_head, "HEAD") {
        return Ok(Ok(Rebased::Unchanged { head }));
    }
    let (Some(old), Some(new)) = (list(&wt, &old_head, &base), list(&wt, "HEAD", &base)) else {
        return Ok(Err(RebaseRefused::NoMergeBase));
    };
    if old.len() != new.len() {
        return Ok(Err(RebaseRefused::Count {
            old: old.len(),
            new: new.len(),
        }));
    }
    for (i, (o, n)) in old.iter().zip(&new).enumerate() {
        if message(&wt, o) != message(&wt, n) {
            return Ok(Err(RebaseRefused::Mismatch {
                at: i + 1,
                old: git::short(&wt, o).unwrap_or_default(),
                new: git::short(&wt, n).unwrap_or_default(),
            }));
        }
    }
    let pairs = pairs(&wt, &events, &old, &new);
    let from = git::short(&wt, &old_head).unwrap_or_default();
    db.write(|w| {
        for (card, sha) in &pairs {
            w.record(card, &Entry::Commit { sha: sha.clone() }, now)?;
        }
        let entry = Entry::Rebase {
            head: head.clone(),
            base: base.clone(),
            from: from.clone(),
        };
        w.record(slug, &entry, now)
    })
    .map_err(|e: WriteError| Error::from(e))?;
    Ok(Ok(Rebased::Done {
        head,
        mapped: pairs.len(),
    }))
}

/// The run worktrees under `.ferrule/worktrees/` with a rebase or a merge in
/// progress, each with which.
#[must_use]
pub fn underway_worktrees(layout: &Layout) -> Vec<(PathBuf, git::Underway)> {
    let Some(parent) = layout.worktree("x").parent().map(Path::to_path_buf) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter_map(|p| {
            let u = git::underway(&p)?;
            p.is_dir().then_some((p, u))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_rebased_prints_its_line() {
        let done = Rebased::Done {
            head: "abc".into(),
            mapped: 3,
        };
        assert_eq!(done.to_string(), "rebase=done head=abc mapped=3");
        let same = Rebased::Unchanged { head: "abc".into() };
        assert_eq!(same.to_string(), "rebase=unchanged head=abc");
        assert!(
            Rebased::Conflict { paths: 2 }
                .to_string()
                .starts_with("rebase=conflict paths=2 hint=")
        );
    }

    #[test]
    fn ut_refusal_names_its_reason_and_fields() {
        let line = |r: RebaseRefused| r.refusal("demo").to_string();
        assert!(line(RebaseRefused::Dirty).starts_with("rebase=refused reason=dirty hint="));
        assert!(
            line(RebaseRefused::Count { old: 2, new: 1 })
                .starts_with("rebase=refused reason=count old=2 new=1 hint=")
        );
        assert!(
            line(RebaseRefused::Mismatch {
                at: 2,
                old: "a".into(),
                new: "b".into()
            })
            .starts_with("rebase=refused reason=mismatch at=2 old=a new=b hint=")
        );
        let rebase = line(RebaseRefused::InProgress(git::Underway::Rebase));
        assert!(rebase.contains("ferrule run rebase demo"));
        let merge = line(RebaseRefused::InProgress(git::Underway::Merge));
        assert!(merge.starts_with("rebase=refused reason=in-progress hint="));
        assert!(merge.contains("git merge --abort"));
        assert!(merge.contains("ferrule run rebase demo"));
    }
}
