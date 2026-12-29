//! The steps ferrule checks: an important step leaves a line, and ferrule
//! refuses the step after it while the line is missing.

use crate::artifacts::{self, Artifact, By};
use crate::card::board::Event;
use crate::card::entry::Entry;
use crate::card::typed::{Name, Review, Typed};
use crate::config::Config;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::Error;
use crate::run::gate;
use crate::run::next;
use crate::run::record::RunRecord;
use crate::store::{self, Board};

/// An important step of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The causes of a bug, listed before one is tested.
    Causes,
    /// The user's answers, recorded as `(user)` decisions.
    Answers,
    /// A review of the plan.
    PlanReview,
    /// The minor findings of a review, fixed.
    Minors,
    /// A stage's tier and review point.
    Tier,
    /// The review of a stage at a review point.
    Review,
    /// The decision whether a reviewed stage stops.
    StopDecision,
    /// The user's approval of a stopped stage.
    StageApproval,
}

impl Step {
    /// Every step ferrule checks.
    pub const ALL: [Step; 8] = [
        Step::Causes,
        Step::Answers,
        Step::PlanReview,
        Step::Minors,
        Step::Tier,
        Step::Review,
        Step::StopDecision,
        Step::StageApproval,
    ];

    /// The word after `step=`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Step::Causes => "causes",
            Step::Answers => "answers",
            Step::PlanReview => "plan-review",
            Step::Minors => "minors",
            Step::Tier => "tier",
            Step::Review => "review",
            Step::StopDecision => "stop-decision",
            Step::StageApproval => "stage-approval",
        }
    }

    /// What it leaves, such as `causes=<n>`.
    #[must_use]
    pub fn leaves(self) -> &'static [&'static str] {
        match self {
            Step::Causes => &["causes=<n>"],
            Step::Answers => &["(user)"],
            Step::PlanReview => &["plan-review="],
            Step::Minors => &["minors-fixed=<n>", "minors=<n>"],
            Step::Tier => &["tier="],
            Step::Review => &["review="],
            Step::StopDecision => &["stop="],
            Step::StageApproval => &["approved=stage"],
        }
    }
}

/// An agent whose questions the user answers before its `ready`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// The spec author.
    Author,
    /// The architect.
    Architect,
    /// The planner.
    Planner,
}

impl Asker {
    /// Its name without `fe-`.
    fn word(self) -> &'static str {
        match self {
            Asker::Author => "author",
            Asker::Architect => "architect",
            Asker::Planner => "planner",
        }
    }
}

/// What is about to happen, and needs the steps before it done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point<'a> {
    /// `diagnosis=reproduced` is about to be set.
    Diagnosed,
    /// An agent's `ready` is about to be taken.
    AgentReady {
        /// The agent.
        asker: Asker,
        /// The `minors=` of its status line, read for the planner only.
        minors: Option<&'a str>,
    },
    /// A gate 2 or re-plan stop or notice.
    PlanStop,
    /// This stage is about to move to done.
    StageDone(u32),
}

/// A step a run went past without its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The step that was skipped.
    pub step: Step,
    /// The line it lacks, one of `step.leaves()`.
    pub line: &'static str,
    /// The stage the step belongs to, if it belongs to one.
    pub stage: Option<u32>,
    /// The run's slug.
    pub slug: String,
    /// The stage is the run's last one, which the branch review reviews.
    pub last: bool,
}

impl Skipped {
    /// The hint names the step, who does it and `line`.
    #[must_use]
    pub fn refusal(&self, verb: &'static str) -> Refusal {
        let Skipped { line, slug, .. } = self;
        let stage = self.stage.unwrap_or_default();
        let hint = match self.step {
            Step::Answers => format!(
                "resume the agent that asked: append one `{line}` line to decisions.md per answer of the user, then answer again"
            ),
            Step::PlanReview => format!(
                "`ferrule gate next {slug} <gate2|replan> <status line>` with the plan reviewer's line logs {line}: spawn fe-reviewer first, scope `plan`, or `plan from s<n>` at a re-plan"
            ),
            Step::Minors if self.stage.is_none() => {
                format!("resume fe-planner: fix the minors, then answer `status=ready` with {line}")
            }
            Step::Minors => format!(
                "resume fe-implementer: fix the minors, then log {line} on card {slug}.s{stage}"
            ),
            Step::Tier => {
                format!("`ferrule stage tier {slug} s{stage}` logs {line} on the stage card")
            }
            Step::Review if self.last => format!(
                "`ferrule gate next {slug} gate3 <status line>` with the branch review's clean line logs {line}: review the branch and fix its findings first"
            ),
            Step::Review => format!(
                "`ferrule gate next {slug} stage reviewed=s{stage} <status line>` with the reviewer's clean line logs {line}: review the stage and fix its findings first"
            ),
            Step::StopDecision => format!(
                "`ferrule stage stop {slug} s{stage} --threads <n>` logs auto= or {line} on the stage card"
            ),
            Step::StageApproval => format!(
                "`ferrule gate approve {slug} stage` logs {line}, once the stage stop is answered"
            ),
            Step::Causes => format!(
                "resume fe-prober: list the causes in diagnosis.md, then `ferrule run causes {slug}` logs {line} on the run card"
            ),
        };
        let mut refusal = Refusal::new(verb, "step").field("step", self.step.name());
        if let Some(n) = self.stage {
            refusal = refusal.field("stage", format!("s{n}"));
        }
        refusal.hint(hint)
    }
}

