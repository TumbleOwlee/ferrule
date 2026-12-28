//! `run merge`: the base merged into the run's branch with a merge commit,
//! a resolved merge concluded, a merge made by hand recorded, and the merge
//! recorded on the run card.

use crate::card::entry::Entry;
use std::path::Path;

use crate::card::typed::Name;
use crate::config::Config;
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::Error;
use crate::run::rebase::{Pre, Prepared, prepare};
use crate::store::Board;

/// What a merge did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    /// A merge commit was made and recorded.
    Done {
        /// The new head, short sha.
        head: String,
        /// The base that was merged.
        base: String,
    },
    /// HEAD was an unrecorded merge (made by hand, or a resolved merge this
    /// run concluded first), now recorded.
    Recorded {
        /// The merge commit's short sha.
        head: String,
    },
    /// The base is contained in HEAD and nothing is left to record.
    Unchanged {
        /// The head, short sha.
        head: String,
    },
    /// Git stopped on a conflict. The merge stays in progress.
    Conflict {
        /// The number of conflicted paths.
        paths: usize,
    },
}

impl std::fmt::Display for Merged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Merged::Done { head, base } => write!(f, "merge=done head={head} base={base}"),
            Merged::Recorded { head } => write!(f, "merge=recorded head={head}"),
            Merged::Unchanged { head } => write!(f, "merge=unchanged head={head}"),
            Merged::Conflict { paths } => write!(
                f,
                "merge=conflict paths={paths} hint=resolve the conflicts and stage them with git add or git rm, then run the same ferrule run merge again, with the same base"
            ),
        }
    }
}

/// Why nothing was merged or recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeRefused {
    /// No board, or no run card for the slug.
    Card,
    /// HEAD of the worktree is not the run's branch, named.
    Branch(String),
    /// The run has no worktree.
    NoWorktree,
    /// Uncommitted or untracked changes, a concludable merge's staged ones aside.
    Dirty,
    /// This stage card is `inprogress`.
    State {
        /// The stage card's id.
        card: String,
    },
    /// A rebase, or a merge not concludable (conflicted paths, or a commit
    /// the base lacks).
    InProgress(git::Underway),
    /// A git command failed.
    Git(git::GitError),
}

impl From<Pre> for MergeRefused {
    fn from(p: Pre) -> Self {
        match p {
            Pre::Card => MergeRefused::Card,
            Pre::Branch(b) => MergeRefused::Branch(b),
            Pre::NoWorktree => MergeRefused::NoWorktree,
            Pre::Dirty => MergeRefused::Dirty,
            Pre::State { card } => MergeRefused::State { card },
            Pre::InProgress(u) => MergeRefused::InProgress(u),
            Pre::Git(e) => MergeRefused::Git(e),
        }
    }
}

impl MergeRefused {
    /// The `merge=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, slug: &str) -> Refusal {
        match self {
            MergeRefused::Card => Refusal::card("merge"),
            MergeRefused::Branch(want) => Refusal::new("merge", "branch")
                .field("want", want)
                .hint(format!(
                    "check out {want}, the run's branch, in the run's worktree"
                )),
            MergeRefused::NoWorktree => Refusal::new("merge", "no-worktree")
                .hint("the run's worktree is missing: `ferrule run reconcile` names it"),
            MergeRefused::Dirty => Refusal::new("merge", "dirty").hint(
                "the worktree holds changes beyond a staged merge resolution: commit them through `ferrule stage commit` or discard them",
            ),
            MergeRefused::State { card } => Refusal::new("merge", "state")
                .field("card", card)
                .hint(format!(
                    "wait for {card} to reach inreview, then merge again"
                )),
            MergeRefused::InProgress(git::Underway::Rebase) => Refusal::new("merge", "in-progress")
                .hint(format!("a rebase is in progress: finish it with GIT_EDITOR=true git rebase --continue and ferrule run rebase {slug}, or git rebase --abort, then merge again")),
            MergeRefused::InProgress(git::Underway::Merge) => Refusal::new("merge", "in-progress")
                .hint(format!(
                    "a merge is in progress with conflicted files or of a commit the base lacks: resolve and stage the files, then run ferrule run merge {slug} again with the same base, or git merge --abort"
                )),
            MergeRefused::Git(e) => Refusal::new("merge", "git")
                .detail(&e.stderr)
                .hint("git failed: read its message, fix the cause, then merge again"),
        }
    }
}

fn conflicted_paths(wt: &Path) -> usize {
    git::out(wt, &["diff", "--name-only", "--diff-filter=U"]).map_or(0, |s| s.lines().count())
}

