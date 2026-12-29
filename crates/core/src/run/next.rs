//! The next step of a run after an agent's status line, for the gate 1,
//! gate 2, re-plan, stage review, branch-review, gate 4, CI and design-check decisions: logs the events the
//! outcome implies and names the one next action.

#![allow(
    clippy::redundant_closure_for_method_calls,
    reason = "a `RunRecord` method path does not compile as a read closure"
)]

use crate::artifacts::Artifact;
use crate::card::board::{self, Cause, Event, State, WriteError};
use crate::card::entry::Entry;
use crate::card::typed::{Grant, Name, Review, Typed};
use crate::card::vocab;
use crate::config::Config;
use crate::guide::Topic;
use crate::project::Layout;
use crate::refusal::{Exit, Refusal};
use crate::run::check::{self, AfterChecks};
use crate::run::gate::{self, Unordered};
use crate::run::handle::RunHandle;
use crate::run::record::RunKind;
use crate::run::steps::{self, Asker, Point, Skipped};
use crate::run::stops::{self, EarlyStops};
use crate::run::tier::ReviewPoint;
use crate::store::Board;

/// Where in the run the status line comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// The spec author's brief.
    Gate1,
    /// Planner, plan reviewer, the spec author's issue answer.
    Gate2,
    /// A re-plan's planner and plan reviewer.
    Replan,
    /// A stage or batch review.
    Stage,
    /// The branch review.
    Gate3,
    /// The spec author's PR body.
    Gate4,
    /// `ci=<exit code of gh pr checks>`.
    Ci,
    /// Both design checks' hand-offs. Decided on the result files and the loop.
    Checks,
}

impl At {
    /// The word the command line takes.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            At::Gate1 => "gate1",
            At::Gate2 => "gate2",
            At::Replan => "replan",
            At::Stage => "stage",
            At::Gate3 => "gate3",
            At::Gate4 => "gate4",
            At::Ci => "ci",
            At::Checks => "checks",
        }
    }
}

/// The tokens of a status line the decision reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `status=`: the agent's result.
    pub status: Option<String>,
    /// `count=`: the number of findings.
    pub count: Option<String>,
    /// `issue=`: the issue the user picked.
    pub issue: Option<String>,
    /// `ci=`: the exit code of the PR's checks.
    pub ci: Option<String>,
    /// `minors=`: the clean review's minor count.
    pub minors: Option<String>,
    /// `size=`: `epic` for a brief too big for one run.
    pub size: Option<String>,
    /// `reviewed=`: the stage a stage review read, `s<n>`, for a batch its
    /// closing stage.
    pub reviewed: Option<String>,
    /// `follow-ups=`: how many follow-up drafts the PR text names.
    pub follow_ups: Option<String>,
    /// `axes=`: the axes a review checked.
    pub axes: Option<String>,
}

impl Status {
    /// Reads the keys of [`Status`] from any number of whitespace-separated
    /// words. Other tokens are ignored.
    #[must_use]
    pub fn parse(words: &[String]) -> Self {
        let mut s = Status::default();
        for t in words.iter().flat_map(|w| w.split_whitespace()) {
            if let Some((k, v)) = t.split_once('=') {
                let slot = match k {
                    "status" => &mut s.status,
                    "count" => &mut s.count,
                    "issue" => &mut s.issue,
                    "ci" => &mut s.ci,
                    "minors" => &mut s.minors,
                    "size" => &mut s.size,
                    "reviewed" => &mut s.reviewed,
                    "follow-ups" => &mut s.follow_ups,
                    "axes" => &mut s.axes,
                    _ => continue,
                };
                *slot = Some(v.to_owned());
            }
        }
        s
    }

    /// The word `at` decides on: `ci=` at `ci`, else `status=`. A missing
    /// one, a `ci=` that is no exit code, an `issue=` that is neither a
    /// number nor `new` or `status=findings` without a numeric `count=` is
    /// a usage error: the first reach a command line the decision prints,
    /// and an unreadable count would read as none. At `stage`, `gate3`, `gate2`
    /// and `replan`, `clean` or `findings` with a count of 0 without a
    /// numeric `minors=` is one too.
    fn word(&self, at: At) -> Result<String, Error> {
        let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
        let word = match at {
            At::Ci => self.ci.clone().filter(|c| digits(c)),
            _ => self.status.clone(),
        };
        let issue_ok = self.issue.as_deref().is_none_or(|i| {
            i == "new"
                || digits(i)
                || matches!(
                    crate::remote::ItemRef::parse(i),
                    Ok(crate::remote::ItemRef::Key(_))
                )
        });
        let count_ok = word.as_deref() != Some("findings")
            || self
                .count
                .as_deref()
                .is_some_and(|c| digits(c) && c.parse::<u64>().is_ok());
        let clean = word.as_deref() == Some("clean")
            || (word.as_deref() == Some("findings")
                && self.count.as_deref().and_then(|c| c.parse::<u64>().ok()) == Some(0));
        let minors_ok = !matches!(at, At::Stage | At::Gate3 | At::Gate2 | At::Replan)
            || !clean
            || self
                .minors
                .as_deref()
                .is_some_and(|m| digits(m) && m.parse::<u64>().is_ok());
        word.filter(|_| issue_ok && count_ok && minors_ok)
            .ok_or(Error::Usage)
    }
}

