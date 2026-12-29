//! The steps ferrule checks: an important step leaves a line, and ferrule
//! refuses the step after it while the line is missing.

use crate::artifacts::{self, Artifact};
use crate::card::entry::Entry;
use crate::card::typed::Name;
use crate::config::Config;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::Error;
use crate::run::record::RunRecord;
use crate::store::{self, Board};

/// An important step of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The causes of a bug, listed before one is tested.
    Causes,
}

impl Step {
    /// Every step ferrule checks.
    pub const ALL: [Step; 1] = [Step::Causes];

    /// The word after `step=`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Step::Causes => "causes",
        }
    }

    /// What it leaves, such as `causes=<n>`.
    #[must_use]
    pub fn leaves(self) -> &'static [&'static str] {
        match self {
            Step::Causes => &["causes=<n>"],
        }
    }
}

/// What is about to happen, and needs the steps before it done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    /// `diagnosis=reproduced` is about to be set.
    Diagnosed,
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
    point: Point,
) -> Result<Option<Skipped>, store::Error> {
    if run.field("steps")?.as_deref() != Some("checked") {
        return Ok(None);
    }
    let step = match point {
        Point::Diagnosed => Step::Causes,
    };
    if !run.events(&[Name::Causes])?.is_empty() {
        return Ok(None);
    }
    Ok(Some(Skipped {
        step,
        line: step.leaves()[0],
        stage: None,
        slug: run.slug().to_owned(),
    }))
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
