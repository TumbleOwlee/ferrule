//! The log lines ferrule writes, one variant per event it logs itself.

use std::fmt;

use crate::card::board::State;
use crate::card::typed::{Grant, Name, PrState, Review};
use crate::card::vocab;
use crate::remote::ItemRef;
use crate::run::check;
use crate::run::gate::Gate;
use crate::run::testproof::Skipped;
use crate::run::tier::{Promotion, ReviewPoint, Tier};

/// What a `stop` line on the parent stops for. `Approval(Gate::Stage)` is
/// stored as `stop kind=stage`, every other gate as
/// `stop kind=approval gate=<gate>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopKind {
    /// An agent's question for the user.
    Question {
        /// The agent, as given to `ferrule prompt render --agent`.
        agent: Option<String>,
        /// How many questions were shown.
        count: usize,
        /// How many `(user)` decisions there were before the answers.
        user: usize,
    },
    /// A stage that cannot go on.
    Blocked,
    /// A gate's approval.
    Approval(Gate),
}

/// One line to log: its event and words, typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// `spawn`: an agent was started.
    Spawn {
        /// The agent's name.
        agent: &'static str,
    },
    /// `test-red`: a test failed as the stage's proof.
    TestRed {
        /// The test's name.
        test: String,
        /// What was changed to make the test fail.
        mutation: Option<String>,
    },
    /// `test-pins`: a test pins behavior that already exists.
    TestPins {
        /// The test's name.
        test: String,
        /// What the test pins.
        why: String,
    },
    /// `test-replaced`: a removed or rewritten test has a replacement.
    TestReplaced {
        /// The test that is gone.
        old: String,
        /// The test that takes its place.
        new: String,
    },
    /// `commit=`: the stage's commit.
    Commit {
        /// The commit's sha.
        sha: String,
    },
    /// `files-outside=`: the commit touches a file the stage does not list.
    FilesOutside {
        /// The file's path.
        path: String,
    },
    /// `test-checks=skipped`: the commit's test checks did not apply.
    TestChecksSkipped(Skipped),
    /// `auto=yes`: the stage goes on without a stop.
    Auto,
    /// `stop=`: the stage stops for the user.
    StageStop {
        /// The number of the rule that stops it.
        rule: u8,
    },
    /// `tier=`: how the stage is reviewed.
    Tier {
        /// The tier that applies.
        tier: Tier,
        /// Why it differs from the planned tier.
        promoted: Option<Promotion>,
        /// The review point after the stage.
        point: ReviewPoint,
    },
    /// `stop`: the run stops for the user.
    Stop(StopKind),
    /// `spec-rev=`: the spec revision the user approved.
    SpecRev(u32),
    /// `arch-rev=`: the architecture revision the user approved.
    ArchRev(u32),
    /// `causes=`: how many causes of a bug were listed before one was tested.
    Causes(usize),
    /// `decisions-seen=`: how many decision lines the user was shown.
    DecisionsSeen(usize),
    /// `pr=`: the PR's state.
    Pr(PrState),
    /// `gauntlet=pass`: the full gauntlet passed.
    GauntletPass {
        /// The line coverage. `?` when no step measures it.
        cov: String,
        /// The commit it ran on.
        sha: String,
    },
    /// `gauntlet=fail`: a gauntlet step failed.
    GauntletFail {
        /// The name of the step that failed.
        step: String,
        /// The commit it ran on.
        sha: String,
        /// The step ran out of time.
        timeout: bool,
    },
    /// `pushed=`: a commit was pushed.
    Pushed {
        /// The commit's sha.
        sha: String,
    },
    /// `rebase=`: the branch was rebased.
    Rebase {
        /// The head after the rebase.
        head: String,
        /// The base it was rebased onto.
        base: String,
        /// The head before the rebase.
        from: String,
    },
    /// `merge=`: the base was merged into the branch.
    Merge {
        /// The head after the merge.
        head: String,
        /// The base that was merged.
        base: String,
        /// The head before the merge.
        from: String,
    },
    /// `live-check=`: the run's live check was opened or closed.
    LiveCheck {
        /// Opened, not closed.
        open: bool,
    },
    /// `abandoned`: the user gave the run up.
    Abandoned,
    /// `design-check`: what a design check came to.
    DesignCheck(check::Logged),
    /// `replan`: a re-plan was started.
    Replan {
        /// The first stage re-planned.
        from: u32,
    },
    /// `replan=`: the new plan was approved.
    ReplanApproved(Grant),
    /// `findings`: `None` for a clean review.
    PlanReview {
        /// The number of blocking findings. `None` for a clean review.
        findings: Option<u64>,
        /// Which plan review this is, from 1.
        round: usize,
        /// The number of minor findings.
        minors: u64,
    },
    /// `approved=`: the user approved a gate.
    Approved(Gate),
    /// `review=`: a stage, batch or branch review.
    Review {
        /// The review's result.
        result: Review<'static>,
        /// What was reviewed, when it is not the card's own stage.
        scope: Option<&'static str>,
        /// Which review of this scope it is, from 1.
        round: Option<usize>,
        /// The number of minor findings.
        minors: u64,
        /// The stage still open when it was reported.
        stage: Option<u32>,
    },
    /// `rebuild`: the board was recreated from the hosts and git.
    Rebuild,
    /// `follow-ups=`: the follow-up issues filed.
    FollowUps(Vec<ItemRef>),
    /// `posted=`: a comment or an issue was posted.
    Posted {
        /// What was posted: `comment`, `follow-up` or `split`.
        what: &'static str,
        /// The issue commented on or filed.
        issue: ItemRef,
        /// The hash of the posted text.
        sum: Option<String>,
        /// The follow-up's number.
        k: Option<u32>,
    },
    /// `ci=`: what the PR's checks came to.
    Ci {
        /// The host's exit code. `0` is green.
        code: String,
    },
    /// `blocked-start`: the user approved a slice with open blockers.
    BlockedStart {
        /// The open blockers.
        blockers: String,
    },
    /// `feedback=`: review threads were fetched from the PR.
    Feedback {
        /// The number of threads.
        count: usize,
    },
    /// `spec-delta … retired`: a spec entry was added and retired in the same run.
    SpecRetired {
        /// The entry's ID.
        id: String,
        /// Where the change comes from.
        origin: String,
    },
    /// `moved=`: the card changed its state.
    Moved(State),
}

