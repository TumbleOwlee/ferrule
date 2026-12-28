//! Abandoning a run the user gives up: close its PR, delete its branches,
//! archive its cards as abandoned and remove its worktree.

use std::path::PathBuf;

use super::archive::{self, CiCheck, CleanupRefusal, Seal};
use super::check;
use super::diverged::{Remote, remote_head};
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::remote::{self, CodeHost, ItemRef, PrState, refs};
use crate::run::record::RunKind;
use crate::store::{Board, Reader};

const ORIGIN: &str = "origin";

/// The comment left on the PR an abandon closes.
pub const CLOSE_COMMENT: &str = "Run abandoned: this PR is closed unmerged. The issue stays open.";

/// What a confirmed abandon would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbandonPlan {
    /// Paths of the worktree's uncommitted changes, plain unless they hold a control character. Empty without a worktree.
    pub uncommitted: Vec<String>,
    /// `<short-sha> <subject>` of the local branch's commits on no origin branch.
    pub unpushed: Vec<String>,
    /// The open PR to comment on and close. `None` without one or when closed.
    pub pr: Option<ItemRef>,
    /// The branch on origin to delete. `None` when origin lacks it.
    pub remote_branch: Option<String>,
    /// The local branch to delete.
    pub local_branch: Option<String>,
    /// The worktree to remove.
    pub worktree: Option<PathBuf>,
    /// The abandoned archive when the cards are already archived (rerun).
    pub archived: Option<i64>,
    /// The run directory is still to remove (rerun).
    pub run_dir: bool,
}

impl AbandonPlan {
    fn empty() -> Self {
        AbandonPlan {
            uncommitted: Vec::new(),
            unpushed: Vec::new(),
            pr: None,
            remote_branch: None,
            local_branch: None,
            worktree: None,
            archived: None,
            run_dir: false,
        }
    }
}

/// What an abandon did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abandoned {
    /// The archive the run's cards went into.
    pub archive: Option<i64>,
    /// The issue the run references, left open.
    pub issue: Option<ItemRef>,
    /// An earlier abandon archived the run. This one finished its local steps.
    pub resumed: bool,
    /// The run was already fully abandoned. Nothing changed.
    pub already: bool,
}

/// Why nothing was abandoned, or how far it got.
#[derive(Debug)]
pub enum AbandonRefused {
    /// No live card and no abandoned archive.
    Card,
    /// The run is an epic's parent.
    Epic,
    /// The PR is merged. The hint names `ferrule run cleanup`.
    Merged(ItemRef),
    /// The PR's state could not be read.
    PrUnreadable(remote::Error),
    /// The remote branch could not be looked up.
    RemoteUnreadable(String),
    /// The PR could not be closed.
    ClosePr(remote::Error),
    /// The remote branch could not be deleted.
    DeleteRemote(git::GitError),
    /// Worktree or local branch removal failed after the archive.
    Local(CleanupRefusal),
}

impl AbandonRefused {
    /// The reason word.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            AbandonRefused::Card => "card",
            AbandonRefused::Epic => "epic",
            AbandonRefused::Merged(_) => "merged",
            AbandonRefused::PrUnreadable(_) => "pr-unreadable",
            AbandonRefused::RemoteUnreadable(_) => "remote-unreadable",
            AbandonRefused::ClosePr(_) => "close-pr-failed",
            AbandonRefused::DeleteRemote(_) => "remote-delete-failed",
            AbandonRefused::Local(r) => r.as_str(),
        }
    }

    /// The `abandon=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, slug: &str) -> Refusal {
        if matches!(self, AbandonRefused::Card) {
            return Refusal::card("abandon");
        }
        let r = Refusal::new("abandon", self.as_str());
        match self {
            AbandonRefused::Card => r,
            AbandonRefused::Epic => r.hint(format!(
                "abandon its slice runs one by one; the epic ends with ferrule run cleanup {slug}"
            )),
            AbandonRefused::Merged(pr) => r.field("pr", pr).hint(format!(
                "the PR is merged: end the run with ferrule run cleanup {slug}"
            )),
            AbandonRefused::PrUnreadable(e) => r
                .detail(e.to_string())
                .hint("check the host login, then rerun"),
            AbandonRefused::RemoteUnreadable(b) => r
                .field("branch", b)
                .hint("check that origin is reachable, then rerun"),
            AbandonRefused::ClosePr(e) => r
                .detail(e.to_string())
                .hint("close the PR on the host by hand, then rerun"),
            AbandonRefused::DeleteRemote(e) => r
                .detail(&e.stderr)
                .hint("ask the user to delete the branch on origin, then rerun"),
            AbandonRefused::Local(
                CleanupRefusal::WorktreeRemoveFailed(e) | CleanupRefusal::BranchDeleteFailed(e),
            ) => r.detail(&e.stderr).hint(format!(
                "ask the user to remove it, then rerun ferrule run abandon {slug} --confirm"
            )),
            AbandonRefused::Local(_) => {
                r.hint(format!("rerun ferrule run abandon {slug} --confirm"))
            }
        }
    }
}