/// Why there is no next step.
#[derive(Debug)]
pub enum Error {
    /// The status line lacks what `at` needs.
    Usage,
    /// The run has no card.
    Card,
    /// A step before this answer was skipped.
    Skipped(Skipped),
    /// The plan's stage numbers do not rise in plan order.
    StageOrder {
        /// The first wrong stage.
        order: Unordered,
        /// The first stage the re-plan may replace. `None` at gate 2.
        from: Option<u32>,
    },
    /// A stage status line names no stage of the run.
    Reviewed {
        /// The run's slug.
        slug: String,
    },
    /// A status `at` does not take.
    Unknown(String),
    /// A board write that failed, such as a log line the vocabulary rejects:
    /// the status line cannot cause it, so it is a bug here.
    Board(WriteError),
    /// The state database failed.
    Sql(rusqlite::Error),
    /// A run file could not be read or written.
    Io(std::io::Error),
}

impl Error {
    /// The `run-next=refused` line of a refusal at `at`. `None` for usage
    /// and internal errors.
    #[must_use]
    pub fn refusal(&self, at: At) -> Option<Refusal> {
        match self {
            Error::Card => Some(Refusal::card("run-next")),
            Error::Skipped(s) => Some(s.refusal("run-next")),
            Error::StageOrder { order, from } => Some(order.refusal("run-next", *from)),
            Error::Reviewed { slug } => Some(
                Refusal::new("run-next", "reviewed")
                    .field("at", at.as_str())
                    .hint(format!(
                        "name the reviewed stage, for a batch its closing stage: `ferrule gate next {slug} stage reviewed=s<n> <status line>`"
                    ))
                    .exit(Exit::Usage),
            ),
            Error::Unknown(word) => Some(
                Refusal::new("run-next", "unknown")
                    .field("at", at.as_str())
                    .field("status", word)
                    .hint("`ferrule gate next --help` lists the statuses each position takes")
                    .exit(Exit::Usage),
            ),
            Error::Usage | Error::Board(_) | Error::Sql(_) | Error::Io(_) => None,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Usage => f.write_str("the status line lacks what this position needs"),
            Error::Card => f.write_str("the run has no card"),
            Error::Skipped(s) => write!(f, "step {} was skipped", s.step.name()),
            Error::StageOrder { order, .. } => write!(
                f,
                "stage s{} is not numbered above s{}, the stage above it",
                order.stage, order.above
            ),
            Error::Reviewed { .. } => f.write_str("the status line names no stage of the run"),
            Error::Unknown(w) => write!(f, "status {w} is not taken here"),
            Error::Board(e) => write!(f, "{e}"),
            Error::Sql(e) => write!(f, "state database: {e}"),
            Error::Io(e) => write!(f, "run file: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Board(e) => Some(e),
            Error::Sql(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::Usage
            | Error::Card
            | Error::Skipped(_)
            | Error::StageOrder { .. }
            | Error::Reviewed { .. }
            | Error::Unknown(_) => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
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

struct Ctx<'a> {
    run: RunHandle<'a>,
    /// The point of the run the status line comes from, such as gate 2 or CI.
    at: At,
    /// The stage a stage review's status line names.
    reviewed: Option<u32>,
    out: Vec<String>,
}

impl Ctx<'_> {
    /// Logs the line unless it repeats the newest review-cycle event, as
    /// a retried status line does: nothing since has moved the run on.
    fn log(&mut self, entry: &Entry) -> Result<(), Error> {
        let line = entry.to_string();
        let (name, parts) = vocab::parse(&line);
        if let Some(last) = self.run.read(|r| r.events(&[]))?.into_iter().rfind(marks)
            && last.name == name
            && last.value == parts.value
            && last.args.len() == parts.args.len()
            && last
                .args
                .iter()
                .zip(&parts.args)
                .all(|((k, v), a)| k.as_deref() == a.key && *v == a.value)
        {
            return Ok(());
        }
        self.run.log(entry)?;
        self.out.push(format!("logged: {entry}"));
        Ok(())
    }

    fn next(&mut self, word: &str, reason: Option<&str>) {
        match reason {
            Some(r) => self.out.push(format!("next={word} reason={r}")),
            None => self.out.push(format!("next={word}")),
        }
    }

    fn run(&mut self, command: &str) {
        self.out.push(format!("run: {command}"));
    }

    fn act(&mut self, what: &str) {
        self.out.push(format!("do: {what}"));
    }

    fn guide(&mut self, topic: Topic) {
        self.out.push(format!(
            "guide: ferrule guide show {} --slug {}",
            topic.name(),
            self.run.slug
        ));
    }

    fn gate_guide(&mut self) {
        if self.at == At::Replan {
            self.guide(Topic::Replan);
        } else {
            self.guide(Topic::Gate2);
        }
    }
}

/// The events that move a run through its reviews and CI.
const CYCLE: [Name; 10] = [
    Name::PlanReview,
    Name::Review,
    Name::Ci,
    Name::Replan,
    Name::ReplanApproved,
    Name::Commit,
    Name::Gauntlet,
    Name::Pushed,
    Name::Pr,
    Name::Stop,
];

/// An event that marks where the run stands: a status line that repeats the
/// newest one is a retry, whereas anything of the cycle (or the spawn of the
/// plan reviewer that `ready` logs) since means the run moved on.
fn marks(e: &Event) -> bool {
    e.name == "spawn" || Name::parse(&e.name).is_some_and(|n| CYCLE.contains(&n))
}

/// Whether the newest event of the cycle, a question stop and a
/// pre-authorized re-plan aside, is a plan review that left minors.
pub(crate) fn minors_pending(events: &[Event]) -> bool {
    events
        .iter()
        .rfind(|e| {
            marks(e)
                && !matches!(
                    e.typed(),
                    Typed::Stop {
                        kind: Some("question"),
                        ..
                    } | Typed::ReplanApproved(Grant::PreAuthorized)
                )
        })
        .is_some_and(|e| {
            matches!(e.typed(), Typed::PlanReview(_))
                && e.arg("minors").and_then(|m| m.parse::<u64>().ok()) > Some(0)
        })
}

/// The events after the newest `replan from=` line, all without one.
pub(crate) fn since_replan(events: &[Event]) -> &[Event] {
    let from = events.iter().rposition(is_replan).map_or(0, |i| i + 1);
    &events[from..]
}

/// A `replan from=…` line.
fn is_replan(e: &Event) -> bool {
    matches!(e.typed(), Typed::Replan { from: Some(_) })
}

/// A status line's number. 0 when absent or unreadable.
fn number(v: Option<&str>) -> u64 {
    v.and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The newest line of a branch review, which is any review line whose scope
/// is neither a stage nor a batch.
pub(crate) fn last_branch_review(events: &[Event]) -> Option<&Event> {
    events.iter().rfind(|e| is_branch_review(e))
}

fn is_branch_review(e: &Event) -> bool {
    matches!(e.typed(), Typed::Review { .. }) && !matches!(e.arg("scope"), Some("stage" | "batch"))
}

/// Refuses an agent's answer while a step before it is missing.
fn check_steps(
    db: &Board,
    layout: &Layout,
    slug: &str,
    at: At,
    word: &str,
    status: &Status,
) -> Result<(), Error> {
    let point = match (at, word) {
        (At::Gate1, "ready" | "no-diff") => Point::AgentReady {
            asker: Asker::Author,
            minors: None,
        },
        (At::Gate2 | At::Replan, "ready") => Point::AgentReady {
            asker: Asker::Planner,
            minors: status.minors.as_deref(),
        },
        (At::Stage | At::Gate3, "findings" | "clean") => Point::Reviewed {
            branch: at == At::Gate3,
            axes: status.axes.as_deref(),
        },
        (At::Gate4, "ready") => Point::PrText {
            follow_ups: status.follow_ups.as_deref(),
        },
        _ => return Ok(()),
    };
    let config = Config::load(&layout.root).unwrap_or_default();
    let skipped = db.read(|r| steps::skipped(&r.run(layout, slug), &config, point))?;
    skipped.map_or(Ok(()), |s| Err(Error::Skipped(s)))
}

/// The stage a stage review's status line names. A run with step checks has
/// to name it.
fn reviewed_stage(
    db: &Board,
    layout: &Layout,
    slug: &str,
    at: At,
    word: &str,
    status: &Status,
) -> Result<Option<u32>, Error> {
    if at != At::Stage || !matches!(word, "findings" | "clean") {
        return Ok(None);
    }
    let unnamed = || Error::Reviewed {
        slug: slug.to_owned(),
    };
    let (stages, checked) = db.read(|r| {
        let run = r.run(layout, slug);
        Ok::<_, rusqlite::Error>((run.stages()?, run.field("steps")?))
    })?;
    let Some(named) = status.reviewed.as_deref() else {
        return match checked.as_deref() {
            Some("checked") => Err(unnamed()),
            _ => Ok(None),
        };
    };
    stages
        .iter()
        .find(|c| named == format!("s{}", c.n))
        .map(|c| Some(c.n))
        .ok_or_else(unnamed)
}

/// The stage the review being taken read. A run without step checks may not
/// name it, and then it is the lowest one not done.
fn under_review(c: &Ctx) -> rusqlite::Result<Option<u32>> {
    match c.reviewed {
        Some(n) => Ok(Some(n)),
        None => c.run.read(|r| r.open_stage()),
    }
}

/// The stage a branch review is the review point of: the run's highest
/// numbered one, while it is not done.
fn last_stage_open(c: &Ctx) -> rusqlite::Result<Option<u32>> {
    let last = c.run.read(|r| r.stages())?.into_iter().max_by_key(|s| s.n);
    Ok(last.filter(|s| s.state != State::Done).map(|s| s.n))
}

/// Decides the next step. Returns the lines to print.
pub fn next(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    at: At,
    status: &Status,
    now: &str,
) -> Result<Vec<String>, Error> {
    let word = status.word(at)?;
    if db.read(|r| r.state(slug))?.is_none() {
        return Err(Error::Card);
    }
    check_steps(db, layout, slug, at, &word, status)?;
    let reviewed = reviewed_stage(db, layout, slug, at, &word, status)?;
    let events = db.read(|r| r.events(slug, &[]))?;
    let window: &[Event] = if at == At::Gate2 {
        &events
    } else {
        since_replan(&events)
    };
    let plan_reviews: Vec<&str> = window
        .iter()
        .filter_map(|e| match e.typed() {
            Typed::PlanReview(v) => Some(v),
            _ => None,
        })
        .collect();
    let mut round = plan_reviews.len() + 1;
    let count = number(status.count.as_deref());
    let minors = number(status.minors.as_deref());
    // A retried plan review verdict is the same round, not the next.
    if matches!(at, At::Gate2 | At::Replan)
        && let Some(last) = events.iter().rfind(|e| marks(e))
        && matches!(last.typed(), Typed::PlanReview(v) if v == word)
        && (word == "clean" || last.arg("count").and_then(|c| c.parse().ok()) == Some(count))
        && let Some(r) = last.arg("round").and_then(|r| r.parse().ok())
    {
        round = r;
    }
    let mut c = Ctx {
        run: RunHandle::new(db, layout, slug, now),
        at,
        reviewed,
        out: Vec::new(),
    };
    let mut branch_clean = false;
    match (at, word.as_str()) {
        (At::Gate1, "ready" | "no-diff") => gate1_decision(&mut c, status)?,
        (At::Gate1 | At::Gate2 | At::Replan | At::Gate4, "question") => {
            c.next("relay", None);
            c.act("relay the question file to the user and resume the agent with the answers");
            c.guide(Topic::Question);
        }
        (At::Gate2 | At::Replan, "arch-gap") => {
            c.next("arch-gap", None);
            c.act("spawn the architect, then resume the planner with its summary");
            c.gate_guide();
        }
        (At::Gate2 | At::Replan, "split") => {
            c.next("split", None);
            c.act("handle the split request");
            c.guide(Topic::Split);
        }
        (At::Gate2 | At::Replan, "behavior-change") => {
            c.next("behavior-change", None);
            c.act(
                "the plan found a behavior change in a non-behavior run: back to the spec author",
            );
            c.guide(Topic::Principles);
        }
        (At::Gate2 | At::Replan, "ready") => {
            plan_ready(&mut c, &events, plan_reviews.last() == Some(&"findings"))?;
        }
        (At::Gate2 | At::Replan, "findings" | "clean") => {
            plan_review(&mut c, &word, round, count, minors, &events)?;
        }
        (At::Gate2, "new" | "reuse") => gate2_decision(&mut c, &word, status)?,
        (At::Stage, "findings") if count > 0 => stage_findings(&mut c, count)?,
        (At::Stage, "findings" | "clean") => stage_clean(&mut c, minors)?,
        (At::Gate3, "findings") if count > 0 => branch_findings(&mut c, count)?,
        (At::Gate3, "findings" | "clean") => branch_clean = true,
        (At::Gate4, "ready") => {
            c.next("stop", None);
            c.run(&format!("ferrule prompt render {slug} gate4"));
            c.act("show the gate 4 stop and wait for the user's approval");
            c.guide(Topic::Gate4);
        }
        (At::Ci, ci) => ci_result(&mut c, ci)?,
        (At::Checks, "done" | "none") => checks_decision(&mut c)?,
        _ => return Err(Error::Unknown(word)),
    }
    if branch_clean {
        branch_resolved(&mut c, window, minors)?;
    }
    Ok(c.out)
}

/// The design checks ended a run: findings below the cap are copied into the
/// loop file and relayed to the architect, otherwise the stop is next. A
/// pass-back already pending is relayed again from the loop. Logs nothing.
fn checks_decision(c: &mut Ctx) -> Result<(), Error> {
    let after = check::Loop::load(c.run.layout, c.run.slug).checks_done()?;
    let (gate, topic) = if c.run.read(|r| r.kind())? == RunKind::Epic {
        ("epic", Topic::Epic)
    } else {
        ("arch", Topic::Architecture)
    };
    let relative = |p: &std::path::Path| {
        p.strip_prefix(&c.run.layout.root)
            .unwrap_or(p)
            .display()
            .to_string()
    };
    if let AfterChecks::PassBack { check_run, results } = after {
        let paths: Vec<String> = results.iter().map(|p| relative(p)).collect();
        c.out.push(format!("next=pass-back run={check_run}"));
        c.act(&format!(
            "relay to the architect: fix each finding or mark it Needs user (C<n>/Z<n> in each file's Findings: order), then answer status=ready … fixed=<IDs|-> needs-user=<IDs|-> · check results: {}",
            paths.join(", ")
        ));
    } else {
        c.next("stop", None);
        c.run(&format!("ferrule prompt render {} {gate}", c.run.slug));
        c.act(if gate == "epic" {
            "draft the epic issue (step 3), then show the epic stop"
        } else {
            "show the architecture stop and wait for the user's answer"
        });
    }
    c.guide(topic);
    Ok(())
}

/// The planner is ready: the plan reviewer is spawned, unless the review
/// before left minors, which the planner just fixed.
fn plan_ready(c: &mut Ctx, events: &[Event], after_findings: bool) -> Result<(), Error> {
    // A missing plan.md is left to the approval, which refuses it.
    if let Ok(stages) = c.run.layout.run(c.run.slug).plan() {
        let from = match c.at {
            At::Replan => events.iter().rev().find_map(|e| match e.typed() {
                Typed::Replan { from: Some(f) } => f.strip_prefix('s')?.parse().ok(),
                _ => None,
            }),
            _ => None,
        };
        gate::check_order(&stages).map_err(|order| Error::StageOrder { order, from })?;
    }
    if minors_pending(events) {
        if c.at == At::Gate2 {
            ask_issue(c);
            return Ok(());
        }
        return replan_decision(c, events);
    }
    c.log(&Entry::Spawn {
        agent: "plan-reviewer",
    })?;
    if after_findings {
        c.next("follow-up", None);
        c.act("spawn the plan reviewer again for a follow-up round");
    } else {
        c.next("review", None);
        c.act("spawn the plan reviewer");
    }
    c.gate_guide();
    Ok(())
}

/// A plan review's verdict: logged with its round. A third round, a clean
/// review or one with no blocking finding ends the review. Minors left go
/// to the planner first.
fn plan_review(
    c: &mut Ctx,
    word: &str,
    round: usize,
    count: u64,
    minors: u64,
    events: &[Event],
) -> Result<(), Error> {
    c.log(&Entry::PlanReview {
        findings: (word == "findings").then_some(count),
        round,
        minors,
    })?;
    if word == "findings" && count > 0 && round <= 2 {
        c.next("revise", None);
        let dir = format!(".ferrule/runs/{}", c.run.slug);
        c.run(&format!("cp {dir}/plan.md {dir}/plan.prev.md"));
        c.act("resume the planner with the review file");
        c.gate_guide();
        return Ok(());
    }
    if minors > 0 && (word == "clean" || count == 0) {
        let then = if c.at == At::Gate2 { "issue" } else { "replan" };
        minors_step(c, minors, then, None, "planner");
        c.gate_guide();
        return Ok(());
    }
    if c.at == At::Gate2 {
        ask_issue(c);
        Ok(())
    } else {
        replan_decision(c, events)
    }
}

/// Whether the open stage's review point is a batch: the scope a stage
/// review's events carry, `stage` when no stage is open.
fn review_scope(c: &Ctx) -> rusqlite::Result<&'static str> {
    let Some(n) = under_review(c)? else {
        return Ok("stage");
    };
    let main =
        Config::load(&c.run.layout.root).map_or_else(|_| "main".to_owned(), |c| c.main_branch);
    let point = c.run.read(|r| {
        let wt = r.worktree()?;
        crate::run::tier::review_point(r.reader(), &wt, c.run.slug, n, &main)
    })?;
    Ok(match point {
        ReviewPoint::Batch(_) => "batch",
        _ => "stage",
    })
}

/// Whether `e` is a stage or batch review line.
fn is_stage_review(e: &Event) -> bool {
    matches!(
        e.typed(),
        Typed::Review {
            scope: Some("stage" | "batch"),
            ..
        }
    )
}

/// A stage or batch review with open findings: logged with its scope and
/// round. A retry (the newest cycle event is the same open line) keeps its
/// round and logs nothing again.
fn stage_findings(c: &mut Ctx, count: u64) -> Result<(), Error> {
    let scope = review_scope(c)?;
    let stage = under_review(c)?;
    let name = stage.map(|n| format!("s{n}"));
    // A line without `stage=` was logged before reviews named their stage.
    let same_stage = |e: &Event| e.arg("stage").is_none_or(|s| Some(s) == name.as_deref());
    let events = c.run.read(|r| r.events(&[]))?;
    let retried = events
        .iter()
        .rfind(|e| marks(e))
        .filter(|e| is_stage_review(e) && e.arg("scope") == Some(scope) && same_stage(e))
        .and_then(|e| match e.typed() {
            Typed::Review {
                result: Review::Open(n),
                round,
                ..
            } if n == count => round,
            _ => None,
        });
    let round = if let Some(r) = retried {
        r
    } else {
        let since = events
            .iter()
            .rposition(|e| {
                is_stage_review(e)
                    && same_stage(e)
                    && matches!(
                        e.typed(),
                        Typed::Review {
                            result: Review::Clean,
                            ..
                        }
                    )
            })
            .map_or(0, |i| i + 1);
        1 + events[since..]
            .iter()
            .filter(|e| is_stage_review(e) && same_stage(e))
            .count()
    };
    c.log(&Entry::Review {
        result: Review::Open(count),
        scope: Some(scope),
        stage,
        round: Some(round),
        minors: 0,
    })?;
    c.next("fix", None);
    c.act("move the stage card to inprogress, resume its implementer with the review file, then the gauntlet and the same reviewer's follow-up");
    c.guide(Topic::StageReview);
    Ok(())
}

/// A clean stage or batch review: logged, then its stop, after the minors
/// fix when it left any.
fn stage_clean(c: &mut Ctx, minors: u64) -> Result<(), Error> {
    let scope = review_scope(c)?;
    let stage = under_review(c)?;
    c.log(&Entry::Review {
        result: Review::Clean,
        scope: Some(scope),
        stage,
        round: None,
        minors,
    })?;
    announce(c, "stage-stop", None, minors);
    stage_stop_lines(c, stage);
    Ok(())
}

/// The lines of a stage stop decision. `None` when no stage is open.
fn stage_stop_lines(c: &mut Ctx, n: Option<u32>) {
    let slug = c.run.slug;
    let n = n.map_or_else(|| "s<n>".to_owned(), |n| format!("s{n}"));
    c.run(&format!("ferrule stage stop {slug} {n} --threads <n>"));
    c.act("run the stage stop decision with the PR thread count");
    c.guide(Topic::StageReview);
}

/// The next step, or the minors fix step ahead of it.
fn announce(c: &mut Ctx, word: &str, reason: Option<&str>, minors: u64) {
    if minors > 0 {
        minors_step(c, minors, word, reason, "implementer");
    } else {
        c.next(word, reason);
    }
}

/// A clean review left minors: the implementer fixes them, no review
/// follows, then the step `then` names.
fn minors_step(c: &mut Ctx, minors: u64, then: &str, reason: Option<&str>, fixer: &str) {
    match reason {
        Some(r) => c.out.push(format!("next=minors then={then} reason={r}")),
        None => c.out.push(format!("next=minors then={then}")),
    }
    let tail = if fixer == "planner" {
        "answer `ferrule gate next` with its status line"
    } else {
        "the step below"
    };
    c.act(&format!(
        "resume the {fixer} to fix the minors the verdict lists (count {minors}), with no review after the fix, then {tail}"
    ));
}

fn branch_findings(c: &mut Ctx, count: u64) -> Result<(), Error> {
    let stage = last_stage_open(c)?;
    c.log(&Entry::Review {
        result: Review::Open(count),
        scope: Some("branch"),
        stage,
        round: None,
        minors: 0,
    })?;
    c.next("fix", None);
    if c.run.read(|r| r.open_stage())?.is_some() {
        c.act("resume the implementer on the findings, then the gauntlet and the same reviewer's follow-up");
        c.guide(Topic::StageReview);
    } else {
        c.act("move the implicated stage to inprogress, resume its implementer, gauntlet, then a fresh branch review");
        c.guide(Topic::Gate3);
    }
    Ok(())
}

fn ci_result(c: &mut Ctx, ci: &str) -> Result<(), Error> {
    c.log(&Entry::Ci {
        code: ci.to_owned(),
    })?;
    let slug = c.run.slug;
    if ci == "0" {
        c.next("done", None);
        c.run(&format!("ferrule run cleanup {slug}"));
        c.act("clean up the run");
        c.guide(Topic::Cleanup);
    } else {
        c.next("fix", None);
        let branch = c.run.read(|r| r.branch())?.unwrap_or_default();
        c.run(&format!("ferrule ci failed {branch}"));
        c.act("read the failed workflow and fix it");
        c.guide(Topic::Gate4);
    }
    Ok(())
}

fn ask_issue(c: &mut Ctx) {
    c.next("issue", None);
    c.act("ask the spec author for the tracking issue");
    c.guide(Topic::Gate2);
}

/// The spec author's brief: an epic-sized one, or one whose size asks for
/// separate early stops, stops. A small one goes to the architect, a
/// one-entry one to the planner.
fn gate1_decision(c: &mut Ctx, status: &Status) -> Result<(), Error> {
    let slug = c.run.slug;
    if status.size.as_deref() == Some("epic") {
        c.next("stop", None);
        c.run(&format!(
            "ferrule prompt render {slug} gate1 --epic --reason <the author's reason>"
        ));
        c.act("show the gate 1 stop and wait for the user's approval");
        c.guide(Topic::Gate1);
        return Ok(());
    }
    match stops::early_stops(c.run.layout, slug) {
        EarlyStops::Separate => {
            c.next("stop", None);
            c.run(&format!("ferrule prompt render {slug} gate1"));
            c.act("show the gate 1 stop and wait for the user's approval");
            c.guide(Topic::Gate1);
        }
        EarlyStops::Combined => {
            c.log(&Entry::Spawn { agent: "architect" })?;
            c.next("arch", None);
            c.act("spawn the architect; the brief is approved at the architecture stop");
            c.guide(Topic::Architecture);
        }
        EarlyStops::Gate2Only => {
            c.log(&Entry::Spawn { agent: "planner" })?;
            c.next("plan", None);
            c.run(&format!("ferrule board set {slug} arch=skipped"));
            c.act("spawn the planner; the brief is approved at gate 2's stop");
            c.guide(Topic::Gate2);
        }
    }
    Ok(())
}

/// Gate 2 stops when the brief asks for separate early stops, when no
/// architecture stop was approved, when the plan stop was asked for, when a Needs user item is open or when
/// the run reuses an issue, else it is a notice.
fn gate2_decision(c: &mut Ctx, word: &str, status: &Status) -> rusqlite::Result<()> {
    let issue = status.issue.as_deref().unwrap_or("new");
    let reason = if stops::early_stops(c.run.layout, c.run.slug) == EarlyStops::Separate {
        Some("size")
    } else if !board::is_date(c.run.read(|r| r.field("arch"))?.as_deref()) {
        Some("no-arch-stop")
    } else if c.run.read(|r| r.field("plan-stop"))?.as_deref() == Some("yes") {
        Some("plan-stop")
    } else if c.run.layout.run(c.run.slug).needs_user() {
        Some("needs-user")
    } else if word == "reuse" {
        Some("reuse")
    } else {
        None
    };
    let slug = c.run.slug;
    if let Some(r) = reason {
        c.next("stop", Some(r));
        c.run(&format!(
            "ferrule prompt render {slug} gate2 --issue {issue}"
        ));
        c.act("show the gate 2 stop and wait for the user's approval");
    } else {
        c.next("notice", None);
        c.run(&format!(
            "ferrule prompt render {slug} gate2-notice --issue new"
        ));
        c.act("show the notice without stopping, then act on approval as if given");
    }
    c.guide(Topic::Gate2);
    Ok(())
}

/// A re-plan asked at gate 4 goes on without stopping when nothing the
/// user approved moved, else it stops.
fn replan_decision(c: &mut Ctx, events: &[Event]) -> Result<(), Error> {
    let mut from = "";
    let mut gate_before_replan = None;
    let mut last_gate = None;
    for e in events {
        match e.typed() {
            Typed::Replan { from: Some(f) } => {
                from = f;
                gate_before_replan = last_gate;
            }
            Typed::Stop { gate, .. } => last_gate = Some(gate),
            _ => {}
        }
    }
    let ar = c
        .run
        .layout
        .run(c.run.slug)
        .rev(Artifact::ArchitectureSummary);
    let arch_rev: u32 = c
        .run
        .read(|r| r.reader().last_value(c.run.slug, Name::ArchRev))?
        .and_then(|r| r.parse().ok())
        .unwrap_or(0);
    let arch_moved = ar.is_some_and(|ar| ar > arch_rev);
    let reason = if gate_before_replan.flatten() != Some("gate4") {
        Some("not-gate4")
    } else if c.run.layout.run(c.run.slug).needs_user() {
        Some("needs-user")
    } else if arch_moved {
        Some("arch-moved")
    } else {
        None
    };
    let slug = c.run.slug;
    if let Some(r) = reason {
        c.next("stop", Some(r));
        c.run(&format!(
            "ferrule prompt render {slug} replan --from {from}"
        ));
        c.act("show the re-plan stop and wait for the user's approval");
    } else {
        c.log(&Entry::ReplanApproved(Grant::PreAuthorized))?;
        c.next("notice", None);
        c.run(&format!(
            "ferrule prompt render {slug} replan-notice --from {from}"
        ));
        c.act("show the notice without stopping, then continue with the re-planned stages");
    }
    c.guide(Topic::Replan);
    Ok(())
}

/// A clean branch review: resolves the findings it followed up, then the
/// next stage's stop decision, or the PR.
fn branch_resolved(c: &mut Ctx, window: &[Event], minors: u64) -> Result<(), Error> {
    let mut first: Option<String> = None;
    let reviews = window
        .iter()
        .filter(|e| is_branch_review(e))
        .filter_map(|e| match e.typed() {
            Typed::Review { result, .. } => Some(result),
            _ => None,
        });
    for v in reviews {
        if v.settles() {
            first = None;
        } else if first.is_none() {
            first = v.open_findings();
        }
    }
    let stage = last_stage_open(c)?;
    c.log(&Entry::Review {
        result: first.map_or(Review::Clean, |n| Review::resolving(&n)),
        scope: None,
        stage,
        round: None,
        minors,
    })?;
    let open = c.run.read(|r| r.open_stage())?;
    if let Some(n) = stage.or(open) {
        announce(c, "stage-stop", None, minors);
        stage_stop_lines(c, Some(n));
    } else {
        let reason = c
            .run
            .layout
            .run(c.run.slug)
            .needs_user()
            .then_some("needs-user");
        announce(c, "pr", reason, minors);
        c.act("spawn the spec author for the PR body");
        c.guide(Topic::Gate4);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;
    use crate::card::board::testing as board;

    #[test]
    fn ut_status_tokens_from_one_or_many_words() {
        let one = Status::parse(&["status=findings count=2 user=0 file=x".to_owned()]);
        let many = Status::parse(&[
            "status=findings".to_owned(),
            "count=2".to_owned(),
            "stage=[s2]".to_owned(),
        ]);
        assert_eq!(one.status.as_deref(), Some("findings"));
        assert_eq!(one.count, many.count);
        assert_eq!(many.issue, None);
    }

    /// `parse` fills `minors` from a status line.
    #[test]
    fn ut_status_reads_minors() {
        let s = Status::parse(&["status=clean minors=2".to_owned()]);
        assert_eq!(s.minors.as_deref(), Some("2"));
    }

    /// GA-R-100 — a clean line at stage, gate3, gate2 and replan needs a numeric minors=.
    #[test]
    fn ut_clean_needs_minors_at_review_positions() {
        let st = |w: &str| Status::parse(&[w.to_owned()]);
        for (at, line) in [
            (At::Stage, "status=clean"),
            (At::Gate3, "status=clean"),
            (At::Gate3, "status=findings count=0"),
            (At::Stage, "status=clean minors=x"),
            (At::Gate2, "status=clean"),
            (At::Gate2, "status=findings count=0"),
            (At::Replan, "status=clean"),
            (At::Replan, "status=clean minors=x"),
        ] {
            assert!(matches!(st(line).word(at), Err(Error::Usage)), "{line}");
        }
        for (at, line) in [
            (At::Stage, "status=clean minors=0"),
            (At::Stage, "status=findings count=2"),
            (At::Gate2, "status=clean minors=0"),
            (At::Replan, "status=findings count=1"),
        ] {
            assert!(st(line).word(at).is_ok(), "{line}");
        }
    }

    /// A review value that does not print back still opens a branch review,
    /// and still ends one.
    #[test]
    fn ut_old_review_values_count_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "ns", State::InProgress, &[], "t").unwrap();
        board::insert_body(&mut db, "ns", "t", "review=03-open scope=branch");
        let layout = Layout {
            root: dir.path().to_owned(),
        };
        let mut c = Ctx {
            run: RunHandle::new(&mut db, &layout, "ns", "2026-10-05T09:00"),
            at: At::Gate3,
            reviewed: None,
            out: Vec::new(),
        };
        let window = board::events(c.run.db, "ns", &[]).unwrap();
        branch_resolved(&mut c, &window, 0).unwrap();
        assert!(c.out.contains(&"logged: review=03-resolved".to_owned()));
        board::insert_body(c.run.db, "ns", "t", "review=03-resolved");
        let window = board::events(c.run.db, "ns", &[]).unwrap();
        c.out.clear();
        branch_resolved(&mut c, &window, 0).unwrap();
        assert!(c.out.contains(&"logged: review=clean".to_owned()));
    }

    /// A retried stage finding keeps the round of the newest line. A line
    /// with no round, or one that is no number, counts as an earlier round.
    #[test]
    fn ut_retried_stage_findings_keep_their_round() {
        for (stored, logged) in [
            ("review=2-open scope=stage round=5", None),
            ("review=2-open scope=stage", Some(2)),
            ("review=2-open scope=stage round=x", Some(2)),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut db = Board::memory().unwrap();
            board::create(&mut db, "ns", State::InProgress, &[], "t").unwrap();
            board::insert_body(&mut db, "ns", "t", stored);
            let layout = Layout {
                root: dir.path().to_owned(),
            };
            let mut c = Ctx {
                run: RunHandle::new(&mut db, &layout, "ns", "2026-10-05T09:00"),
                at: At::Stage,
                reviewed: None,
                out: Vec::new(),
            };
            stage_findings(&mut c, 2).unwrap();
            let got: Vec<&String> = c.out.iter().filter(|l| l.starts_with("logged:")).collect();
            let want: Vec<String> = logged
                .map(|k| format!("logged: review=2-open scope=stage round={k}"))
                .into_iter()
                .collect();
            assert_eq!(got, want.iter().collect::<Vec<_>>(), "{stored}");
        }
    }

    /// Pins that a stage review and a branch review name the stage that is
    /// still open, and no stage once all are done.
    #[test]
    fn ut_review_names_the_open_stage() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "ns", State::InProgress, &[], "t").unwrap();
        board::create(&mut db, "ns.s1", State::Done, &[], "t").unwrap();
        board::create(&mut db, "ns.s2", State::InReview, &[], "t").unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let mut c = Ctx {
            run: RunHandle::new(&mut db, &layout, "ns", "2026-10-05T09:00"),
            at: At::Stage,
            reviewed: None,
            out: Vec::new(),
        };
        stage_findings(&mut c, 1).unwrap();
        stage_clean(&mut c, 0).unwrap();
        branch_findings(&mut c, 2).unwrap();
        let logged: Vec<&str> = c
            .out
            .iter()
            .filter_map(|l| l.strip_prefix("logged: "))
            .collect();
        assert_eq!(
            logged,
            [
                "review=1-open scope=stage stage=s2 round=1",
                "review=clean scope=stage stage=s2",
                "review=2-open scope=branch stage=s2",
            ]
        );
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "ns", State::InProgress, &[], "t").unwrap();
        board::create(&mut db, "ns.s1", State::Done, &[], "t").unwrap();
        let mut c = Ctx {
            run: RunHandle::new(&mut db, &layout, "ns", "2026-10-05T09:00"),
            at: At::Stage,
            reviewed: None,
            out: Vec::new(),
        };
        branch_findings(&mut c, 3).unwrap();
        assert!(
            c.out
                .contains(&"logged: review=3-open scope=branch".to_owned()),
            "{:?}",
            c.out
        );
    }

    /// Pins what the next step makes of an empty field: a CI failure names
    /// an empty branch, and the design checks of an empty `kind` lead to the
    /// architecture stop.
    #[test]
    fn ut_next_reads_empty_branch_and_kind() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let mut db = Board::memory().unwrap();
        let fields = [
            ("branch".to_owned(), String::new()),
            ("kind".to_owned(), String::new()),
        ];
        let now = "2026-10-05T09:00";
        board::create(&mut db, "ns", State::InProgress, &fields, now).unwrap();
        let mut go = |at, line: &str| {
            let status = Status::parse(&[line.to_owned()]);
            next(&mut db, &layout, "ns", at, &status, now).unwrap()
        };
        let ci = go(At::Ci, "ci=1");
        assert!(ci.contains(&"run: ferrule ci failed ".to_owned()), "{ci:?}");
        let checks = go(At::Checks, "status=done");
        assert!(
            checks.contains(&"run: ferrule prompt render ns arch".to_owned()),
            "{checks:?}"
        );
    }

    /// A log line the board rejects is an error and is not reported as
    /// logged. A line logged twice in a row is stored once.
    #[test]
    fn ut_a_log_line_the_vocabulary_rejects_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "ns", State::InProgress, &[], "2026-10-05T09:00").unwrap();
        let layout = Layout {
            root: dir.path().to_owned(),
        };
        let mut c = Ctx {
            run: RunHandle::new(&mut db, &layout, "ns", "2026-10-05T09:00"),
            at: At::Gate2,
            reviewed: None,
            out: Vec::new(),
        };
        let late = "2026-10-05T09:00".repeat(12);
        let clean = Entry::PlanReview {
            findings: None,
            round: 1,
            minors: 0,
        };
        c.run.now = &late;
        assert!(matches!(
            c.log(&clean),
            Err(Error::Board(WriteError {
                cause: Cause::Rejected(_),
                ..
            }))
        ));
        assert!(c.out.is_empty());
        c.run.now = "2026-10-05T09:00";
        assert!(c.log(&clean).is_ok());
        assert!(c.log(&clean).is_ok());
        assert_eq!(c.out, ["logged: plan-review=clean round=1"]);
    }
}
