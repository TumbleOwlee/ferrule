//! The card log's events as code reads them: one variant per event a
//! reader decides from, its words typed, made from the stored structured
//! [`Event`] and never from the rendered body.

use crate::card::board::Event;
use crate::run::tier::Tier;

/// An event code reads, without its words: the stored name a reader
/// filters on in SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    /// `commit=`
    Commit,
    /// `gauntlet=`
    Gauntlet,
    /// `pushed=`
    Pushed,
    /// `pr=`
    Pr,
    /// `ci=`
    Ci,
    /// `ci-waived`
    CiWaived,
    /// `issue-waived`
    IssueWaived,
    /// `blocked-start`
    BlockedStart,
    /// `stop`, a run card's stop.
    Stop,
    /// `stop=`, a stage's stop.
    StageStop,
    /// `auto=`
    Auto,
    /// `replan`
    Replan,
    /// `replan=`
    ReplanApproved,
    /// `spec-delta`
    SpecDelta,
    /// `spec-rev=`
    SpecRev,
    /// `arch-rev=`
    ArchRev,
    /// `decisions-seen=`
    DecisionsSeen,
    /// `spec-keep=`
    SpecKeep,
    /// `review=`
    Review,
    /// `plan-review=`
    PlanReview,
    /// `approved=`
    Approved,
    /// `read`
    Read,
    /// `overturned`
    Overturned,
    /// `design-check`
    DesignCheck,
    /// `test-red`
    TestRed,
    /// `test-pins`
    TestPins,
    /// `test-replaced`
    TestReplaced,
    /// `posted=`
    Posted,
    /// `rebase=`
    Rebase,
    /// `merge=`
    Merge,
    /// `live-check=`
    LiveCheck,
    /// `abandoned`
    Abandoned,
    /// `tier=`
    Tier,
    /// `causes=`
    Causes,
    /// `minors-fixed=`
    MinorsFixed,
    /// `split=`
    Split,
}

impl Name {
    /// Every name.
    pub const ALL: [Name; 36] = [
        Name::Commit,
        Name::Gauntlet,
        Name::Pushed,
        Name::Pr,
        Name::Ci,
        Name::CiWaived,
        Name::IssueWaived,
        Name::BlockedStart,
        Name::Stop,
        Name::StageStop,
        Name::Auto,
        Name::Replan,
        Name::ReplanApproved,
        Name::SpecDelta,
        Name::SpecRev,
        Name::ArchRev,
        Name::DecisionsSeen,
        Name::SpecKeep,
        Name::Review,
        Name::PlanReview,
        Name::Approved,
        Name::Read,
        Name::Overturned,
        Name::DesignCheck,
        Name::TestRed,
        Name::TestPins,
        Name::TestReplaced,
        Name::Posted,
        Name::Rebase,
        Name::Merge,
        Name::LiveCheck,
        Name::Abandoned,
        Name::Tier,
        Name::Causes,
        Name::MinorsFixed,
        Name::Split,
    ];

    /// The name as stored, `=` included for a valued event.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Name::Commit => "commit=",
            Name::Gauntlet => "gauntlet=",
            Name::Pushed => "pushed=",
            Name::Pr => "pr=",
            Name::Ci => "ci=",
            Name::CiWaived => "ci-waived",
            Name::IssueWaived => "issue-waived",
            Name::BlockedStart => "blocked-start",
            Name::Stop => "stop",
            Name::StageStop => "stop=",
            Name::Auto => "auto=",
            Name::Replan => "replan",
            Name::ReplanApproved => "replan=",
            Name::SpecDelta => "spec-delta",
            Name::SpecRev => "spec-rev=",
            Name::ArchRev => "arch-rev=",
            Name::DecisionsSeen => "decisions-seen=",
            Name::SpecKeep => "spec-keep=",
            Name::Review => "review=",
            Name::PlanReview => "plan-review=",
            Name::Approved => "approved=",
            Name::Read => "read",
            Name::Overturned => "overturned",
            Name::DesignCheck => "design-check",
            Name::TestRed => "test-red",
            Name::TestPins => "test-pins",
            Name::TestReplaced => "test-replaced",
            Name::Posted => "posted=",
            Name::Rebase => "rebase=",
            Name::Merge => "merge=",
            Name::LiveCheck => "live-check=",
            Name::Abandoned => "abandoned",
            Name::Tier => "tier=",
            Name::Causes => "causes=",
            Name::MinorsFixed => "minors-fixed=",
            Name::Split => "split=",
        }
    }

    /// The `key=` words [`Event::typed`] reads off the event.
    #[must_use]
    pub const fn keys(self) -> &'static [&'static str] {
        match self {
            Name::Gauntlet => &["sha", "cov", "step", "reason"],
            Name::Stop => &["kind", "gate", "agent", "count", "user"],
            Name::Replan => &["from"],
            Name::SpecDelta => &["origin", "quote"],
            Name::Read => &["path"],
            Name::Overturned => &["count"],
            Name::DesignCheck => &["scope", "findings", "changed", "fixed", "round"],
            Name::Posted => &["issue", "sum", "k"],
            Name::Rebase | Name::Merge => &["base", "from"],
            Name::TestRed => &["test", "mutation"],
            Name::TestPins => &["test"],
            Name::TestReplaced => &["old", "new"],
            Name::Tier => &["review", "promoted"],
            Name::Review => &["scope", "stage", "minors", "round"],
            _ => &[],
        }
    }

    /// The event stored as `name`, when code reads it.
    #[must_use]
    pub fn parse(name: &str) -> Option<Name> {
        Name::ALL.into_iter().find(|n| n.stored() == name)
    }
}

