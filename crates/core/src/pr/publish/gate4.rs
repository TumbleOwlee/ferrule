//! Gate 4: the PR made ready with the follow-ups filed, and its checks
//! waited for.

use super::{Action, Error, Filed, Form, ItemRef, Refusal, Run, Target, body, git, remote, spec};
use crate::artifacts::Artifact;
use crate::card::entry::Entry;
use crate::card::typed::PrState;

/// Why `pr publish` did not mark the PR ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishRefused {
    /// Gate 4 is not approved: the run card has no `gate4` date.
    Gate4,
    /// Unresolved review threads: their count.
    Threads(usize),
    /// Fixed IDs another run landed on main meanwhile.
    Collide(Vec<String>),
    /// Main could not be fetched, or the branch shares no history with it.
    CollisionsUnknown,
    /// The full body's text was refused, or it is too large:
    /// `body::Error::refusal("publish")`.
    Body(Refusal),
}

impl PublishRefused {
    /// The `publish=refused` line. A refused body text exits 3.
    #[must_use]
    pub fn refusal(&self) -> Refusal {
        match self {
            PublishRefused::Gate4 => Refusal::new("publish", "gate4")
                .hint("approve gate4 first: ferrule gate approve <slug> gate4"),
            PublishRefused::Threads(n) => Refusal::new("publish", "threads")
                .field("threads", n)
                .hint("resolve the open threads: ferrule guide show feedback"),
            PublishRefused::Collide(ids) => Refusal::new("publish", "collide")
                .field("ids", ids.join(","))
                .hint("renumber the colliding IDs on the branch, push, publish again"),
            PublishRefused::CollisionsUnknown => Refusal::new("publish", "collisions-unknown")
                .hint(
                    "main could not be fetched or shares no history with the branch; \
                 ask the user to fix the remote, then publish again",
                ),
            PublishRefused::Body(r) => r.clone(),
        }
    }
}

impl std::fmt::Display for PublishRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.refusal())
    }
}

impl Run<'_> {
    /// Gate 4 approved (refused without its `gate4` date): checks the
    /// threads and the fixed IDs, replaces the draft's title and body with
    /// the full form, marks it ready, logs `pr=ready` and files the kept
    /// follow-ups (`None`: all of them). Rerun after a failure, a PR that
    /// is ready with `pr=ready` logged is left alone and a follow-up
    /// already filed is not filed again.
    pub fn publish(
        &mut self,
        keep: Option<&[u32]>,
    ) -> Result<Result<(u64, Vec<ItemRef>), PublishRefused>, Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        if self.run.read(|r| r.text("gate4"))?.is_none() {
            return Ok(Err(PublishRefused::Gate4));
        }
        let pr = match self.run.read(|r| r.pr())? {
            Some(n) => n,
            None => self.open_pr()?.0,
        };
        let pr_ref = ItemRef::Number(pr);
        let threads = self.hosts.code.threads(&pr_ref)?.threads.len();
        if threads > 0 {
            return Ok(Err(PublishRefused::Threads(threads)));
        }
        let wt = self.run.read(|r| r.worktree())?;
        let main = self.config.main_branch.clone();
        let fetched = git::ok(&wt, &["fetch", "-q", "origin", &main]);
        let hits = match spec::collisions(&wt, &format!("origin/{main}")) {
            Some(hits) if fetched => hits,
            _ => return Ok(Err(PublishRefused::CollisionsUnknown)),
        };
        if !hits.is_empty() {
            return Ok(Err(PublishRefused::Collide(hits)));
        }
        let rendered = match self.run.read(|r| {
            body::pr(
                r.reader(),
                self.run.layout,
                self.run.slug,
                Form::Full,
                &main,
            )
        }) {
            Ok(r) => r,
            Err(e) => match e.text_refusal("publish") {
                Some(r) => return Ok(Err(PublishRefused::Body(r))),
                None => return Err(e.into()),
            },
        };
        let logged = self.published()?;
        // Logged and ready, or merged or closed since: nothing to mark, the
        // follow-ups still to file.
        let ready = logged && {
            let s = self.hosts.code.status(&pr_ref)?;
            s.state != remote::PrState::Open || !s.draft
        };
        if !ready {
            let body = match rendered.fit(self.hosts.code.body_limit()) {
                Ok(body) => body,
                Err(e) => match e.refusal("publish") {
                    Some(r) => return Ok(Err(PublishRefused::Body(r))),
                    None => return Err(e.into()),
                },
            };
            self.hosts
                .code
                .edit(&pr_ref, Some(&rendered.title), &body)?;
            self.hosts.code.ready(&pr_ref)?;
        }
        if !logged {
            self.run.log(&Entry::Pr(PrState::Ready))?;
        }
        let mut filed = Vec::new();
        let mut new = false;
        for (k, _) in self.run.layout.run(self.run.slug).follow_ups() {
            if keep.is_some_and(|keep| !keep.contains(&k)) {
                continue;
            }
            let Filed::Issue(n, action) = self.post(Target::FollowUp(k), None)? else {
                continue;
            };
            new |= action != Action::Recorded;
            filed.push(n);
        }
        if new {
            self.run.log(&Entry::FollowUps(filed.clone()))?;
        }
        Ok(Ok((pr, filed)))
    }

    /// Waits for the PR's checks and what they came to. Their output is
    /// written to the run's ci.log.
    pub fn wait_ci(&self) -> Result<remote::Checks, Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        let pr = self.run.read(|r| r.pr())?.ok_or(Error::NoPr)?;
        let checks = self.hosts.code.checks_watch(&ItemRef::Number(pr))?;
        let path = self.run.layout.run(self.run.slug).path(Artifact::CiLog);
        std::fs::write(&path, &checks.raw).map_err(|source| Error::File { path, source })?;
        Ok(checks)
    }
}