impl Entry {
    /// The event and its arguments, in the vocabulary's order, as the board
    /// checks them. `--` leads a free text.
    #[allow(clippy::too_many_lines)]
    pub(super) fn words(&self) -> (String, Vec<String>) {
        let bare = |name: Name| (name.stored().to_owned(), Vec::new());
        match self {
            Entry::Spawn { agent } => ("spawn".to_owned(), vec![pair("agent", agent)]),
            Entry::TestRed { test, mutation } => {
                let mut args = vec![pair("test", test)];
                args.extend(mutation.as_ref().map(|m| pair("mutation", m)));
                (Name::TestRed.stored().to_owned(), args)
            }
            Entry::TestPins { test, why } => (
                Name::TestPins.stored().to_owned(),
                vec![pair("test", test), "--".to_owned(), why.clone()],
            ),
            Entry::TestReplaced { old, new } => (
                Name::TestReplaced.stored().to_owned(),
                vec![pair("old", old), pair("new", new)],
            ),
            Entry::Commit { sha } => valued(Name::Commit.stored(), sha),
            Entry::FilesOutside { path } => valued("files-outside=", path),
            Entry::TestChecksSkipped(skipped) => {
                let args = match skipped {
                    Skipped::NoCommand => vec![pair("reason", "no-command")],
                    Skipped::NoDetection(prefixes) => {
                        let mut args = vec![pair("reason", "no-detection")];
                        if !prefixes.is_empty() {
                            args.push(pair("prefixes", &prefixes.join(",")));
                        }
                        args
                    }
                };
                (pair("test-checks", "skipped"), args)
            }
            Entry::Auto => valued(Name::Auto.stored(), "yes"),
            Entry::StageStop { rule } => valued(Name::StageStop.stored(), rule),
            Entry::Tier {
                tier,
                point,
                promoted,
            } => {
                let review = match point {
                    ReviewPoint::Stage(_) => "stage",
                    ReviewPoint::Batch(_) => "batch",
                    ReviewPoint::None => "none",
                };
                let mut args = vec![pair("review", review)];
                args.extend(promoted.map(|p| pair("promoted", p.as_str())));
                ([Name::Tier.stored(), tier.as_str()].concat(), args)
            }
            Entry::Stop(kind) => {
                let args = match kind {
                    StopKind::Question { agent, count, user } => {
                        let mut args = vec![pair("kind", "question")];
                        args.extend(agent.as_ref().map(|a| pair("agent", a)));
                        args.push(pair("count", &count.to_string()));
                        args.push(pair("user", &user.to_string()));
                        args
                    }
                    StopKind::Blocked => vec![pair("kind", "blocked")],
                    StopKind::Approval(Gate::Stage) => vec![pair("kind", "stage")],
                    StopKind::Approval(gate) => {
                        vec![pair("kind", "approval"), pair("gate", gate.as_str())]
                    }
                };
                (Name::Stop.stored().to_owned(), args)
            }
            Entry::SpecRev(rev) => valued(Name::SpecRev.stored(), rev),
            Entry::ArchRev(rev) => valued(Name::ArchRev.stored(), rev),
            Entry::Causes(n) => valued(Name::Causes.stored(), n),
            Entry::DecisionsSeen(lines) => valued(Name::DecisionsSeen.stored(), lines),
            Entry::Pr(state) => valued(
                Name::Pr.stored(),
                match state {
                    PrState::Draft => "draft",
                    PrState::Ready => "ready",
                },
            ),
            Entry::GauntletPass { cov, sha } => (
                [Name::Gauntlet.stored(), "pass"].concat(),
                vec![pair("cov", cov), pair("sha", sha)],
            ),
            Entry::GauntletFail { step, sha, timeout } => {
                let mut args = vec![pair("sha", sha), pair("step", step)];
                if *timeout {
                    args.push(pair("reason", "timeout"));
                }
                ([Name::Gauntlet.stored(), "fail"].concat(), args)
            }
            Entry::Pushed { sha } => valued(Name::Pushed.stored(), sha),
            Entry::Rebase { head, base, from } => (
                [Name::Rebase.stored(), head].concat(),
                vec![pair("base", base), pair("from", from)],
            ),
            Entry::Merge { head, base, from } => (
                [Name::Merge.stored(), head].concat(),
                vec![pair("base", base), pair("from", from)],
            ),
            Entry::LiveCheck { open } => valued(
                Name::LiveCheck.stored(),
                if *open { "open" } else { "closed" },
            ),
            Entry::Abandoned => bare(Name::Abandoned),
            Entry::DesignCheck(logged) => (Name::DesignCheck.stored().to_owned(), logged.args()),
            Entry::Replan { from } => (
                Name::Replan.stored().to_owned(),
                vec![pair("from", &format!("s{from}"))],
            ),
            Entry::ReplanApproved(grant) => valued(
                Name::ReplanApproved.stored(),
                match grant {
                    Grant::Approved => "approved",
                    Grant::PreAuthorized => "pre-authorized",
                },
            ),
            Entry::PlanReview {
                findings,
                round,
                minors,
            } => {
                let name = Name::PlanReview.stored();
                let round = pair("round", &round.to_string());
                let (event, mut args) = match findings {
                    Some(count) => (
                        [name, "findings"].concat(),
                        vec![pair("count", &count.to_string()), round],
                    ),
                    None => ([name, "clean"].concat(), vec![round]),
                };
                if *minors > 0 && findings.is_none_or(|count| count == 0) {
                    args.push(pair("minors", &minors.to_string()));
                }
                (event, args)
            }
            Entry::Approved(gate) => valued(Name::Approved.stored(), gate.as_str()),
            Entry::Review {
                result,
                scope,
                stage,
                round,
                minors,
            } => {
                let mut args: Vec<String> = scope.map(|s| pair("scope", s)).into_iter().collect();
                args.extend(stage.map(|n| pair("stage", &format!("s{n}"))));
                if *minors > 0 {
                    args.push(pair("minors", &minors.to_string()));
                }
                args.extend(round.map(|k| pair("round", &k.to_string())));
                ([Name::Review.stored(), &result.to_string()].concat(), args)
            }
            Entry::Rebuild => ("rebuild".to_owned(), vec![pair("reason", "board-missing")]),
            Entry::FollowUps(issues) => {
                let list: Vec<String> = issues.iter().map(ToString::to_string).collect();
                valued("follow-ups=", format!("[{}]", list.join(",")))
            }
            Entry::Posted {
                what,
                issue,
                sum,
                k,
            } => {
                let mut args = vec![pair("issue", &issue.to_string())];
                args.extend(sum.as_ref().map(|s| pair("sum", s)));
                args.extend(k.map(|k| pair("k", &k.to_string())));
                ([Name::Posted.stored(), what].concat(), args)
            }
            Entry::Ci { code } => valued(Name::Ci.stored(), code),
            Entry::BlockedStart { blockers } => (
                Name::BlockedStart.stored().to_owned(),
                vec!["--".to_owned(), blockers.clone()],
            ),
            Entry::Feedback { count } => valued("feedback=", count),
            Entry::SpecRetired { id, origin } => (
                Name::SpecDelta.stored().to_owned(),
                vec![
                    id.clone(),
                    "added".to_owned(),
                    pair("origin", origin),
                    "--".to_owned(),
                    "retired".to_owned(),
                ],
            ),
            Entry::Moved(state) => valued("moved=", state),
        }
    }
}