/// A `gauntlet=` result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every step passed.
    Pass,
    /// A step failed.
    Fail,
}

/// A `pr=` state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// `draft`
    Draft,
    /// `ready`
    Ready,
}

/// A `replan=` approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grant {
    /// The user approved the new plan.
    Approved,
    /// The user approved the re-plan in advance.
    PreAuthorized,
}

/// What a `spec-delta` did to its ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The entry is new.
    Added,
    /// The entry was reworded.
    Changed,
    /// The entry was removed.
    Dropped,
}

impl Change {
    /// The word the log stores.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Change::Added => "added",
            Change::Changed => "changed",
            Change::Dropped => "dropped",
        }
    }
}

/// A `review=` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Review<'a> {
    /// `clean`: no blocking finding.
    Clean,
    /// `<n>-open`: a review with `n` blocking findings.
    Open(u64),
    /// `<n>-resolved`: a clean branch review after one with `n` open findings.
    Resolved(u64),
    /// A value that would not print back unchanged.
    Other(&'a str),
}

impl<'a> Review<'a> {
    /// Reads the value after `review=`.
    #[must_use]
    pub fn parse(value: &'a str) -> Review<'a> {
        let counted = |suffix| {
            let digits = value.strip_suffix(suffix)?;
            let n = digits.parse::<u64>().ok()?;
            (n.to_string() == digits).then_some(n)
        };
        if value == "clean" {
            Review::Clean
        } else if let Some(n) = counted("-open") {
            Review::Open(n)
        } else if let Some(n) = counted("-resolved") {
            Review::Resolved(n)
        } else {
            Review::Other(value)
        }
    }

    /// The `n` of an `<n>-open` value, as written.
    #[must_use]
    pub fn open_findings(self) -> Option<String> {
        match self {
            Review::Open(n) => Some(n.to_string()),
            Review::Other(v) => digits(v, "-open").map(str::to_owned),
            Review::Clean | Review::Resolved(_) => None,
        }
    }

    /// Whether the review left nothing open: `clean` or `<n>-resolved`.
    #[must_use]
    pub fn settles(self) -> bool {
        match self {
            Review::Clean | Review::Resolved(_) => true,
            Review::Other(v) => digits(v, "-resolved").is_some(),
            Review::Open(_) => false,
        }
    }

    /// The clean review that follows one with `open` findings:
    /// `<open>-resolved`, `open` as written.
    #[must_use]
    pub fn resolving(open: &str) -> Review<'static> {
        let number = open.parse::<u64>().ok().filter(|n| n.to_string() == open);
        match number {
            Some(n) => Review::Resolved(n),
            // An entry borrows for the process: the odd value of an old
            // line is kept that long.
            None => Review::Other(format!("{open}-resolved").leak()),
        }
    }
}

