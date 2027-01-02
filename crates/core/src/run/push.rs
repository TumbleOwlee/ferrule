//! `pr push`: a stage's verified commit pushed once the push-level steps
//! pass on it, the push logged and the draft PR opened or updated.

use crate::card::board;
use crate::card::entry::Entry;
use crate::card::typed::Name;
use std::path::Path;

use crate::git;
use crate::pr::publish::{Error, Run, Sync};
use crate::refusal::Refusal;
use crate::remote;
use crate::run::diverged::{Remote, remote_head};
use crate::run::gauntlet::{self, Outcome, Scope};

/// Why `pr push` pushed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushRefused {
    /// The run's branch is the main branch.
    Main,
    /// The card has no branch.
    NoBranch,
    /// The worktree's head is no stage's verified commit: the mismatch.
    Sha(String),
    /// The worktree holds changes no commit has.
    Dirty,
    /// The remote head is not an ancestor of the local head.
    Diverged(crate::run::diverged::Diverged),
    /// After a rebase, origin's branch is not the head ferrule last pushed:
    /// its short sha (`none` when absent) and the one ferrule pushed.
    Lease {
        /// The remote head's short sha, or `none`.
        remote: String,
        /// The head ferrule last pushed, when it pushed one.
        pushed: Option<String>,
    },
    /// A rebase is in progress in the worktree.
    Rebasing,
    /// The run's worktree is not on the run's branch: that branch.
    OffBranch(String),
    /// A push-level step did not pass: its outcome.
    Gauntlet(Outcome),
    /// `git push` failed.
    Push(git::GitError),
}

/// The fix when `git push` to origin fails.
pub const PUSH_HINT: &str =
    "git push to origin failed (network, auth or a rejected update); retry once, then ask the user";

impl PushRefused {
    /// The `push=refused` line.
    #[must_use]
    pub fn refusal(&self) -> Refusal {
        match self {
            PushRefused::Main => {
                Refusal::new("push", "main").hint("push from a branch other than main")
            }
            PushRefused::NoBranch => Refusal::new("push", "branch")
                .hint("approve gate2 first: ferrule gate approve <slug> gate2"),
            PushRefused::Sha(m) => Refusal::new("push", "sha")
                .field("mismatch", m)
                .hint("push a stage's last commit= on the run's branch: ferrule stage verify"),
            PushRefused::Diverged(d) => Refusal::new("push", "diverged")
                .field("local", &d.local)
                .field("remote", &d.remote)
                .hint(format!("the remote branch holds commits the local one lacks: in a run, rebase it with ferrule run rebase <slug> --onto {} or merge it with ferrule run merge <slug> --base {}, or resolve it outside ferrule; never force-push by hand", d.remote, d.remote)),
            PushRefused::Lease { remote, pushed } => Refusal::new("push", "lease")
                .field("remote", remote)
                .field("pushed", pushed.as_deref().unwrap_or("none"))
                .hint("origin's branch moved since ferrule last pushed it: someone else pushed; ask the user, never force-push by hand"),
            PushRefused::Rebasing => Refusal::new("push", "rebasing").hint(
                "a rebase is in progress in the worktree: resolve and GIT_EDITOR=true git rebase --continue, then ferrule run rebase <slug>; or git rebase --abort",
            ),
            PushRefused::OffBranch(b) => Refusal::new("push", "off-branch")
                .field("want", b)
                .hint(format!("check out {b} in the run's worktree, then push again")),
            PushRefused::Dirty => Refusal::new("push", "dirty")
                .hint("commit the changes through `ferrule stage commit`, then push again"),
            PushRefused::Gauntlet(outcome) => match outcome {
                Outcome::Fail {
                    step,
                    sha,
                    timeout,
                    log,
                } => {
                    let r = Refusal::new("push", "gauntlet")
                        .field("step", step)
                        .field("sha", sha);
                    let r = if *timeout {
                        r.field("timeout", "yes")
                    } else {
                        r
                    };
                    r.field("log", log.display())
                        .hint("fix the failing step, commit, push again")
                }
                other => other.refusal("push").unwrap_or_else(|| {
                    Refusal::new("push", "gauntlet")
                        .hint("fix the failing step, commit, push again")
                }),
            },
            PushRefused::Push(e) => Refusal::new("push", "push")
                .detail(&e.stderr)
                .hint(PUSH_HINT),
        }
    }
}

impl std::fmt::Display for PushRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.refusal())
    }
}

/// What `pr push` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pushed {
    /// The pushed commit's short sha.
    pub sha: String,
    /// The push-level steps' pass was cached.
    pub cached: bool,
    /// The push was the leased force-push after a rebase.
    pub forced: bool,
    /// The push level selected no configured step.
    pub no_step: bool,
    /// What happened to the PR body.
    pub body: Body,
}