/// The first step `point` needs that the run has not done. None for a run
/// whose card does not say `steps: checked`.
///
/// # Errors
/// The board failed.
pub fn skipped(
    run: &RunRecord<'_>,
    _config: &Config,
    point: Point<'_>,
) -> Result<Option<Skipped>, store::Error> {
    if run.field("steps")?.as_deref() != Some("checked") {
        return Ok(None);
    }
    let events = run.events(&[])?;
    let step = match point {
        Point::Diagnosed => run
            .events(&[Name::Causes])?
            .is_empty()
            .then_some(Step::Causes),
        Point::AgentReady { asker, minors } => {
            if answers_missing(run, &events, asker) {
                Some(Step::Answers)
            } else {
                let named = minors.is_some_and(|m| m.parse::<u64>().is_ok());
                (asker == Asker::Planner && !named && next::minors_pending(&events))
                    .then_some(Step::Minors)
            }
        }
        Point::PlanStop => (!next::since_replan(&events)
            .iter()
            .any(|e| matches!(e.typed(), Typed::PlanReview(_))))
        .then_some(Step::PlanReview),
        Point::StageDone(n) => undone(run, n)?,
    };
    let last = match point {
        Point::StageDone(n) => is_last(run, n)?,
        _ => false,
    };
    Ok(step.map(|step| {
        let (line, stage) = match point {
            // The planner names its minors, the implementer logs them.
            Point::AgentReady { .. } if step == Step::Minors => (step.leaves()[1], None),
            Point::StageDone(n) => (step.leaves()[0], Some(n)),
            _ => (step.leaves()[0], None),
        };
        Skipped {
            step,
            line,
            stage,
            slug: run.slug().to_owned(),
            last,
        }
    }))
}

/// Whether no stage of the run comes after `n`, among its cards and in its
/// plan: a re-plan may list a stage that has no card yet.
fn is_last(run: &RunRecord<'_>, n: u32) -> Result<bool, store::Error> {
    let plan = std::fs::read_to_string(run.artifacts().path(Artifact::Plan)).unwrap_or_default();
    Ok(run.stages()?.iter().all(|c| c.n <= n) && gate::plan_stages(&plan).iter().all(|s| s.n <= n))
}