/// A `key`'s word.
fn pair(key: &str, value: &str) -> String {
    [key, value].join("=")
}

/// A valued event without arguments. `name` ends in its `=`.
fn valued(name: &str, value: impl fmt::Display) -> (String, Vec<String>) {
    (format!("{name}{value}"), Vec::new())
}

impl check::Logged {
    /// `["scope=<scope>", "findings=<n>", "changed=<n>"]`, or for a round
    /// event `["scope=<scope>", "findings=<n>", "fixed=<n>", "round=<k>"]`.
    #[must_use]
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            pair("scope", self.check.scope()),
            pair("findings", &self.findings.to_string()),
        ];
        match self.round {
            Some(k) => {
                args.push(pair("fixed", &self.fixed.to_string()));
                args.push(pair("round", &k.to_string()));
            }
            None => args.push(pair("changed", &self.changed.to_string())),
        }
        args
    }
}

/// The body as stored: the event and its arguments, without the `--`.
impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (event, args) = self.words();
        match event.split_once('=') {
            Some((name, value)) => f.write_str(&pair(name, &vocab::quoted(value)))?,
            None => f.write_str(&event)?,
        }
        let mut text = false;
        for a in &args {
            if !text && a == "--" {
                text = true;
                continue;
            }
            match a.split_once('=') {
                Some((key, value)) if !text => {
                    write!(f, " {}", pair(key, &vocab::quoted(value)))?;
                }
                _ => write!(f, " {a}")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::check::{Check, Logged};
    use crate::store::Board;

    fn review(
        result: Review<'static>,
        scope: Option<&'static str>,
        round: Option<usize>,
        minors: u64,
    ) -> Entry {
        Entry::Review {
            result,
            scope,
            stage: None,
            round,
            minors,
        }
    }

    fn plan_review(findings: Option<u64>, round: usize, minors: u64) -> Entry {
        Entry::PlanReview {
            findings,
            round,
            minors,
        }
    }

    fn posted(what: &'static str, sum: Option<&str>, k: Option<u32>) -> Entry {
        Entry::Posted {
            what,
            issue: ItemRef::Number(4),
            sum: sum.map(str::to_owned),
            k,
        }
    }

    fn stage_lines() -> Vec<(Entry, &'static str)> {
        let t = || "t_one".to_owned();
        vec![
            (Entry::Spawn { agent: "impl" }, "spawn agent=impl"),
            (
                Entry::TestRed {
                    test: t(),
                    mutation: None,
                },
                "test-red test=t_one",
            ),
            (
                Entry::TestRed {
                    test: t(),
                    mutation: Some("drop the check".to_owned()),
                },
                "test-red test=t_one mutation=\"drop the check\"",
            ),
            (
                Entry::TestPins {
                    test: t(),
                    why: "the old order".to_owned(),
                },
                "test-pins test=t_one the old order",
            ),
            (
                Entry::TestReplaced {
                    old: t(),
                    new: "t_two".to_owned(),
                },
                "test-replaced old=t_one new=t_two",
            ),
            (
                Entry::Commit {
                    sha: "abc".to_owned(),
                },
                "commit=abc",
            ),
            (
                Entry::FilesOutside {
                    path: "a b.rs".to_owned(),
                },
                "files-outside=\"a b.rs\"",
            ),
            (
                Entry::TestChecksSkipped(Skipped::NoCommand),
                "test-checks=skipped reason=no-command",
            ),
            (
                Entry::TestChecksSkipped(Skipped::NoDetection(Vec::new())),
                "test-checks=skipped reason=no-detection",
            ),
            (
                Entry::TestChecksSkipped(Skipped::NoDetection(vec![
                    "a".to_owned(),
                    "b".to_owned(),
                ])),
                "test-checks=skipped reason=no-detection prefixes=a,b",
            ),
            (Entry::Auto, "auto=yes"),
            (Entry::StageStop { rule: 5 }, "stop=5"),
            (
                Entry::Tier {
                    tier: Tier::Batched,
                    point: ReviewPoint::None,
                    promoted: None,
                },
                "tier=batched review=none",
            ),
            (
                Entry::Tier {
                    tier: Tier::Own,
                    point: ReviewPoint::Stage(2),
                    promoted: Some(Promotion::SpecChange),
                },
                "tier=own review=stage promoted=spec-change",
            ),
            (Entry::Moved(State::InReview), "moved=inreview"),
        ]
    }

    #[allow(clippy::too_many_lines)]
    fn run_lines() -> Vec<(Entry, &'static str)> {
        let check = |changed, fixed, round| {
            Entry::DesignCheck(Logged {
                check: Check::ZoomOut,
                findings: 3,
                changed,
                fixed,
                round,
            })
        };
        let s = str::to_owned;
        vec![
            (
                Entry::Stop(StopKind::Question {
                    agent: Some("fe-author".to_owned()),
                    count: 2,
                    user: 1,
                }),
                "stop kind=question agent=fe-author count=2 user=1",
            ),
            (Entry::Stop(StopKind::Blocked), "stop kind=blocked"),
            (
                Entry::Stop(StopKind::Approval(Gate::Stage)),
                "stop kind=stage",
            ),
            (
                Entry::Stop(StopKind::Approval(Gate::Gate2)),
                "stop kind=approval gate=gate2",
            ),
            (Entry::SpecRev(2), "spec-rev=2"),
            (Entry::ArchRev(3), "arch-rev=3"),
            (Entry::Causes(4), "causes=4"),
            (Entry::DecisionsSeen(7), "decisions-seen=7"),
            (Entry::Pr(PrState::Draft), "pr=draft"),
            (Entry::Pr(PrState::Ready), "pr=ready"),
            (
                Entry::GauntletPass {
                    cov: s("?"),
                    sha: s("abc"),
                },
                "gauntlet=pass cov=? sha=abc",
            ),
            (
                Entry::GauntletFail {
                    step: s("test"),
                    sha: s("abc"),
                    timeout: false,
                },
                "gauntlet=fail sha=abc step=test",
            ),
            (
                Entry::GauntletFail {
                    step: s("test"),
                    sha: s("abc"),
                    timeout: true,
                },
                "gauntlet=fail sha=abc step=test reason=timeout",
            ),
            (Entry::Pushed { sha: s("abc") }, "pushed=abc"),
            (
                Entry::Rebase {
                    head: s("c"),
                    base: s("origin/main"),
                    from: s("a"),
                },
                "rebase=c base=origin/main from=a",
            ),
            (
                Entry::Merge {
                    head: s("c"),
                    base: s("origin/main"),
                    from: s("a"),
                },
                "merge=c base=origin/main from=a",
            ),
            (Entry::LiveCheck { open: true }, "live-check=open"),
            (Entry::LiveCheck { open: false }, "live-check=closed"),
            (Entry::Abandoned, "abandoned"),
            (
                check(1, 0, None),
                "design-check scope=zoom-out findings=3 changed=1",
            ),
            (
                check(0, 2, Some(1)),
                "design-check scope=zoom-out findings=3 fixed=2 round=1",
            ),
            (Entry::Replan { from: 2 }, "replan from=s2"),
            (Entry::ReplanApproved(Grant::Approved), "replan=approved"),
            (
                Entry::ReplanApproved(Grant::PreAuthorized),
                "replan=pre-authorized",
            ),
            (plan_review(None, 3, 0), "plan-review=clean round=3"),
            (
                plan_review(None, 1, 2),
                "plan-review=clean round=1 minors=2",
            ),
            (
                plan_review(Some(3), 2, 1),
                "plan-review=findings count=3 round=2",
            ),
            (
                plan_review(Some(0), 1, 2),
                "plan-review=findings count=0 round=1 minors=2",
            ),
            (Entry::Approved(Gate::Gate1), "approved=gate1"),
            (review(Review::Clean, None, None, 0), "review=clean"),
            (
                review(Review::Clean, Some("batch"), None, 1),
                "review=clean scope=batch minors=1",
            ),
            (
                review(Review::Open(2), Some("stage"), Some(1), 0),
                "review=2-open scope=stage round=1",
            ),
            (
                review(Review::Resolved(1), None, None, 0),
                "review=1-resolved",
            ),
            (
                review(Review::Other("03-resolved"), None, None, 0),
                "review=03-resolved",
            ),
            (Entry::Rebuild, "rebuild reason=board-missing"),
            (
                Entry::FollowUps(vec![ItemRef::Number(1), ItemRef::Number(2)]),
                "follow-ups=[1,2]",
            ),
            (
                posted("comment", Some("ff"), None),
                "posted=comment issue=4 sum=ff",
            ),
            (
                posted("follow-up", None, Some(2)),
                "posted=follow-up issue=4 k=2",
            ),
            (Entry::Ci { code: s("0") }, "ci=0"),
            (
                Entry::BlockedStart {
                    blockers: s("#3, #4"),
                },
                "blocked-start #3, #4",
            ),
            (Entry::Feedback { count: 2 }, "feedback=2"),
            (
                Entry::SpecRetired {
                    id: s("MB-R-001"),
                    origin: s("user"),
                },
                "spec-delta MB-R-001 added origin=user retired",
            ),
        ]
    }

    /// Every entry passes the vocabulary on its card, stores its line, and
    /// prints the body it stores.
    #[test]
    fn ut_every_entry_stores_its_line() {
        let mut db = Board::memory().unwrap();
        for card in ["r", "r.s1"] {
            crate::card::board::testing::create(&mut db, card, State::Open, &[], "t").unwrap();
        }
        for (card, lines) in [("r.s1", stage_lines()), ("r", run_lines())] {
            for (entry, want) in lines {
                crate::card::board::testing::record(&mut db, card, &entry, "t").unwrap();
                let body: String = db
                    .raw()
                    .query_row(
                        "SELECT body FROM events ORDER BY id DESC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(body, want);
                assert_eq!(entry.to_string(), want);
            }
        }
    }
}