fn branch_exists(root: &std::path::Path, branch: &str) -> bool {
    git::ok(
        root,
        &[
            "rev-parse",
            "-q",
            "--verify",
            &format!("refs/heads/{branch}"),
        ],
    )
}

/// What the board says of the run to abandon, read before any host or git
/// call.
enum Recorded {
    /// No card: the latest abandoned archive and what it has left to remove.
    Gone {
        archived: Option<i64>,
        todo: Option<archive::Pending>,
    },
    Epic,
    Live {
        pr: Option<ItemRef>,
        branch: Option<String>,
        worktree: PathBuf,
    },
}

fn recorded(r: &Reader<'_>, layout: &Layout, slug: &str) -> Result<Recorded, archive::Error> {
    if r.state(slug)?.is_none() {
        let archived = archive::last_abandoned(r, slug)?;
        let todo = match archived {
            Some(_) => archive::pending(r, slug)?,
            None => None,
        };
        return Ok(Recorded::Gone { archived, todo });
    }
    let run = r.run(layout, slug);
    if run.kind()? == RunKind::Epic {
        return Ok(Recorded::Epic);
    }
    Ok(Recorded::Live {
        pr: refs(r.field(slug, "pr")?.as_deref()).into_iter().next(),
        branch: run.branch()?,
        worktree: run.worktree()?,
    })
}

/// The plan for `board`, completed from the host and git.
fn planned(
    board: Recorded,
    layout: &Layout,
    host: &dyn CodeHost,
) -> Result<AbandonPlan, AbandonRefused> {
    let mut plan = AbandonPlan::empty();
    let (pr, branch, wt) = match board {
        Recorded::Gone { archived, todo } => {
            plan.archived = Some(archived.ok_or(AbandonRefused::Card)?);
            if let Some(todo) = todo {
                plan.worktree = todo.worktree.map(PathBuf::from).filter(|p| p.is_dir());
                plan.local_branch = todo.branch.filter(|b| branch_exists(&layout.root, b));
                plan.run_dir = todo.run_dir;
            }
            return Ok(plan);
        }
        Recorded::Epic => return Err(AbandonRefused::Epic),
        Recorded::Live {
            pr,
            branch,
            worktree,
        } => (pr, branch, worktree),
    };
    if let Some(pr) = pr {
        match host.status(&pr) {
            Err(e) => return Err(AbandonRefused::PrUnreadable(e)),
            Ok(st) => match st.state {
                PrState::Merged => return Err(AbandonRefused::Merged(pr)),
                PrState::Open => plan.pr = Some(pr),
                PrState::Closed => {}
            },
        }
    }
    if let Some(b) = branch {
        match remote_head(&layout.root, &b) {
            None => return Err(AbandonRefused::RemoteUnreadable(b)),
            Some(Remote::At(_)) => plan.remote_branch = Some(b.clone()),
            Some(Remote::Missing) => {}
        }
        if branch_exists(&layout.root, &b) {
            let range = format!("refs/heads/{b}");
            let remotes = format!("--remotes={ORIGIN}");
            plan.unpushed = git::out(
                &layout.root,
                &["log", "--format=%h %s", &range, "--not", &remotes],
            )
            .map(|o| o.lines().map(str::to_owned).collect())
            .unwrap_or_default();
            plan.local_branch = Some(b);
        }
    }
    if wt.is_dir() {
        plan.uncommitted = git::out(
            &wt,
            &[
                "status",
                "--porcelain",
                "-z",
                "--renames",
                "--untracked-files=normal",
            ],
        )
        .map(|o| uncommitted(&o))
        .unwrap_or_default();
        plan.worktree = Some(wt);
    }
    Ok(plan)
}