/// The digits `value` carries ahead of `suffix`.
fn digits<'v>(value: &'v str, suffix: &str) -> Option<&'v str> {
    value
        .strip_suffix(suffix)
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl std::fmt::Display for Review<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Review::Clean => f.write_str("clean"),
            Review::Open(n) => write!(f, "{n}-open"),
            Review::Resolved(n) => write!(f, "{n}-resolved"),
            Review::Other(v) => f.write_str(v),
        }
    }
}

/// A stored log line as code reads it. A line whose name or words do not
/// fit its variant, and every event no code reads, is [`Typed::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed<'a> {
    /// The stage's commit, `commit=<sha>`.
    Commit {
        /// The commit's sha.
        sha: &'a str,
    },
    /// A full gauntlet, `gauntlet=pass|fail`.
    Gauntlet {
        /// Whether it passed.
        result: Verdict,
        /// The commit it ran on.
        sha: Option<&'a str>,
        /// The line coverage a pass measured.
        cov: Option<&'a str>,
        /// The step that failed.
        step: Option<&'a str>,
        /// Why it failed, `timeout`.
        reason: Option<&'a str>,
    },
    /// `ferrule pr push` pushed the commit `sha` after its fast checks.
    Pushed {
        /// The commit's sha.
        sha: &'a str,
    },
    /// The PR's state, `pr=draft|ready`.
    Pr(PrState),
    /// The exit code of the PR's checks, `ci=<code>`.
    Ci(&'a str),
    /// The user waived green CI.
    CiWaived,
    /// The user waived the check of the tracking issue.
    IssueWaived,
    /// The user approved starting a slice with open blockers, which `blockers` lists.
    BlockedStart {
        /// The open blockers as logged.
        blockers: &'a str,
    },
    /// A run card's stop for the user.
    Stop {
        /// `question`, `blocked`, `stage` or `approval`.
        kind: Option<&'a str>,
        /// The gate of an `approval` stop.
        gate: Option<&'a str>,
        /// The agent of a `question` stop, as it was named.
        agent: Option<&'a str>,
        /// How many questions a `question` stop showed.
        count: Option<u64>,
        /// How many `(user)` decisions there were when it was shown.
        user: Option<u64>,
    },
    /// A stage card's stop decision, `stop=<rule>`.
    StageStop(&'a str),
    /// A stage card's auto-continue decision, `auto=…`.
    Auto,
    /// A re-plan was started.
    Replan {
        /// The first stage re-planned, `s<n>`.
        from: Option<&'a str>,
    },
    /// The new plan was approved, `replan=…`.
    ReplanApproved(Grant),
    /// A spec entry changed after the brief.
    SpecDelta {
        /// The entry's ID.
        id: &'a str,
        /// What happened to the entry.
        change: Option<Change>,
        /// Who caused the change: `user`, `review` or `impl`.
        origin: Option<&'a str>,
        /// The words that asked for it.
        quote: Option<&'a str>,
        /// The free text after `--`.
        text: Option<&'a str>,
    },
    /// The spec revision the user approved.
    SpecRev(&'a str),
    /// The architecture revision the user approved.
    ArchRev(&'a str),
    /// How many decision lines the user was shown.
    DecisionsSeen(&'a str),
    /// The user kept a spec change, `spec-keep=…`.
    SpecKeep,
    /// A stage, batch or branch review, `review=…`.
    Review {
        /// The review's result.
        result: Review<'a>,
        /// What was reviewed, when it is not the card's own stage.
        scope: Option<&'a str>,
        /// The stage the review names, `s<n>`.
        stage: Option<&'a str>,
        /// The number of minor findings.
        minors: Option<u64>,
        /// Which review of this scope it is, from 1.
        round: Option<usize>,
    },
    /// A plan review's result, `plan-review=…`.
    PlanReview(&'a str),
    /// The gate the user approved, `approved=<gate>`.
    Approved(&'a str),
    /// An implementer read a file the plan was too thin on.
    Read {
        /// The file's path.
        path: Option<&'a str>,
    },
    /// What a design check came to.
    DesignCheck {
        /// The check's scope word.
        scope: Option<&'a str>,
        /// The number of findings shown.
        findings: Option<u64>,
        /// Findings the user's `change` answer names.
        changed: Option<u64>,
        /// Findings the architect fixed.
        fixed: Option<u64>,
    },
    /// The user overturned review findings.
    Overturned {
        /// How many.
        count: Option<u64>,
    },
    /// A test failed as the stage's proof.
    TestRed {
        /// The test's name.
        test: Option<&'a str>,
        /// What was changed to make the test fail.
        mutation: Option<&'a str>,
    },
    /// A test pins behavior that already exists.
    TestPins {
        /// The test's name.
        test: Option<&'a str>,
    },
    /// A removed or rewritten test has a replacement.
    TestReplaced {
        /// The test that is gone.
        old: Option<&'a str>,
        /// The test that takes its place.
        new: Option<&'a str>,
    },
    /// A host write done: `comment` (issue-comment.md, its `sum`, on
    /// `issue`) or `follow-up` (follow-up-`k`.md, filed as `issue`).
    Posted {
        /// `comment`, `follow-up` or `split`.
        what: &'a str,
        /// The issue as stored: a number or a tracker key.
        issue: Option<&'a str>,
        /// The hash of the posted text.
        sum: Option<&'a str>,
        /// The follow-up's number.
        k: Option<u32>,
    },
    /// A rebase of the run's branch, `rebase=<head>`.
    Rebase {
        /// The head after the rebase.
        head: &'a str,
        /// The base it was rebased onto.
        base: Option<&'a str>,
        /// The head before the rebase.
        from: Option<&'a str>,
    },
    /// A merge of the base into the run's branch, `merge=<head>`.
    Merge {
        /// The head after the merge.
        head: &'a str,
        /// The base that was merged.
        base: Option<&'a str>,
        /// The head before the merge.
        from: Option<&'a str>,
    },
    /// The run's live check opened or closed, `live-check=open|closed`.
    LiveCheck {
        /// Opened, not closed.
        open: bool,
    },
    /// The run was abandoned, `abandoned`.
    Abandoned,
    /// A stage's tier decision, `tier=<tier>` with the `promoted` reason.
    Tier {
        /// The tier that applies.
        tier: Tier,
        /// Why it differs from the planned tier.
        promoted: Option<&'a str>,
        /// The review point after the stage: `stage`, `batch` or `none`.
        review: Option<&'a str>,
    },
    /// The causes of a bug were listed before one was tested, `causes=<n>`.
    Causes(&'a str),
    /// The minors of a review were fixed, `minors-fixed=<n>`.
    MinorsFixed(&'a str),
    /// A split noted, or settled without an issue of ferrule's,
    /// `split=noted|settled`.
    Split {
        /// Settled, not noted.
        settled: bool,
    },
    /// Every other line.
    Other,
}

impl Typed<'_> {
    /// The event this is, `None` for [`Typed::Other`].
    #[must_use]
    pub fn name(&self) -> Option<Name> {
        Some(match self {
            Typed::Commit { .. } => Name::Commit,
            Typed::Gauntlet { .. } => Name::Gauntlet,
            Typed::Pushed { .. } => Name::Pushed,
            Typed::Pr(_) => Name::Pr,
            Typed::Ci(_) => Name::Ci,
            Typed::CiWaived => Name::CiWaived,
            Typed::IssueWaived => Name::IssueWaived,
            Typed::BlockedStart { .. } => Name::BlockedStart,
            Typed::Stop { .. } => Name::Stop,
            Typed::StageStop(_) => Name::StageStop,
            Typed::Auto => Name::Auto,
            Typed::Replan { .. } => Name::Replan,
            Typed::ReplanApproved(_) => Name::ReplanApproved,
            Typed::SpecDelta { .. } => Name::SpecDelta,
            Typed::SpecRev(_) => Name::SpecRev,
            Typed::ArchRev(_) => Name::ArchRev,
            Typed::Causes(_) => Name::Causes,
            Typed::MinorsFixed(_) => Name::MinorsFixed,
            Typed::Split { .. } => Name::Split,
            Typed::DecisionsSeen(_) => Name::DecisionsSeen,
            Typed::SpecKeep => Name::SpecKeep,
            Typed::Review { .. } => Name::Review,
            Typed::PlanReview(_) => Name::PlanReview,
            Typed::Approved(_) => Name::Approved,
            Typed::Read { .. } => Name::Read,
            Typed::Overturned { .. } => Name::Overturned,
            Typed::DesignCheck { .. } => Name::DesignCheck,
            Typed::TestRed { .. } => Name::TestRed,
            Typed::TestPins { .. } => Name::TestPins,
            Typed::TestReplaced { .. } => Name::TestReplaced,
            Typed::Posted { .. } => Name::Posted,
            Typed::Rebase { .. } => Name::Rebase,
            Typed::Merge { .. } => Name::Merge,
            Typed::LiveCheck { .. } => Name::LiveCheck,
            Typed::Abandoned => Name::Abandoned,
            Typed::Tier { .. } => Name::Tier,
            Typed::Other => return None,
        })
    }
}

impl Event {
    /// `key=` of this line as event `name` reads it. A key `name` does not
    /// list is a bug the vocabulary test catches.
    fn key(&self, name: Name, key: &str) -> Option<&str> {
        debug_assert!(name.keys().contains(&key), "{key} not read by {name:?}");
        self.arg(key)
    }

    /// The line as code reads it.
    #[must_use]
    pub fn typed(&self) -> Typed<'_> {
        self.read().unwrap_or(Typed::Other)
    }

    #[allow(clippy::too_many_lines)]
    fn read(&self) -> Option<Typed<'_>> {
        let name = Name::parse(&self.name)?;
        let value = self.value.as_deref();
        let key = |k| self.key(name, k);
        Some(match name {
            Name::Commit => Typed::Commit { sha: value? },
            Name::LiveCheck => Typed::LiveCheck {
                open: match value? {
                    "open" => true,
                    "closed" => false,
                    _ => return None,
                },
            },
            Name::Split => Typed::Split {
                settled: match value? {
                    "noted" => false,
                    "settled" => true,
                    _ => return None,
                },
            },
            Name::Rebase => Typed::Rebase {
                head: value?,
                base: key("base"),
                from: key("from"),
            },
            Name::Merge => Typed::Merge {
                head: value?,
                base: key("base"),
                from: key("from"),
            },
            Name::Gauntlet => Typed::Gauntlet {
                result: match value? {
                    "pass" => Verdict::Pass,
                    "fail" => Verdict::Fail,
                    _ => return None,
                },
                sha: key("sha"),
                cov: key("cov"),
                step: key("step"),
                reason: key("reason"),
            },
            Name::Pushed => Typed::Pushed { sha: value? },
            Name::Pr => Typed::Pr(match value? {
                "draft" => PrState::Draft,
                "ready" => PrState::Ready,
                _ => return None,
            }),
            Name::Ci => Typed::Ci(value?),
            Name::CiWaived => Typed::CiWaived,
            Name::IssueWaived => Typed::IssueWaived,
            Name::Abandoned => Typed::Abandoned,
            Name::Tier => Typed::Tier {
                tier: Tier::parse(value?)?,
                promoted: key("promoted"),
                review: key("review"),
            },
            Name::BlockedStart => Typed::BlockedStart {
                blockers: self.text.as_deref().unwrap_or(""),
            },
            Name::Stop => Typed::Stop {
                kind: key("kind"),
                gate: key("gate"),
                agent: key("agent"),
                count: key("count").and_then(|n| n.parse().ok()),
                user: key("user").and_then(|n| n.parse().ok()),
            },
            Name::StageStop => Typed::StageStop(value?),
            Name::Auto => Typed::Auto,
            Name::Replan => Typed::Replan { from: key("from") },
            Name::ReplanApproved => Typed::ReplanApproved(match value? {
                "approved" => Grant::Approved,
                "pre-authorized" => Grant::PreAuthorized,
                _ => return None,
            }),
            Name::SpecDelta => Typed::SpecDelta {
                id: self.positional(0)?,
                change: match self.positional(1) {
                    None => None,
                    Some("added") => Some(Change::Added),
                    Some("changed") => Some(Change::Changed),
                    Some("dropped") => Some(Change::Dropped),
                    Some(_) => return None,
                },
                origin: key("origin"),
                quote: key("quote"),
                text: self.text.as_deref(),
            },
            Name::SpecRev => Typed::SpecRev(value?),
            Name::ArchRev => Typed::ArchRev(value?),
            Name::Causes => Typed::Causes(value?),
            Name::MinorsFixed => Typed::MinorsFixed(value?),
            Name::DecisionsSeen => Typed::DecisionsSeen(value?),
            Name::SpecKeep => Typed::SpecKeep,
            Name::Review => Typed::Review {
                result: Review::parse(value?),
                scope: key("scope"),
                minors: key("minors").and_then(|n| n.parse().ok()),
                stage: key("stage"),
                round: key("round").and_then(|n| n.parse().ok()),
            },
            Name::PlanReview => Typed::PlanReview(value?),
            Name::Approved => Typed::Approved(value?),
            Name::Read => Typed::Read { path: key("path") },
            Name::DesignCheck => Typed::DesignCheck {
                scope: key("scope"),
                findings: key("findings").and_then(|c| c.parse().ok()),
                changed: key("changed").and_then(|c| c.parse().ok()),
                fixed: key("fixed").and_then(|c| c.parse().ok()),
            },
            Name::Overturned => Typed::Overturned {
                count: key("count").and_then(|c| c.parse().ok()),
            },
            Name::TestRed => Typed::TestRed {
                test: key("test"),
                mutation: key("mutation"),
            },
            Name::TestPins => Typed::TestPins { test: key("test") },
            Name::TestReplaced => Typed::TestReplaced {
                old: key("old"),
                new: key("new"),
            },
            Name::Posted => Typed::Posted {
                what: value?,
                issue: key("issue"),
                sum: key("sum"),
                k: key("k").and_then(|n| n.parse().ok()),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::vocab::{self, Positional, VOCABULARY, Values};

    /// Vocabulary events no code reads: they stay [`Typed::Other`].
    const UNREAD: &[&str] = &[
        "spawn",
        "green",
        "checks=",
        "feedback=",
        "stopped",
        "follow-up",
        "note",
        "moved=",
        "minor-moved=",
        "files+=",
        "rebuild",
        "follow-ups=",
        "files-outside=",
        "test-checks=",
    ];

    /// A line of `spec` with every key and positional it takes, as
    /// [`Event::typed`] would meet it.
    fn sample(spec: &vocab::Event) -> Event {
        let value = match spec.values {
            Values::None => None,
            Values::Any => Some("1".to_owned()),
            Values::OneOf(set) => Some(set[0].to_owned()),
        };
        let mut args: Vec<(Option<String>, String)> = match spec.positional {
            Positional::None => Vec::new(),
            Positional::IdKind => vec![(None, "MB-R-001".to_owned()), (None, "added".to_owned())],
            Positional::OptionalIds => vec![(None, "MB-R-001".to_owned())],
        };
        args.extend(
            spec.keys
                .iter()
                .map(|k| (Some((*k).to_owned()), "1".to_owned())),
        );
        Event {
            id: 0,
            card: "r".to_owned(),
            at: "2026-10-04T11:50".to_owned(),
            name: spec.name.to_owned(),
            value,
            args,
            text: Some("t".to_owned()),
        }
    }

    /// A review line reads its scope, minors and round; an absent or odd
    /// number reads as none.
    #[test]
    fn ut_review_line_reads_its_words() {
        for (body, want) in [
            (
                "review=clean scope=batch minors=3 round=2",
                (Some("batch"), Some(3), Some(2)),
            ),
            ("review=clean", (None, None, None)),
            ("review=clean minors=x round=-1", (None, None, None)),
        ] {
            let mut s = crate::store::Board::memory().unwrap();
            crate::card::board::testing::create(
                &mut s,
                "r",
                crate::card::board::State::Open,
                &[],
                "t",
            )
            .unwrap();
            crate::card::board::testing::insert_body(&mut s, "r", "t", body);
            let events = crate::card::board::testing::events(&s, "r", &[]).unwrap();
            let Typed::Review {
                scope,
                minors,
                round,
                ..
            } = events[0].typed()
            else {
                panic!("{body}");
            };
            assert_eq!((scope, minors, round), want, "{body}");
        }
    }

    /// A review value reads as the count it prints back; any other text is
    /// kept as it is.
    #[test]
    fn ut_review_values_print_back() {
        for (value, want) in [
            ("clean", Review::Clean),
            ("2-open", Review::Open(2)),
            ("0-resolved", Review::Resolved(0)),
            ("03-open", Review::Other("03-open")),
            ("+1-resolved", Review::Other("+1-resolved")),
            ("approved", Review::Other("approved")),
            ("-open", Review::Other("-open")),
        ] {
            assert_eq!(Review::parse(value), want);
            assert_eq!(want.to_string(), value);
        }
    }

    #[test]
    fn ut_every_variant_is_a_vocabulary_event_with_its_keys() {
        for n in Name::ALL {
            let spec = vocab::lookup(n.stored())
                .unwrap_or_else(|| panic!("{n:?}: {} not in the vocabulary", n.stored()));
            for k in n.keys() {
                assert!(
                    spec.keys.contains(k),
                    "{n:?} reads {k}, not a key of {}",
                    spec.name
                );
            }
            assert_eq!(Name::parse(n.stored()), Some(n));
        }
    }

    #[test]
    fn ut_every_vocabulary_event_is_a_variant_or_unread() {
        for spec in VOCABULARY {
            let e = sample(spec);
            let typed = e.typed();
            if UNREAD.contains(&spec.name) {
                assert_eq!(typed, Typed::Other, "{} is listed unread", spec.name);
                assert_eq!(Name::parse(spec.name), None);
            } else {
                assert_eq!(
                    typed.name().map(Name::stored),
                    Some(spec.name),
                    "{} is neither a variant nor listed unread",
                    spec.name
                );
            }
        }
        for n in UNREAD {
            assert!(
                vocab::lookup(n).is_some(),
                "{n} listed unread, not in the vocabulary"
            );
        }
    }

    #[test]
    fn ut_typed_reads_the_stored_words() {
        let e = Event::parsed("gauntlet=pass cov=81% sha=abc");
        assert_eq!(
            e.typed(),
            Typed::Gauntlet {
                result: Verdict::Pass,
                sha: Some("abc"),
                cov: Some("81%"),
                step: None,
                reason: None,
            }
        );
        let e = Event::parsed("rebase=abc base=origin/main from=def");
        assert_eq!(
            e.typed(),
            Typed::Rebase {
                head: "abc",
                base: Some("origin/main"),
                from: Some("def"),
            }
        );
        let e = Event::parsed("merge=abc base=origin/main from=def");
        assert_eq!(
            e.typed(),
            Typed::Merge {
                head: "abc",
                base: Some("origin/main"),
                from: Some("def"),
            }
        );
        let e = Event::parsed("note gauntlet=pass sha=abc");
        assert_eq!(e.typed(), Typed::Other);
        let e = Event::parsed("spec-delta MB-R-001 changed origin=user why");
        assert_eq!(
            e.typed(),
            Typed::SpecDelta {
                id: "MB-R-001",
                change: Some(Change::Changed),
                origin: Some("user"),
                quote: None,
                text: Some("why"),
            }
        );
    }

    /// A round event's `fixed` is read; `round` is no typed field.
    #[test]
    fn ut_design_check_parses_fixed() {
        assert_eq!(
            Event::parsed("design-check scope=zoom-out findings=2 fixed=1 round=2").typed(),
            Typed::DesignCheck {
                scope: Some("zoom-out"),
                findings: Some(2),
                changed: None,
                fixed: Some(1),
            }
        );
    }

    #[test]
    fn ut_test_red_reads_its_test_and_mutation() {
        assert_eq!(
            Event::parsed("test-red test=a::t mutation=flip").typed(),
            Typed::TestRed {
                test: Some("a::t"),
                mutation: Some("flip"),
            }
        );
        assert_eq!(
            Event::parsed("test-red MB-R-001 -- t").typed(),
            Typed::TestRed {
                test: None,
                mutation: None,
            }
        );
    }

    #[test]
    fn ut_test_pins_and_replaced_read_their_keys() {
        assert_eq!(
            Event::parsed("test-pins test=a::t -- why").typed(),
            Typed::TestPins { test: Some("a::t") }
        );
        assert_eq!(
            Event::parsed("test-replaced old=a new=b").typed(),
            Typed::TestReplaced {
                old: Some("a"),
                new: Some("b"),
            }
        );
    }

    /// `live-check=open|closed` reads as an open flag, any other value as none.
    #[test]
    fn ut_live_check_event_reads_open_and_closed() {
        assert_eq!(
            Event::parsed("live-check=open").typed(),
            Typed::LiveCheck { open: true }
        );
        assert_eq!(
            Event::parsed("live-check=closed").typed(),
            Typed::LiveCheck { open: false }
        );
        assert_eq!(Event::parsed("live-check=maybe").typed(), Typed::Other);
        assert_eq!(Name::parse("live-check="), Some(Name::LiveCheck));
        assert_eq!(Name::parse("abandoned"), Some(Name::Abandoned));
        assert_eq!(Event::parsed("abandoned").typed(), Typed::Abandoned);
    }
}