impl Pushed {
    /// The PR was not updated or opened, and the command fails. The branch
    /// is pushed all the same.
    #[must_use]
    pub fn failed(&self) -> bool {
        matches!(self.body, Body::Synced(Sync::Failed(_)))
    }
}

/// What a push did to the draft PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// The PR's update, or `Sync::Failed` when the PR could not be opened.
    Synced(Sync),
    /// The first push opened PR `n` (or adopted the branch's open one).
    Opened(u64),
    /// The first push's text was refused. No PR was opened.
    Refused(Refusal),
    /// The host has no PR edit in ferrule.
    Unsupported {
        /// The host's name.
        host: &'static str,
    },
}

impl std::fmt::Display for Pushed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let checks = if self.no_step { "none" } else { "fast" };
        write!(f, "push=done sha={} checks={checks}", self.sha)?;
        if self.cached {
            f.write_str(" cached")?;
        }
        if self.forced {
            f.write_str(" forced")?;
        }
        match &self.body {
            Body::Synced(sync) => write!(f, " {sync}"),
            Body::Opened(n) => write!(f, " pr-body=opened pr={n}"),
            Body::Refused(r) => write!(f, " {r}"),
            Body::Unsupported { host } => write!(
                f,
                " pr-body=unsupported host={host} hint=ferrule cannot open or edit a PR on {host} yet. Do it on {host} by hand with the text of ferrule pr body <slug> draft"
            ),
        }
    }
}