/// Merges `base` (default `origin/<main branch>`, fetched first) into run
/// `slug`'s branch and logs `merge=` on the run card. A resolved merge in
/// progress is concluded first, and a merge made by hand is recorded.
///
/// # Errors
/// The board could not be read or written.
pub fn merge(
    db: &mut Board,
    layout: &Layout,
    config: &Config,
    slug: &str,
    base: Option<&str>,
    now: &str,
) -> Result<Result<Merged, MergeRefused>, Error> {
    let Prepared { wt, base } = match prepare(db, layout, config, slug, base, true)? {
        Ok(p) => p,
        Err(r) => return Ok(Err(r.into())),
    };
    let newest = db.read(|r| r.last_value(slug, Name::Merge))?;
    if git::underway(&wt) == Some(git::Underway::Merge) {
        let from = git::short(&wt, "HEAD").unwrap_or_default();
        check(db, slug, &base, &from, now)?;
        if let Err(e) = git::run(&wt, &["commit", "-q", "--no-edit"]) {
            return Ok(Err(MergeRefused::Git(e)));
        }
    }
    let old = git::short(&wt, "HEAD").unwrap_or_default();
    if git::is_ancestor(&wt, &base, "HEAD") {
        let parents = git::out(&wt, &["rev-list", "--parents", "-n", "1", "HEAD"])
            .map_or(0, |s| s.split_whitespace().count());
        let recorded = newest
            .as_deref()
            .and_then(|n| git::commit(&wt, n))
            .is_some_and(|n| Some(n) == git::commit(&wt, "HEAD"));
        if parents >= 3 && !recorded {
            let from = git::short(&wt, "HEAD^1").unwrap_or_default();
            log(db, slug, &old, &base, &from, now)?;
            return Ok(Ok(Merged::Recorded { head: old }));
        }
        return Ok(Ok(Merged::Unchanged { head: old }));
    }
    check(db, slug, &base, &old, now)?;
    if let Err(e) = git::run(&wt, &["merge", "--no-ff", "--no-edit", "-q", &base]) {
        if git::underway(&wt) == Some(git::Underway::Merge) {
            return Ok(Ok(Merged::Conflict {
                paths: conflicted_paths(&wt),
            }));
        }
        return Ok(Err(MergeRefused::Git(e)));
    }
    let head = git::short(&wt, "HEAD").unwrap_or_default();
    log(db, slug, &head, &base, &old, now)?;
    Ok(Ok(Merged::Done { head, base }))
}

fn log(
    db: &mut Board,
    slug: &str,
    head: &str,
    base: &str,
    from: &str,
    now: &str,
) -> Result<(), Error> {
    let entry = Entry::Merge {
        head: head.to_owned(),
        base: base.to_owned(),
        from: from.to_owned(),
    };
    db.write(|w| w.record(slug, &entry, now))?;
    Ok(())
}

/// Whether the board would take the merge's line, asked before git changes.
/// `from`, the short head, stands in for the new head, not known yet.
fn check(db: &Board, slug: &str, base: &str, from: &str, now: &str) -> Result<(), Error> {
    let entry = Entry::Merge {
        head: from.to_owned(),
        base: base.to_owned(),
        from: from.to_owned(),
    };
    db.read(|r| r.check(slug, &entry, now))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GW-R-139 — each outcome prints its line, the conflict one with its hint.
    #[test]
    fn ut_merged_prints_its_line() {
        let done = Merged::Done {
            head: "abc".into(),
            base: "origin/main".into(),
        };
        assert_eq!(done.to_string(), "merge=done head=abc base=origin/main");
        let recorded = Merged::Recorded { head: "abc".into() };
        assert_eq!(recorded.to_string(), "merge=recorded head=abc");
        let same = Merged::Unchanged { head: "abc".into() };
        assert_eq!(same.to_string(), "merge=unchanged head=abc");
        let conflict = Merged::Conflict { paths: 2 }.to_string();
        assert!(
            conflict.starts_with("merge=conflict paths=2 hint="),
            "{conflict}"
        );
        assert!(conflict.contains("ferrule run merge"), "{conflict}");
        assert!(conflict.contains("same base"), "{conflict}");
    }

    /// GW-R-138 — an in-progress refusal names how to resolve or abort the rebase or the merge.
    #[test]
    fn ut_refusal_names_its_reason_and_fields() {
        let line = |r: MergeRefused| r.refusal("demo").to_string();
        assert!(line(MergeRefused::Dirty).starts_with("merge=refused reason=dirty hint="));
        assert!(
            line(MergeRefused::State {
                card: "demo.s1".into()
            })
            .starts_with("merge=refused reason=state card=demo.s1 hint=")
        );
        assert!(
            line(MergeRefused::Branch("feat/demo".into()))
                .starts_with("merge=refused reason=branch want=feat/demo hint=")
        );
        assert!(
            line(MergeRefused::NoWorktree).starts_with("merge=refused reason=no-worktree hint=")
        );
        let rebase = line(MergeRefused::InProgress(git::Underway::Rebase));
        assert!(rebase.starts_with("merge=refused reason=in-progress hint="));
        assert!(rebase.contains("git rebase --abort"));
        assert!(rebase.contains("ferrule run rebase demo"));
        let merge = line(MergeRefused::InProgress(git::Underway::Merge));
        assert!(merge.contains("git merge --abort"));
        assert!(merge.contains("ferrule run merge demo"));
    }
}
