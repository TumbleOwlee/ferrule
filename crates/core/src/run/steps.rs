//! The steps ferrule checks: an important step leaves a line, and ferrule
//! refuses the step after it while the line is missing.

use std::collections::BTreeSet;

use crate::artifacts::{self, Artifact, By};
use crate::card::board::Event;
use crate::card::entry::Entry;
use crate::card::typed::{Name, Review, Typed};
use crate::config::Config;
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::Error;
use crate::run::gate;
use crate::run::next;
use crate::run::record::RunRecord;
use crate::run::tier;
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
    /// A stage's tier and review point.
    Tier,
    /// The review of a stage at a review point.
    Review,
    /// The decision whether a reviewed stage stops.
    StopDecision,
    /// The user's approval of a stopped stage.
    StageApproval,
    /// The minor findings of a review, fixed.
    Minors,
    /// Every axis of a review, checked.
    Axes,
    /// The live check against `live-repo`.
    LiveCheck,
    /// A settled review of the whole branch.
    BranchReview,
    /// The full gauntlet on the branch's head.
    Gauntlet,
    /// `spec-diff.md`, synced from the branch's specs.
    SpecSync,
    /// The follow-up drafts the PR text counts.
    FollowUps,
    /// The issue of each split the user chose.
    Split,
}

impl Step {
    /// Every step ferrule checks.
    pub const ALL: [Step; 15] = [
        Step::Causes,
        Step::Answers,
        Step::PlanReview,
        Step::Tier,
        Step::Review,
        Step::StopDecision,
        Step::StageApproval,
        Step::Minors,
        Step::Axes,
        Step::LiveCheck,
        Step::BranchReview,
        Step::Gauntlet,
        Step::SpecSync,
        Step::FollowUps,
        Step::Split,
    ];