/// What a confirmed abandon would do. Changes nothing. Refuses as `abandon`
/// does.
///
/// A worktree with a rebase in progress is planned as any other: its
/// conflicted and modified files already show as uncommitted, and the
/// removal is forced.
pub fn plan(
    db: &Board,
    layout: &Layout,
    slug: &str,
    host: &dyn CodeHost,
) -> Result<Result<AbandonPlan, AbandonRefused>, archive::Error> {
    let recorded = db.read(|r| recorded(r, layout, slug))?;
    Ok(planned(recorded, layout, host))
}

fn local(e: archive::Error) -> Result<AbandonRefused, archive::Error> {
    match e {
        archive::Error::Refused(r) => Ok(AbandonRefused::Local(r)),
        other => Err(other),
    }
}

/// Comments on and closes the PR, deletes the remote branch, archives as
/// abandoned, removes the local state. Each step only when still missing.
/// The run's issue is never read or written.
pub fn abandon(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    now: &str,
    host: &dyn CodeHost,
) -> Result<Result<Abandoned, AbandonRefused>, archive::Error> {
    let plan = match plan(db, layout, slug, host)? {
        Ok(p) => p,
        Err(r) => return Ok(Err(r)),
    };
    if let Some(id) = plan.archived {
        return match archive::resume(db, layout, slug) {
            Ok(Some(id)) => Ok(Ok(Abandoned {
                archive: Some(id),
                issue: db.read(|r| archive::archived_issue(r, id, slug))?,
                resumed: true,
                already: false,
            })),
            Ok(None) => Ok(Ok(Abandoned {
                archive: Some(id),
                issue: None,
                resumed: false,
                already: true,
            })),
            Err(e) => local(e).map(Err),
        };
    }
    if let Some(pr) = &plan.pr
        && let Err(e) = host.close(pr, CLOSE_COMMENT)
    {
        return Ok(Err(AbandonRefused::ClosePr(e)));
    }
    if let Some(b) = &plan.remote_branch
        && let Err(e) = git::run(&layout.root, &["push", "origin", "--delete", b])
    {
        return Ok(Err(AbandonRefused::DeleteRemote(e)));
    }
    let (issue, arch) = db.read(|r| {
        Ok::<_, rusqlite::Error>((
            archive::issue_ref(r, slug)?,
            r.field(slug, "arch")?.filter(|a| !a.is_empty()),
        ))
    })?;
    let checks = if arch.is_some() {
        vec![]
    } else {
        check::Loop::load(layout, slug).abandoned()
    };
    let seal = Seal {
        worktree: plan.worktree.map(|p| p.to_string_lossy().into_owned()),
        branch: plan.local_branch,
        check: CiCheck::Exempt,
        abandoned: true,
        checks,
    };
    match archive::seal(db, layout, slug, now, seal) {
        Ok(archive) => Ok(Ok(Abandoned {
            archive,
            issue,
            resumed: false,
            already: false,
        })),
        Err(e) => local(e).map(Err),
    }
}

/// The paths of a `git status --porcelain -z` stream, one per record. A
/// rename or copy record drops the old path that follows it.
fn uncommitted(z: &str) -> Vec<String> {
    let mut fields = z.split('\0').filter(|f| !f.is_empty());
    let mut out = Vec::new();
    while let Some(rec) = fields.next() {
        if rec.starts_with(['R', 'C']) || rec.get(1..2).is_some_and(|y| y == "R" || y == "C") {
            fields.next();
        }
        out.push(display(rec.get(3..).unwrap_or(rec)));
    }
    out
}

