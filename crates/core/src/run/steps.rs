//! The steps ferrule checks: an important step leaves a line, and ferrule
//! refuses the step after it while the line is missing.

use crate::artifacts::{self, Artifact, By};
use crate::card::board::Event;
use crate::card::entry::Entry;
use crate::card::typed::{Name, Typed};
use crate::config::Config;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::Error;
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
}

impl Step {
    /// Every step ferrule checks.
    pub const ALL: [Step; 4] = [Step::Causes, Step::Answers, Step::PlanReview, Step::Minors];

    /// The word after `step=`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Step::Causes => "causes",
            Step::Answers => "answers",
            Step::PlanReview => "plan-review",
            Step::Minors => "minors",
        }
    }

    /// What it leaves, such as `causes=<n>`.
    #[must_use]
    pub fn leaves(self) -> &'static [&'static str] {
        match self {
            Step::Causes => &["causes=<n>"],
            Step::Answers => &["(user)"],
            Step::PlanReview => &["plan-review="],
            Step::Minors => &["minors=<n>"],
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
}

impl Skipped {
    /// The hint names the step, who does it and `line`.
    #[must_use]
    pub fn refusal(&self, verb: &'static str) -> Refusal {
        let Skipped { line, slug, .. } = self;
        let hint = match self.step {
            Step::Answers => format!(
                "resume the agent that asked: append one `{line}` line to decisions.md per answer of the user, then answer again"
            ),
            Step::PlanReview => format!(
                "`ferrule gate next {slug} <gate2|replan> <status line>` with the plan reviewer's line logs {line}: spawn fe-reviewer first, scope `plan`, or `plan from s<n>` at a re-plan"
            ),
            Step::Minors => {
                format!("resume fe-planner: fix the minors, then answer `status=ready` with {line}")
            }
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
    };
    Ok(step.map(|step| Skipped {
        step,
        line: step.leaves()[0],
        stage: None,
        slug: run.slug().to_owned(),
    }))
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