    /// The word after `step=`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Step::Causes => "causes",
            Step::Answers => "answers",
            Step::PlanReview => "plan-review",
            Step::Tier => "tier",
            Step::Review => "review",
            Step::StopDecision => "stop-decision",
            Step::StageApproval => "stage-approval",
            Step::Minors => "minors",
            Step::Axes => "axes",
            Step::LiveCheck => "live-check",
            Step::BranchReview => "branch-review",
            Step::Gauntlet => "gauntlet",
            Step::SpecSync => "spec-sync",
            Step::FollowUps => "follow-ups",
            Step::Split => "split",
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
            Step::Review | Step::BranchReview => &["review="],
            Step::StopDecision => &["stop="],
            Step::StageApproval => &["approved=stage"],
            Step::Axes => &["axes=<axis>,…"],
            Step::LiveCheck => &["live-check=closed"],
            Step::Gauntlet => &["gauntlet="],
            Step::SpecSync => &["synced from the branch at <sha>:"],
            Step::FollowUps => &["follow-ups=<n>"],
            Step::Split => &["posted=split"],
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
    /// A review reported.
    Reviewed {
        /// It is the branch review.
        branch: bool,
        /// The `axes=` of the reviewer's status line.
        axes: Option<&'a str>,
    },
    /// The author's PR text is ready.
    PrText {
        /// The `follow-ups=` of its status line.
        follow_ups: Option<&'a str>,
    },
    /// The gate 4 stop is about to be shown.
    Gate4Stop,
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
            Step::Minors if *line == Step::Minors.leaves()[1] => {
                format!("resume fe-planner: fix the minors, then answer `status=ready` with {line}")
            }
            Step::Minors if self.stage.is_none() => format!(
                "resume fe-implementer: fix the branch review's minors, commit them and log {line} with `ferrule board log {slug}.s<n>` on the card of the stage it worked on last, then `ferrule pr push {slug}`, resume fe-author to sync spec-diff.md and write pr.md again, and pass its line to `ferrule gate next {slug} gate4 <status line>`"
            ),
            Step::Minors => format!(
                "resume fe-implementer: fix the minors, log {line} on card {slug}.s{stage}, then commit and push the fix"
            ),
            Step::Tier => {
                format!("`ferrule stage tier {slug} s{stage}` logs {line} on the stage card")
            }
            Step::Review if self.last => format!(
                "`ferrule gate next {slug} gate3 <status line>` with the branch review's clean line logs {line}: review the branch and fix its findings first, as `ferrule guide show stage-review` says"
            ),
            Step::Review => format!(
                "`ferrule gate next {slug} stage reviewed=s{stage} <status line>` with the reviewer's clean line logs {line}: review the stage and fix its findings first, as `ferrule guide show stage-review` says"
            ),
            Step::StopDecision => format!(
                "`ferrule stage stop {slug} s{stage} --threads <n>` logs auto= or {line} on the stage card, with <n> as `ferrule guide show stage-review` says"
            ),
            Step::StageApproval => format!(
                "`ferrule gate approve {slug} stage` logs {line}, once the user approves the stage at its stop"
            ),
            Step::Causes => format!(
                "resume fe-prober: list the causes in diagnosis.md, then `ferrule run causes {slug}` logs {line} on the run card, and it tests them before the bug counts as reproduced"
            ),
            Step::Axes => format!(
                "resume fe-reviewer: check each axis of its scope it has not checked, then answer with {line}: spec, standards, tests, docs, plus architecture with an architecture.md, plus smells for the branch review"
            ),
            Step::LiveCheck => format!(
                "`ferrule run live-check {slug} start`, run the live check, `ferrule run live-check {slug} end` logs {line}, then spawn a fresh fe-reviewer, scope `branch`, and pass its line to `ferrule gate next {slug} gate3 <status line>`"
            ),
            Step::BranchReview => format!(
                "`ferrule gate next {slug} gate3 <status line>` with the branch review's status line logs {line}: spawn a fresh fe-reviewer, scope `branch`, and fix its findings, as `ferrule guide show gate3` says"
            ),
            Step::Gauntlet => format!(
                "have fe-implementer commit any uncommitted change, give a change no review has read a fresh branch review first, `ferrule ci gauntlet {slug}` logs {line} for the branch's head, then pass the author's status line to `ferrule gate next {slug} gate4 <status line>` again"
            ),
            Step::SpecSync => format!(
                "have fe-implementer commit any change under docs/specs/ and log its spec-delta, give a change no review has read a fresh branch review first, resume fe-author to sync spec-diff.md with the line `{line}` naming the branch's head and write pr.md again, then pass its line to `ferrule gate next {slug} gate4 <status line>`"
            ),
            Step::FollowUps => format!(
                "resume fe-author: write one follow-up-<k>.md per thing noticed outside the goal, then answer `status=ready` with {line}, the number of those files"
            ),
            Step::Split => format!(
                "resume fe-author: write split-issue.md for a noted split that has no issue yet, then `ferrule issue post {slug} --split` logs {line}. Only on the user's word, for a split dropped, folded in, filed by hand or noted twice: `ferrule board log {slug} split=settled -- <why>`. A split a reviewer raised, once filed, then goes on with step 6 of `ferrule guide show split`, the gauntlet and a fresh branch review"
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
    config: &Config,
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
        Point::Reviewed { branch, axes } => axes_missing(run, branch, axes).then_some(Step::Axes),
        Point::PrText { follow_ups } => unsynced(run)?.or_else(|| {
            let drafts = run.artifacts().follow_ups().len();
            (follow_ups.and_then(|n| n.parse().ok()) != Some(drafts)).then_some(Step::FollowUps)
        }),
        Point::Gate4Stop => unfinished(run, config, &events)?,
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

/// Whether `axes` lacks an axis a review has to check.
fn axes_missing(run: &RunRecord<'_>, branch: bool, axes: Option<&str>) -> bool {
    let checked: Vec<&str> = axes.unwrap_or_default().split(',').collect();
    let architecture = run.artifacts().path(Artifact::Architecture).exists();
    ["spec", "standards", "tests", "docs"]
        .into_iter()
        .chain(architecture.then_some("architecture"))
        .chain(branch.then_some("smells"))
        .any(|a| !checked.contains(&a))
}

/// `SpecSync` while `docs/specs` may differ from what `spec-diff.md` was
/// synced from. A run without the file has no sync.
fn unsynced(run: &RunRecord<'_>) -> Result<Option<Step>, store::Error> {
    let Some(brief) = run.artifacts().brief() else {
        return Ok(None);
    };
    let worktree = run.worktree()?;
    let current = brief
        .synced_at
        .is_some_and(|sha| tier::specs_changed_since(&worktree, &sha) == Some(false));
    Ok((!current).then_some(Step::SpecSync))
}

/// The first step the run lacks before its gate 4 stop.
fn unfinished(
    run: &RunRecord<'_>,
    config: &Config,
    events: &[Event],
) -> Result<Option<Step>, store::Error> {
    if split_waits(events) {
        return Ok(Some(Step::Split));
    }
    let live_checked = events
        .iter()
        .rev()
        .find_map(|e| match e.typed() {
            Typed::LiveCheck { open } => Some(!open),
            _ => None,
        })
        .unwrap_or(false);
    if run.text("live-repo")?.is_some() && !live_checked {
        return Ok(Some(Step::LiveCheck));
    }

    let review = next::last_branch_review(next::since_replan(events));
    let Some((id, result, minors)) = review.and_then(|e| match e.typed() {
        Typed::Review { result, minors, .. } => Some((e.id, result, minors)),
        _ => None,
    }) else {
        return Ok(Some(Step::BranchReview));
    };
    if !result.settles() {
        return Ok(Some(Step::BranchReview));
    }
    if matches!(minors, Some(1..)) {
        let slug = run.slug();
        let fixed = run.reader().run_events(slug, &[Name::MinorsFixed])?;
        if !fixed.iter().any(|e| e.id > id && e.card != slug) {
            return Ok(Some(Step::Minors));
        }
    }

    let gauntlet_due = !config.gauntlet.step.is_empty() && gauntlet_on_head(run, events)?.is_none();
    Ok(gauntlet_due.then_some(Step::Gauntlet))
}

/// Whether a noted split has neither its issue nor a `split=settled` line,
/// which is logged only on the user's word. A split noted twice in the same
/// words is one.
fn split_waits(events: &[Event]) -> bool {
    let mut noted = BTreeSet::new();
    let mut done = 0;
    for event in events {
        match event.typed() {
            Typed::Split { settled: false } => {
                noted.insert(event.text.as_deref());
            }
            Typed::Split { settled: true } | Typed::Posted { what: "split", .. } => done += 1,
            _ => {}
        }
    }
    noted.len() > done
}

/// The newest `gauntlet=` line of the run card, if it names the head of the
/// run's branch.
pub(crate) fn gauntlet_on_head<'e>(
    run: &RunRecord<'_>,
    events: &'e [Event],
) -> Result<Option<&'e Event>, store::Error> {
    let Some(head) = git::commit(&run.worktree()?, "HEAD") else {
        return Ok(None);
    };
    let newest = events
        .iter()
        .rev()
        .find(|e| matches!(e.typed(), Typed::Gauntlet { .. }));
    Ok(newest.filter(|e| {
        matches!(e.typed(), Typed::Gauntlet { sha: Some(sha), .. }
            if !sha.is_empty() && (head.starts_with(sha) || sha.starts_with(&head)))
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