/// A path as shown to the user: verbatim, or git's quoted form when it holds
/// a control character.
fn display(path: &str) -> String {
    use std::fmt::Write as _;
    if !path.chars().any(char::is_control) {
        return path.to_owned();
    }
    let mut out = String::from('"');
    for c in path.chars() {
        match c {
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let mut buf = [0; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    let _ = write!(out, "\\{b:03o}");
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;
    use crate::remote::fake::FakeHost;

    const NOW: &str = "2026-11-10T12:00";

    fn db(fields: &[(&str, &str)]) -> Board {
        let mut db = Board::memory().unwrap();
        let f: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        db.write(|w| w.create("demo", State::Open, &f, NOW))
            .unwrap();
        db
    }

    fn planned(db: &Board, slug: &str, host: &FakeHost) -> Result<AbandonPlan, AbandonRefused> {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        plan(db, &layout, slug, host).unwrap()
    }

    /// RU-E-029, RU-E-024, RU-E-023 — a missing card, an epic and a merged PR
    /// are refused before any git call, the epic without a host call.
    #[test]
    fn ut_plan_refuses_before_any_git_call() {
        let host = FakeHost::default();
        let empty = db(&[]);
        assert!(matches!(
            planned(&empty, "nope", &host),
            Err(AbandonRefused::Card)
        ));
        let epic = db(&[("kind", "epic"), ("pr", "34")]);
        assert!(matches!(
            planned(&epic, "demo", &host),
            Err(AbandonRefused::Epic)
        ));
        assert!(host.calls().is_empty());
        "merged".clone_into(&mut host.0.borrow_mut().state);
        let merged = db(&[("pr", "34")]);
        assert!(matches!(
            planned(&merged, "demo", &host),
            Err(AbandonRefused::Merged(_))
        ));
    }

    /// Every refusal names its reason word.
    #[test]
    fn ut_refusal_reasons() {
        let git = || git::GitError {
            args: Vec::new(),
            code: Some(1),
            stderr: String::new(),
        };
        let err = || remote::Error::NotFound(String::new());
        let pr = ItemRef::from(34);
        let got = [
            AbandonRefused::Card.as_str(),
            AbandonRefused::Epic.as_str(),
            AbandonRefused::Merged(pr).as_str(),
            AbandonRefused::PrUnreadable(err()).as_str(),
            AbandonRefused::RemoteUnreadable(String::new()).as_str(),
            AbandonRefused::ClosePr(err()).as_str(),
            AbandonRefused::DeleteRemote(git()).as_str(),
            AbandonRefused::Local(CleanupRefusal::WorktreeRemoveFailed(git())).as_str(),
            AbandonRefused::Local(CleanupRefusal::BranchDeleteFailed(git())).as_str(),
        ];
        assert_eq!(
            got,
            [
                "card",
                "epic",
                "merged",
                "pr-unreadable",
                "remote-unreadable",
                "close-pr-failed",
                "remote-delete-failed",
                "worktree-remove-failed",
                "branch-delete-failed",
            ]
        );
    }

    /// RU-R-060 — a rename or copy record drops the old path that follows it.
    #[test]
    fn ut_uncommitted_drops_a_rename_source() {
        assert_eq!(
            uncommitted("R  b.txt\0a.txt\0?? c.txt\0"),
            ["b.txt", "c.txt"]
        );
        assert_eq!(
            uncommitted("C  b.txt\0a.txt\0?? c.txt\0"),
            ["b.txt", "c.txt"]
        );
        assert_eq!(
            uncommitted(" R b.txt\0a.txt\0?? c.txt\0"),
            ["b.txt", "c.txt"]
        );
    }

    /// RU-R-059 — spaces, quotes, backslashes, non-ASCII and a directory
    /// slash stay verbatim.
    #[test]
    fn ut_uncommitted_keeps_paths_plain() {
        assert_eq!(
            uncommitted("?? s p.txt\0?? ü.txt\0?? d/\0 M q\"b\\.txt\0"),
            ["s p.txt", "ü.txt", "d/", "q\"b\\.txt"]
        );
    }

    /// RU-E-030 — a control character puts the path in git's quoted form.
    #[test]
    fn ut_display_quotes_control_characters() {
        assert_eq!(display("n\nl.txt"), "\"n\\nl.txt\"");
        assert_eq!(display("a\u{1}b"), "\"a\\001b\"");
        assert_eq!(display("t\tü\"x"), "\"t\\tü\\\"x\"");
        assert_eq!(display("a\u{85}b"), "\"a\\302\\205b\"");
    }
}