impl Run<'_> {
    /// After a rebase: `None` when origin's branch head is an ancestor of
    /// HEAD (no force needed). Otherwise the head ferrule last pushed (full
    /// sha, empty when none), once origin's branch is still at it or the
    /// check cannot complete.
    fn lease(&self, wt: &Path, branch: &str) -> Result<Result<Option<String>, PushRefused>, Error> {
        let remote = remote_head(wt, branch);
        if let Some(Remote::At(r)) = &remote
            && git::is_ancestor(wt, r, "HEAD")
        {
            return Ok(Ok(None));
        }
        let pushed = self
            .run
            .read(|r| r.reader().last_pushed(self.run.slug))?
            .and_then(|s| git::commit(wt, &s));
        let short = |sha: &str| git::short(wt, sha).unwrap_or_default();
        let moved = match remote {
            Some(Remote::At(r)) if Some(&r) != pushed.as_ref() => Some(short(&r)),
            Some(Remote::Missing) if pushed.is_some() => Some("none".to_owned()),
            _ => None,
        };
        Ok(match moved {
            Some(remote) => Err(PushRefused::Lease {
                remote,
                pushed: pushed.as_deref().map(short),
            }),
            None => Ok(Some(pushed.unwrap_or_default())),
        })
    }

    /// `head` is a stage's last verified commit or the run's recorded merge
    /// head.
    fn verified(&self, head: &str) -> Result<Result<(), PushRefused>, Error> {
        self.run.read(|run| {
            let r = run.reader();
            let mut stage = None;
            for card in run.stages()? {
                if card.commit.is_some_and(|c| board::same_commit(head, &c)) {
                    stage = Some(card.n);
                }
            }
            let merged = r
                .last_value(self.run.slug, Name::Merge)?
                .is_some_and(|m| board::same_commit(head, &m));
            match stage {
                Some(stage) => {
                    if let Err(m) = crate::run::sha_check(
                        r,
                        self.run.layout,
                        self.run.slug,
                        &format!("s{stage}"),
                        head,
                    )? {
                        return Ok(Err(PushRefused::Sha(m.as_str().to_owned())));
                    }
                }
                None if merged => {}
                None => return Ok(Err(PushRefused::Sha("card-commit".to_owned()))),
            }
            Ok(Ok(()))
        })
    }

    /// Pushes the worktree's head once it is a stage's verified commit or the
    /// run's recorded merge head and the push-level steps pass on it, logs the
    /// push, and updates the draft PR (the first push opens it).
    #[allow(
        clippy::redundant_closure_for_method_calls,
        reason = "a `RunRecord` method path does not compile as a read closure"
    )]
    pub fn push(&mut self) -> Result<Result<Pushed, PushRefused>, Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        let Some(branch) = self.run.read(|r| r.branch())? else {
            return Ok(Err(PushRefused::NoBranch));
        };
        if branch == self.config.main_branch {
            return Ok(Err(PushRefused::Main));
        }
        let wt = self.run.read(|r| r.worktree())?;
        if git::rebase_in_progress(&wt) {
            return Ok(Err(PushRefused::Rebasing));
        }
        if wt.is_dir() && git::branch(&wt).as_deref() != Some(branch.as_str()) {
            return Ok(Err(PushRefused::OffBranch(branch)));
        }
        if gauntlet::dirty(&wt) {
            return Ok(Err(PushRefused::Dirty));
        }
        let Some(head) = git::commit(&wt, "HEAD") else {
            return Ok(Err(PushRefused::Sha("missing".to_owned())));
        };
        if let Err(refused) = self.verified(&head)? {
            return Ok(Err(refused));
        }
        let lease = if self
            .run
            .read(|r| r.reader().rebased_since_push(self.run.slug))?
        {
            match self.lease(&wt, &branch)? {
                Ok(lease) => lease,
                Err(refused) => return Ok(Err(refused)),
            }
        } else if let Some(d) = crate::run::diverged::check(&wt, &branch) {
            return Ok(Err(PushRefused::Diverged(d)));
        } else {
            None
        };
        let forced = lease.is_some();
        let outcome = gauntlet::run(
            self.run.db,
            self.run.layout,
            self.config,
            self.run.slug,
            Scope::Push { stage: None },
            false,
            self.run.now,
        )
        .map_err(Error::Checks)?;
        let Outcome::Pass {
            sha,
            cached,
            no_step,
            ..
        } = outcome
        else {
            return Ok(Err(PushRefused::Gauntlet(outcome)));
        };
        let pushed = if let Some(lease) = &lease {
            let leased = format!("--force-with-lease=refs/heads/{branch}:{lease}");
            git::run(&wt, &["push", "-q", &leased, "-u", "origin", &branch])
        } else {
            git::run(&wt, &["push", "-q", "-u", "origin", &branch])
        };
        if let Err(e) = pushed {
            return Ok(Err(PushRefused::Push(e)));
        }
        self.run.log(&Entry::Pushed { sha: sha.clone() })?;
        let body = self.update_pr()?;
        Ok(Ok(Pushed {
            sha,
            cached,
            forced,
            no_step,
            body,
        }))
    }

    /// Updates or opens the PR of the pushed branch. A failure with a
    /// refusal is part of the push's answer, since the branch is pushed.
    fn update_pr(&mut self) -> Result<Body, Error> {
        let done = match self.sync_body() {
            Ok(Some(sync)) => Ok(Body::Synced(sync)),
            Ok(None) => self.open_pr().map(|(n, _)| Body::Opened(n)),
            Err(e) => Err(e),
        };
        done.or_else(|e| match e {
            Error::Remote(remote::Error::Unsupported { host, .. }) => {
                Ok(Body::Unsupported { host })
            }
            Error::Body(ref b) if let Some(r) = b.text_refusal("pr-body") => Ok(Body::Refused(r)),
            e => match e.refusal("pr-body") {
                Some(r) => Ok(Body::Synced(Sync::Failed(r.failed()))),
                None => Err(e),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GW-R-156 — a push whose level selected no step prints `checks=none`.
    #[test]
    fn ut_pushed_says_checks_none() {
        let pushed = Pushed {
            sha: "abc".into(),
            cached: false,
            forced: false,
            no_step: true,
            body: Body::Opened(3),
        };
        assert_eq!(
            pushed.to_string(),
            "push=done sha=abc checks=none pr-body=opened pr=3"
        );
    }

    /// GW-R-181, GW-E-077, GW-E-078 — a failed update says why and fails
    /// the command. A refused first text and an unsupported host do not.
    #[test]
    fn ut_pushed_says_what_happened_to_the_pr() {
        let refusal = || Refusal::new("pr-body", "host").hint("h");
        let cases = [
            (
                Body::Synced(Sync::Pushed),
                "pr-body=pushed".to_owned(),
                false,
            ),
            (Body::Opened(3), "pr-body=opened pr=3".to_owned(), false),
            (
                Body::Synced(Sync::Failed(refusal().failed())),
                "pr-body=failed reason=host hint=h".to_owned(),
                true,
            ),
            (
                Body::Refused(refusal()),
                "pr-body=refused reason=host hint=h".to_owned(),
                false,
            ),
            (
                Body::Unsupported { host: "Bitbucket" },
                "pr-body=unsupported host=Bitbucket hint=ferrule cannot open or edit a PR on \
                 Bitbucket yet. Do it on Bitbucket by hand with the text of ferrule pr body \
                 <slug> draft"
                    .to_owned(),
                false,
            ),
        ];
        for (body, line, failed) in cases {
            let pushed = Pushed {
                sha: "abc".into(),
                cached: false,
                forced: false,
                no_step: false,
                body,
            };
            assert_eq!(
                pushed.to_string(),
                format!("push=done sha=abc checks=fast {line}")
            );
            assert_eq!(pushed.failed(), failed, "{line}");
        }
    }
}
