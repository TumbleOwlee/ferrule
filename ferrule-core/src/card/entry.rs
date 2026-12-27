//! The log lines ferrule writes, one variant per event it logs itself.

use std::fmt;

use crate::card::board::State;
use crate::card::typed::{Grant, Name, PrState, Review};
use crate::card::vocab;
use crate::remote::ItemRef;
use crate::run::check;
use crate::run::gate::Gate;
use crate::run::testproof::Skipped;
use crate::run::tier::{Promotion, Tier};

/// What a `stop` line on the parent stops for. `Approval(Gate::Stage)` is
/// stored as `stop kind=stage`, every other gate as
/// `stop kind=approval gate=<gate>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopKind {
    Question,
    Blocked,
    Approval(Gate),
}

/// One line to log: its event and words, typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Spawn {
        agent: &'static str,
    },
    TestRed {
        test: String,
        mutation: Option<String>,
    },
    TestPins {
        test: String,
        why: String,
    },
    TestReplaced {
        old: String,
        new: String,
    },
    Commit {
        sha: String,
    },
    FilesOutside {
        path: String,
    },
    TestChecksSkipped(Skipped),
    Auto,
    StageStop {
        rule: u8,
    },
    Tier {
        tier: Tier,
        promoted: Option<Promotion>,
    },
    Stop(StopKind),
    SpecRev(u32),
    ArchRev(u32),
    DecisionsSeen(usize),
    Pr(PrState),
    GauntletPass {
        cov: String,
        sha: String,
    },
    GauntletFail {
        step: String,
        sha: String,
        timeout: bool,
    },
    Pushed {
        sha: String,
    },
    Rebase {
        head: String,
        base: String,
        from: String,
    },
    Merge {
        head: String,
        base: String,
        from: String,
    },
    LiveCheck {
        open: bool,
    },
    Abandoned,
    DesignCheck(check::Logged),
    Replan {
        from: u32,
    },
    ReplanApproved(Grant),
    /// `findings`: `None` for a clean review.
    PlanReview {
        findings: Option<u64>,
        round: usize,
        minors: u64,
    },
    Approved(Gate),
    Review {
        result: Review<'static>,
        scope: Option<&'static str>,
        round: Option<usize>,
        minors: u64,
    },
    Rebuild,
    FollowUps(Vec<ItemRef>),
    Posted {
        what: &'static str,
        issue: ItemRef,
        sum: Option<String>,
        k: Option<u32>,
    },
    Ci {
        code: String,
    },
    BlockedStart {
        blockers: String,
    },
    Feedback {
        count: usize,
    },
    SpecRetired {
        id: String,
        origin: String,
    },
    Moved(State),
}

impl Entry {
    /// The event and its arguments, in the vocabulary's order, as the board
    /// checks them; `--` leads a free text.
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
            Entry::Tier { tier, promoted } => (
                [Name::Tier.stored(), tier.as_str()].concat(),
                promoted
                    .map(|p| pair("promoted", p.as_str()))
                    .into_iter()
                    .collect(),
            ),
            Entry::Stop(kind) => {
                let args = match kind {
                    StopKind::Question => vec![pair("kind", "question")],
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
                round,
                minors,
            } => {
                let mut args: Vec<String> = scope.map(|s| pair("scope", s)).into_iter().collect();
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

/// A valued event without arguments; `name` ends in its `=`.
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
    use crate::card::board;
    use crate::run::check::{Check, Logged};
    use crate::store::{Store, Writer};

    fn review(
        result: Review<'static>,
        scope: Option<&'static str>,
        round: Option<usize>,
        minors: u64,
    ) -> Entry {
        Entry::Review {
            result,
            scope,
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
                    promoted: None,
                },
                "tier=batched",
            ),
            (
                Entry::Tier {
                    tier: Tier::Own,
                    promoted: Some(Promotion::SpecChange),
                },
                "tier=own promoted=spec-change",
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
            (Entry::Stop(StopKind::Question), "stop kind=question"),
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
        let mut db = Store::memory().unwrap();
        for card in ["r", "r.s1"] {
            board::create(&mut db.conn, card, State::Open, &[], "t").unwrap();
        }
        for (card, lines) in [("r.s1", stage_lines()), ("r", run_lines())] {
            for (entry, want) in lines {
                Writer::new(&db.conn).record(card, &entry, "t").unwrap();
                let body: String = db
                    .conn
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