/// The first step stage `n` lacks before it is done.
fn undone(run: &RunRecord<'_>, n: u32) -> Result<Option<Step>, store::Error> {
    let slug = run.slug();
    let card = format!("{slug}.s{n}");
    let lines = run.reader().run_events(
        slug,
        &[
            Name::Commit,
            Name::Replan,
            Name::Review,
            Name::Tier,
            Name::MinorsFixed,
            Name::Auto,
            Name::StageStop,
            Name::Approved,
        ],
    )?;
    let on_stage = || lines.iter().rev().filter(|e| e.card == card);
    let on_run = || lines.iter().rev().filter(|e| e.card == slug);

    // A re-planned stage may have the number of the one it replaces, so a
    // review from before that re-plan is not its own. A stage committed
    // before a re-plan was kept by it.
    let committed = lines
        .iter()
        .find(|e| e.card == card && matches!(e.typed(), Typed::Commit { .. }))
        .map(|e| e.id);
    let replaced = on_run()
        .filter(|e| committed.is_none_or(|c| e.id < c))
        .find_map(|e| match e.typed() {
            Typed::Replan { from: Some(from) } => {
                let from: u32 = from.strip_prefix('s')?.parse().ok()?;
                (from <= n).then_some(e.id)
            }
            _ => None,
        });
    let name = format!("s{n}");
    let review = on_run()
        .filter(|e| replaced.is_none_or(|id| e.id > id))
        .find_map(|e| match e.typed() {
            Typed::Review {
                result,
                scope,
                stage,
                minors,
                ..
            } if stage == Some(name.as_str()) => {
                let branch = !matches!(scope, Some("stage" | "batch"));
                Some((e.id, result, minors, branch))
            }
            _ => None,
        });

    let tier = on_stage().find_map(|e| match e.typed() {
        Typed::Tier { review, .. } => Some(review),
        _ => None,
    });
    let Some(point) = tier else {
        return Ok(Some(Step::Tier));
    };
    let due = matches!(point, Some("stage" | "batch"));
    if due && !review.is_some_and(|(_, result, ..): (i64, Review<'_>, _, _)| result.settles()) {
        return Ok(Some(Step::Review));
    }
    // Whatever the tier: the branch review may name a last stage without a
    // review point of its own.
    if let Some((id, _, Some(1..), branch)) = review {
        // A branch review's minors may lie in any stage, so its fix may be
        // logged on any stage card.
        let fixed = lines.iter().any(|e| {
            e.id > id && matches!(e.typed(), Typed::MinorsFixed(_)) && (branch || e.card == card)
        });
        if !fixed {
            return Ok(Some(Step::Minors));
        }
    }
    let decision = on_stage().find(|e| matches!(e.typed(), Typed::Auto | Typed::StageStop(_)));
    let Some(decision) = decision else {
        return Ok(due.then_some(Step::StopDecision));
    };
    let Typed::StageStop(rule) = decision.typed() else {
        return Ok(None);
    };
    let approved =
        on_run().any(|e| e.id > decision.id && matches!(e.typed(), Typed::Approved("stage")));
    // An open question of the last stage's review is asked at gate 4's stop.
    let waits_for_gate4 = rule == "1" && run.stages()?.iter().all(|c| c.n <= n);
    Ok((!approved && !waits_for_gate4).then_some(Step::StageApproval))
}

/// How many `(user)` decisions `decisions.md` holds.
pub(crate) fn user_answers(decisions: &str) -> usize {
    artifacts::decisions(decisions, 0)
        .iter()
        .filter(|d| d.by == By::User)
        .count()
}

/// Whether `decisions.md` has gained fewer `(user)` lines than `asker`'s last
/// question stop showed questions. A stop without the counts is not checked.
fn answers_missing(run: &RunRecord<'_>, events: &[Event], asker: Asker) -> bool {
    let shown = events.iter().rev().find_map(|e| match e.typed() {
        Typed::Stop {
            kind: Some("question"),
            agent: Some(agent),
            count,
            user,
            ..
        } if agent.strip_prefix("fe-").unwrap_or(agent) == asker.word() => Some((count, user)),
        _ => None,
    });
    let Some((Some(count), Some(before))) = shown else {
        return false;
    };
    let decisions = std::fs::read_to_string(run.artifacts().path(Artifact::Decisions));
    let now = user_answers(&decisions.unwrap_or_default()) as u64;
    now.saturating_sub(before) < count
}

/// Why the causes of a bug were not logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CausesRefused {
    /// No such run.
    Card,
    /// No diagnosis.md.
    Missing,
    /// Not 3 to 5 causes with a prediction. How many there are.
    Count(usize),
    /// A cause is not marked `untested`.
    Tested,
}

impl CausesRefused {
    /// The refusal `ferrule run causes` prints.
    #[must_use]
    pub fn refusal(&self) -> Refusal {
        let verb = "causes";
        match self {
            CausesRefused::Card => Refusal::card(verb),
            CausesRefused::Missing => Refusal::new(verb, "missing")
                .hint("write diagnosis.md in the run's directory, then run this again"),
            CausesRefused::Count(n) => Refusal::new(verb, "count").hint(format!(
                "{n} causes under `## Causes tested` have a prediction: list 3 to 5"
            )),
            CausesRefused::Tested => Refusal::new(verb, "tested")
                .hint("mark every cause `untested`, and test none before the causes are logged"),
        }
    }
}

/// Logs `causes=<n>` for the causes of the run's diagnosis.md. The number
/// of causes with a prediction.
///
/// # Errors
/// The board failed or rejected the line.
pub fn record_causes(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    now: &str,
) -> Result<Result<usize, CausesRefused>, Error> {
    if db.read(|r| r.state(slug))?.is_none() {
        return Ok(Err(CausesRefused::Card));
    }
    let path = layout.run(slug).path(Artifact::Diagnosis);
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(Err(CausesRefused::Missing));
    };
    let causes = artifacts::causes(&text);
    let n = causes.iter().filter(|c| c.predicts.is_some()).count();
    if !(3..=5).contains(&n) {
        return Ok(Err(CausesRefused::Count(n)));
    }
    if causes.iter().any(|c| c.result != "untested") {
        return Ok(Err(CausesRefused::Tested));
    }
    db.write(|w| w.record(slug, &Entry::Causes(n), now))?;
    Ok(Ok(n))
}
