//! A stop's whole message, rendered from the run's files and cards: the
//! approval prompt, the question batch or the notice line. The
//! orchestrator relays it verbatim and composes nothing itself. Approval
//! and question stops are logged on the run card.

#![allow(
    clippy::redundant_closure_for_method_calls,
    reason = "a `RunRecord` method path does not compile as a read closure"
)]

use crate::artifacts::{Artifact, RunDir};
use crate::card::board::{Cause, WriteError};
use crate::card::entry::{Entry, StopKind};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::artifacts;
use crate::body::Metadata;
use crate::card::typed::{Grant, Name, Typed, Verdict};
use crate::config::Config;
use crate::project::Layout;
use crate::prompt::{approval, lines};
use crate::remote::cite_text;
use crate::run::check;
use crate::run::gate::Gate;
use crate::run::handle::RunHandle;
use crate::run::record::RunKind;
use crate::run::steps::{self, Point, Skipped};
use crate::run::stops::{self, EarlyStops};
use crate::store::{Board, Reader};

/// The stop, notice or record to render, with what it is rendered from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `epic`: the brief proposes one, for `reason`.
    Gate1 {
        /// The brief proposes an epic.
        epic: bool,
        /// Why it is too big for one run.
        reason: Option<String>,
    },
    /// The architecture's approval.
    Arch,
    /// `issue`: `new`, or the number or Jira key of an issue the run reuses.
    Epic {
        /// The issue argument as given.
        issue: Option<String>,
    },
    /// The plan's approval, with the issue it files.
    Gate2 {
        /// `new`, or the number or Jira key of an issue the run reuses.
        issue: Option<String>,
    },
    /// A stage's stop.
    Stage {
        /// The stage that stops.
        stage: Option<u32>,
        /// The reason word of the stop rule.
        reason: Option<String>,
        /// What the rule found.
        detail: Option<String>,
    },
    /// `from`: the first stage re-planned.
    Replan {
        /// The first stage re-planned.
        from: Option<u32>,
    },
    /// The PR's approval.
    Gate4 {
        /// The pull request to show.
        pr: Option<String>,
    },
    /// `at`: where the run is, a gate or `s<n>`.
    Question {
        /// A gate or `s<n>`.
        at: Option<String>,
        /// The agent that asks.
        agent: Option<String>,
    },
    /// An implementer cannot go on with a stage.
    Blocked {
        /// The stage that cannot go on.
        stage: Option<u32>,
        /// Why it cannot go on.
        reason: Option<String>,
    },
    /// The local and remote branch have split. Their head shas.
    Diverged {
        /// The local head.
        local: String,
        /// The remote head.
        remote: String,
    },
    /// A sha push refusal. Its `mismatch=`.
    PushRefused {
        /// The word after `mismatch=`.
        mismatch: String,
    },
    /// A push whose PR was not updated or opened. Its `reason=`.
    PrBodyFailed {
        /// The word after `reason=`.
        reason: String,
    },
    /// A notice that a stage goes on without a stop.
    Auto {
        /// The stage that goes on.
        stage: Option<u32>,
    },
    /// A notice that gate 2 passed without a stop.
    Gate2Notice {
        /// `new`, or the number or Jira key of an issue the run reuses.
        issue: Option<String>,
    },
    /// A notice that a re-plan passed without a stop.
    ReplanNotice {
        /// The first stage re-planned.
        from: Option<u32>,
    },
    /// The record of what the user approved.
    Approved,
}

impl Request {
    /// The gate an approval stop logs.
    fn gate(&self) -> Gate {
        match self {
            Request::Gate1 { .. } => Gate::Gate1,
            Request::Arch => Gate::Arch,
            Request::Epic { .. } => Gate::Epic,
            Request::Gate2 { .. } => Gate::Gate2,
            Request::Replan { .. } => Gate::Replan,
            _ => Gate::Gate4,
        }
    }
}

/// `s<n>`, empty without one.
fn sid(stage: Option<u32>) -> String {
    stage.map_or_else(String::new, |n| format!("s{n}"))
}

/// What the viewer made of the files a stop shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Viewed {
    /// The viewer showed every file.
    Opened,
    /// The viewer did not start or failed.
    Failed,
    /// No viewer is configured. The paths to open by hand.
    Unavailable(Vec<PathBuf>),
}

/// Why no message was rendered.
#[derive(Debug)]
pub enum Error {
    /// The arguments lack what this prompt needs.
    Usage,
    /// The run has no card.
    Card,
    /// A step before this stop was skipped.
    Skipped(Skipped),
    /// The viewer step refused (a file unreadable, a summary over its
    /// cap). It reported why and answers its own exit code.
    Show,
    /// The state database failed.
    Sql(rusqlite::Error),
    /// A rejected log line and every other cause without a variant of its own.
    Board(WriteError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Usage => f.write_str("the arguments lack what this prompt needs"),
            Error::Card => f.write_str("the run has no card"),
            Error::Skipped(s) => write!(f, "step {} was skipped", s.step.name()),
            Error::Show => f.write_str("the viewer step refused"),
            Error::Sql(e) => write!(f, "state database: {e}"),
            Error::Board(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sql(e) => Some(e),
            Error::Board(e) => Some(e),
            Error::Usage | Error::Card | Error::Skipped(_) | Error::Show => None,
        }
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

fn rev_of(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| artifacts::rev(&t))
}

/// The prompt's fixed block order, by a quoted line's head.
fn rank(l: &str) -> u8 {
    const HEADS: &[(&str, u8)] = &[
        ("Goal: ", 1),
        ("Scenarios: ", 2),
        ("Entries:", 3),
        ("Deferred: ", 4),
        ("Size: ", 5),
        ("Architecture: ", 6),
        ("Interfaces: ", 7),
        ("Surface:", 8),
        ("Slices:", 9),
        ("Design checks:", 10),
        ("Plan: ", 11),
        ("Spec since arch: ", 12),
        ("Stops:", 13),
        ("Issue: ", 14),
        ("Split: ", 15),
        ("PR: ", 16),
        ("Follow-up ", 17),
        ("Verification:", 18),
        ("Confirm", 19),
        ("Review: ", 20),
        ("Not checked: ", 21),
        ("Spec changes: ", 23),
        ("Spec: ", 22),
        ("Needs user", 25),
    ];
    HEADS
        .iter()
        .find(|(h, _)| l.starts_with(h))
        .map_or(26, |(_, r)| *r)
}

/// The quoted lines reordered into the prompt's block order. List items
/// keep their header, follow-ups gather under one `Follow-ups:`.
fn reorder(lines: Vec<String>, issue: Option<&str>) -> Vec<String> {
    let mut keyed: Vec<((u8, u32, u32), String)> = Vec::new();
    let (mut r, mut b, mut n) = (0u8, 0u32, 0u32);
    let mut follow_ups = false;
    for line in lines {
        if line.starts_with("- ") || line.starts_with("  ") {
            n += 1;
            keyed.push(((r, b, n), line));
            continue;
        }
        r = rank(&line);
        b += 1;
        if let Some(t) = line.strip_prefix("Issue: ") {
            let how = match issue {
                None | Some("" | "new") => "new".to_owned(),
                Some(i) => format!("reuse {}", cite_text(i)),
            };
            n += 1;
            keyed.push(((r, b, n), format!("Issue: {how} — {t}")));
        } else if let Some(t) = line.strip_prefix("Follow-up ") {
            if !follow_ups {
                keyed.push(((r, 0, 0), "Follow-ups:".to_owned()));
                follow_ups = true;
            }
            n += 1;
            keyed.push(((r, b, n), format!("- {t}")));
        } else {
            n += 1;
            keyed.push(((r, b, n), line));
        }
    }
    keyed.sort_by_key(|(k, _)| *k);
    keyed.into_iter().map(|(_, l)| l).collect()
}

/// Only the `Confirm` block of quoted lines.
fn confirm_only(lines: &[String]) -> Vec<String> {
    let mut on = false;
    let mut out = Vec::new();
    for l in lines {
        if l.starts_with("Confirm") {
            on = true;
            out.push(l.clone());
        } else if on && l.starts_with("- ") {
            out.push(l.clone());
        } else {
            on = false;
        }
    }
    out
}

struct Run<'a> {
    run: RunHandle<'a>,
    /// Who holds an epic and its links.
    metadata: Metadata,
}

impl Run<'_> {
    fn run_files(&self) -> RunDir {
        self.run.layout.run(self.run.slug)
    }

    fn art(&self, a: Artifact) -> PathBuf {
        self.run_files().path(a)
    }

    /// The value of the run card's newest `name` line.
    fn value(&self, name: Name) -> rusqlite::Result<Option<String>> {
        self.run
            .read(|r| r.reader().last_value(self.run.slug, name))
    }

    /// The step the full gauntlet failed on at the head of the run's branch.
    fn failed_gauntlet(&self) -> rusqlite::Result<Option<String>> {
        self.run.read(|r| {
            let events = r.events(&[Name::Gauntlet])?;
            Ok(
                steps::gauntlet_on_head(r, &events)?.and_then(|e| match e.typed() {
                    Typed::Gauntlet {
                        result: Verdict::Fail,
                        step,
                        ..
                    } => step.map(str::to_owned),
                    _ => None,
                }),
            )
        })
    }

    fn needs_user(&self) -> bool {
        self.run_files().needs_user()
    }

    /// A `replan=pre-authorized` line newer than the last gate 4 stop.
    fn replan_unseen(&self) -> rusqlite::Result<bool> {
        let events = self
            .run
            .read(|r| r.events(&[Name::ReplanApproved, Name::Stop]))?;
        let replan = events
            .iter()
            .rposition(|e| e.typed() == Typed::ReplanApproved(Grant::PreAuthorized));
        let gate4 = events.iter().rposition(|e| {
            matches!(
                e.typed(),
                Typed::Stop {
                    kind: Some("approval"),
                    gate: Some("gate4"),
                    ..
                }
            )
        });
        Ok(match (replan, gate4) {
            (Some(r), Some(g)) => r > g,
            (Some(_), None) => true,
            _ => false,
        })
    }

    /// The minors the newest review of kind `review` left, when no stop was
    /// logged since.
    fn minors_fixed(&self, review: Name) -> rusqlite::Result<Option<u64>> {
        let events = self.run.read(|r| r.events(&[review, Name::Stop]))?;
        let Some(at) = events
            .iter()
            .rposition(|e| !matches!(e.typed(), Typed::Stop { .. }))
        else {
            return Ok(None);
        };
        if events[at + 1..]
            .iter()
            .any(|e| matches!(e.typed(), Typed::Stop { .. }))
        {
            return Ok(None);
        }
        Ok(events[at]
            .arg("minors")
            .and_then(|m| m.parse::<u64>().ok())
            .filter(|&n| n > 0))
    }

    /// Whether a stage card of the run has no `commit=` logged yet.
    fn stage_left(&self) -> rusqlite::Result<bool> {
        for card in self.run.read(|r| r.stages())? {
            if card.commit.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The run's state a stop's text depends on.
struct Facts {
    /// The early stops the run's brief or architecture size calls for.
    stops: EarlyStops,
    /// The run has a brief.
    has_brief: bool,
    /// `gate1:` carries no date yet while a spec-diff.md exists.
    brief_pending: bool,
    /// spec-diff.md is shown: the brief is pending or its rev moved past
    /// the last `spec-rev=`.
    want_spec: bool,
    /// decisions.md's line count at the last approval.
    seen: usize,
    stages: usize,
    first: Option<String>,
    decide: String,
}

fn number<T: std::str::FromStr + Default>(v: Option<String>) -> T {
    v.and_then(|v| v.parse().ok()).unwrap_or_default()
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn issue_word(issue: Option<&str>) -> String {
    match issue {
        None | Some("" | "new") => "new".to_owned(),
        Some(i) => format!("reuse {}", cite_text(i)),
    }
}

impl Run<'_> {
    fn facts(&self) -> rusqlite::Result<Facts> {
        let spec = self.art(Artifact::SpecDiff);
        let brief_pending = self.run.read(|r| r.gate(Gate::Gate1))?.is_none() && spec.is_file();
        let since: u32 = if brief_pending {
            0
        } else {
            number(self.value(Name::SpecRev)?)
        };
        let summary = self
            .run_files()
            .text(Artifact::PlanSummary)
            .unwrap_or_default();
        let rows = artifacts::rows(&summary);
        Ok(Facts {
            stops: stops::early_stops(self.run.layout, self.run.slug),
            has_brief: spec.is_file(),
            brief_pending,
            want_spec: spec.is_file()
                && (brief_pending || rev_of(&spec).is_some_and(|r| r > since)),
            seen: number(self.value(Name::DecisionsSeen)?),
            stages: rows.len(),
            first: rows.first().map(artifacts::Row::sid),
            decide: summary
                .lines()
                .find_map(|l| l.strip_prefix("Decide: "))
                .unwrap_or("")
                .to_owned(),
        })
    }

    /// The files a stop shows in the viewer and those it only quotes.
    fn files(
        &self,
        request: &Request,
        want_spec: bool,
    ) -> rusqlite::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
        let mut show: Vec<PathBuf> = Vec::new();
        let mut quote: Vec<PathBuf> = Vec::new();
        let add = |list: &mut Vec<PathBuf>, a: Artifact| {
            let p = self.art(a);
            if p.is_file() {
                list.push(p);
            }
        };
        if matches!(
            request,
            Request::Arch
                | Request::Epic { .. }
                | Request::Gate2 { .. }
                | Request::Gate2Notice { .. }
                | Request::Replan { .. }
                | Request::ReplanNotice { .. }
        ) {
            add(&mut quote, Artifact::Decisions);
        }
        if want_spec
            && matches!(
                request,
                Request::Arch
                    | Request::Epic { .. }
                    | Request::Gate2 { .. }
                    | Request::Gate2Notice { .. }
                    | Request::Replan { .. }
            )
        {
            add(&mut show, Artifact::SpecDiff);
        }
        match request {
            Request::Gate1 { .. } => {
                add(&mut show, Artifact::SpecDiff);
                add(&mut quote, Artifact::Decisions);
            }
            Request::Arch | Request::Epic { .. } => {
                add(&mut show, Artifact::ArchitectureSummary);
                add(&mut show, Artifact::Architecture);
                if matches!(request, Request::Epic { .. }) {
                    add(&mut show, Artifact::Slices);
                    add(&mut quote, Artifact::Issue);
                }
            }
            Request::Gate2 { .. } | Request::Gate2Notice { .. } | Request::Replan { .. } => {
                let replan = matches!(request, Request::Replan { .. });
                if replan {
                    let arch_rev: u32 = number(self.value(Name::ArchRev)?);
                    if rev_of(&self.art(Artifact::ArchitectureSummary))
                        .is_some_and(|r| r > arch_rev)
                    {
                        add(&mut show, Artifact::ArchitectureSummary);
                    }
                }
                add(&mut show, Artifact::PlanSummary);
                if self.needs_user() {
                    add(&mut show, Artifact::ReviewVerdict);
                }
                if !replan {
                    add(&mut quote, Artifact::Issue);
                    add(&mut quote, Artifact::SplitIssue);
                }
            }
            Request::Stage { .. } => add(&mut show, Artifact::ReviewVerdict),
            Request::Gate4 { .. } => {
                add(&mut show, Artifact::PrBody);
                show.extend(self.run_files().follow_ups().into_iter().map(|(_, p)| p));
                add(&mut show, Artifact::ReviewVerdict);
                if self.replan_unseen()? {
                    add(&mut show, Artifact::PlanSummary);
                }
            }
            Request::ReplanNotice { .. } => add(&mut show, Artifact::PlanSummary),
            Request::Question { .. } => add(&mut quote, Artifact::Question),
            Request::Blocked { .. }
            | Request::Diverged { .. }
            | Request::PushRefused { .. }
            | Request::PrBodyFailed { .. }
            | Request::Auto { .. }
            | Request::Approved => {}
        }
        Ok((show, quote))
    }
}

/// The note under the header when the viewer did not open the files.
/// The files shown are recorded as the stop's approval marker on the
/// render's own connection.
fn viewer_note(
    run: &mut Run,
    view: &mut dyn FnMut(&[PathBuf]) -> Option<Viewed>,
    show: &[PathBuf],
) -> Result<Option<String>, Error> {
    if show.is_empty() {
        return Ok(None);
    }
    let viewed = view(show);
    if viewed.is_some() {
        approval::record(run.run.db, run.run.layout, show, run.run.now)?;
    }
    match viewed {
        Some(Viewed::Opened) => Ok(None),
        Some(Viewed::Failed) => Ok(Some("Viewer: failed — open the files manually".to_owned())),
        Some(Viewed::Unavailable(paths)) => {
            let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
            Ok(Some(format!(
                "Viewer: none available — open manually: {}",
                paths.join(" ")
            )))
        }
        None => Err(Error::Show),
    }
}

/// The `Design checks:` block of the architecture and epic stops. Empty
/// for any other stop.
fn design_checks(layout: &Layout, slug: &str, request: &Request) -> Vec<String> {
    if !matches!(request, Request::Arch | Request::Epic { .. }) {
        return Vec::new();
    }
    check::Loop::load(layout, slug).stop_lines()
}

/// The quoted lines of every file, plus gate 1's size line, in block order.
fn quoted(
    show: &[PathBuf],
    quote: &[PathBuf],
    seen: usize,
    request: &Request,
    checks: Vec<String>,
) -> Vec<String> {
    let files: Vec<&Path> = show.iter().chain(quote).map(PathBuf::as_path).collect();
    let mut lines = if files.is_empty() {
        Vec::new()
    } else {
        lines::lines(&files, seen).0
    };
    lines.extend(checks);
    if let Request::Gate1 { epic: true, reason } = request {
        lines.push(format!(
            "Size: epic recommended — {}",
            reason.as_deref().unwrap_or("")
        ));
    }
    let issue = match request {
        Request::Epic { issue } | Request::Gate2 { issue } | Request::Gate2Notice { issue } => {
            issue.as_deref()
        }
        _ => None,
    };
    reorder(lines, issue)
}

/// Refuses a gate 2, re-plan or gate 4 stop or notice while a step before
/// it is missing.
fn check_stop(db: &Board, layout: &Layout, slug: &str, request: &Request) -> Result<(), Error> {
    let point = match request {
        Request::Gate2 { .. }
        | Request::Gate2Notice { .. }
        | Request::Replan { .. }
        | Request::ReplanNotice { .. } => Point::PlanStop,
        Request::Gate4 { .. } => Point::Gate4Stop,
        _ => return Ok(()),
    };
    let config = Config::load(&layout.root).unwrap_or_default();
    let skipped = db.read(|r| steps::skipped(&r.run(layout, slug), &config, point))?;
    skipped.map_or(Ok(()), |s| Err(Error::Skipped(s)))
}

/// Renders the stop. `view` opens the files it shows and records them as
/// the approval marker. `metadata` says who holds an epic and its links.
pub fn render(
    db: &mut Board,
    layout: &Layout,
    metadata: Metadata,
    slug: &str,
    request: &Request,
    now: &str,
    view: &mut dyn FnMut(&[PathBuf]) -> Option<Viewed>,
) -> Result<Vec<String>, Error> {
    if db.read(|r| r.state(slug))?.is_none() {
        return Err(Error::Card);
    }
    check_stop(db, layout, slug, request)?;
    let mut run = Run {
        run: RunHandle::new(db, layout, slug, now),
        metadata,
    };
    match request {
        Request::Approved => return approved(&mut run),
        Request::Auto { stage } => return auto(&run, *stage),
        Request::Question { at, agent } => {
            return question(&mut run, at.as_deref(), agent.as_deref());
        }
        Request::Blocked { stage, reason } => {
            return blocked(&mut run, *stage, reason.as_deref());
        }
        Request::Diverged { local, remote } => return diverged(&mut run, local, remote),
        Request::PushRefused { mismatch } => return sha(&mut run, mismatch),
        Request::PrBodyFailed { reason } => return pr_body_failed(&mut run, reason),
        _ => {}
    }
    let facts = run.facts()?;
    let (show, quote) = run.files(request, facts.want_spec)?;
    let first = facts.first.as_deref().unwrap_or("s1");
    match request {
        Request::Gate2Notice { issue } => {
            let m = run
                .minors_fixed(Name::PlanReview)?
                .map_or_else(String::new, |n| format!(" · minors fixed {n}"));
            let mut out = vec![format!(
                "Gate 2 · {slug} · {} · issue {}{m} · starting {first} (pre-authorized — say stop to hold)",
                facts.decide,
                issue_word(issue.as_deref())
            )];
            out.extend(confirm_only(&quoted(
                &show,
                &quote,
                facts.seen,
                request,
                Vec::new(),
            )));
            return Ok(out);
        }
        Request::ReplanNotice { from } => {
            let from = sid(Some(from.ok_or(Error::Usage)?));
            let m = run
                .minors_fixed(Name::PlanReview)?
                .map_or_else(String::new, |n| format!(" · minors fixed {n}"));
            let mut out = vec![format!(
                "Re-plan from {from} · {slug} · {}{m} · starting {from} (pre-authorized at gate 4 — say stop to hold)",
                facts.decide
            )];
            out.extend(confirm_only(&quoted(
                &show,
                &quote,
                facts.seen,
                request,
                Vec::new(),
            )));
            return Ok(out);
        }
        _ => {}
    }
    let note = viewer_note(&mut run, view, &show)?;
    let approval = approval_text(&run, request, &facts)?;
    let minors = match request {
        Request::Stage { .. } | Request::Gate4 { .. } => run.minors_fixed(Name::Review)?,
        Request::Gate2 { .. } | Request::Replan { .. } => run.minors_fixed(Name::PlanReview)?,
        _ => None,
    };
    if matches!(request, Request::Stage { .. }) {
        run.run.log(&Entry::Stop(StopKind::Approval(Gate::Stage)))?;
    } else {
        run.run
            .log(&Entry::Stop(StopKind::Approval(request.gate())))?;
    }
    let mut out = vec![header(&approval.title, slug, &show, request)];
    out.extend(note);
    let checks = design_checks(layout, slug, request);
    out.extend(quoted(&show, &quote, facts.seen, request, checks));
    if let Some(n) = minors {
        out.push(format!(
            "Minors fixed after the review, not re-reviewed: {n}"
        ));
    }
    if matches!(request, Request::Gate4 { .. })
        && let Some(step) = run.failed_gauntlet()?
    {
        out.push(format!("Gauntlet: failed step={step}"));
    }
    out.push("Approving will:".to_owned());
    out.extend(approval.will);
    if !approval.options.is_empty() {
        out.push("Options:".to_owned());
        out.extend(approval.options);
    }
    out.push(format!("Answer: {}", approval.answer));
    Ok(out)
}

/// `<title> · <slug>[ · <files with rev>][ · stop: …]`.
fn header(title: &str, slug: &str, show: &[PathBuf], request: &Request) -> String {
    let mut h = format!("{title} · {slug}");
    if !show.is_empty() {
        let files: Vec<String> = show
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned();
                match rev_of(p) {
                    Some(r) => format!("{name} rev {r}"),
                    None => name,
                }
            })
            .collect();
        let _ = write!(h, " · {}", files.join(", "));
    }
    if let Request::Stage { reason, detail, .. } = request {
        let _ = write!(h, " · stop: {}", reason.as_deref().unwrap_or(""));
        if let Some(d) = detail.as_deref().filter(|d| !d.is_empty()) {
            let _ = write!(h, " ({d})");
        }
    }
    h
}

/// question.md verbatim under the question header.
fn question(run: &mut Run, at: Option<&str>, agent: Option<&str>) -> Result<Vec<String>, Error> {
    let q = run.run_files().text(Artifact::Question).unwrap_or_default();
    let n = artifacts::questions(&q);
    let decisions = run
        .run_files()
        .text(Artifact::Decisions)
        .unwrap_or_default();
    run.run.log(&Entry::Stop(StopKind::Question {
        agent: agent.map(str::to_owned),
        count: n,
        user: steps::user_answers(&decisions),
    }))?;
    let mut out = vec![format!(
        "Question · {} · {} · {} · {n} decision{}",
        run.run.slug,
        at.unwrap_or("-"),
        agent.unwrap_or("-"),
        plural(n)
    )];
    for (i, l) in q.lines().enumerate() {
        if !(i == 0 && l.starts_with("# ")) {
            out.push(l.to_owned());
        }
    }
    out.push("Answer: <1: a · 2: b · …> · other <text>".to_owned());
    Ok(out)
}

fn pr_body_failed(run: &mut Run, reason: &str) -> Result<Vec<String>, Error> {
    run.run.log(&Entry::Stop(StopKind::Blocked))?;
    Ok(vec![
        format!("Question · {} · 1 decision", run.run.slug),
        format!(
            "## 1. the branch is pushed, but the PR was not updated or opened: reason={reason}"
        ),
        "The PR is missing or out of date until a push succeeds.".to_owned(),
        "Options:".to_owned(),
        "- a) push again".to_owned(),
        "- b) continue, the next push tries again".to_owned(),
        "- c) stop".to_owned(),
        "Answer: <1: a | b | c>".to_owned(),
    ])
}

fn sha(run: &mut Run, mismatch: &str) -> Result<Vec<String>, Error> {
    run.run.log(&Entry::Stop(StopKind::Blocked))?;
    let mut out = vec![
        format!("Question · {} · 1 decision", run.run.slug),
        format!("## 1. the push is refused: mismatch={mismatch}"),
        "The push stays refused until a stage commit lands on top of the current head.".to_owned(),
        format!(
            "A merge of the base made by hand is recorded with ferrule run merge {}; push again after it.",
            run.run.slug
        ),
        "Options:".to_owned(),
    ];
    let left = run.stage_left()?;
    if left {
        out.push("- a) continue with the next stage, push after its commit".to_owned());
    }
    out.push("- b) fixed outside ferrule, push again".to_owned());
    out.push("- c) stop".to_owned());
    out.push(
        if left {
            "Answer: <1: a | b | c>"
        } else {
            "Answer: <1: b | c>"
        }
        .to_owned(),
    );
    Ok(out)
}

fn diverged(run: &mut Run, local: &str, remote: &str) -> Result<Vec<String>, Error> {
    run.run.log(&Entry::Stop(StopKind::Blocked))?;
    Ok(vec![
        format!("Question · {} · 1 decision", run.run.slug),
        format!("## 1. the branch has diverged: local={local} remote={remote}"),
        "Rebase or merge it through ferrule, or resolve it outside ferrule and record it with the rebase or merge command; never force-push by hand."
            .to_owned(),
        "Options:".to_owned(),
        "- a) rebase through ferrule".to_owned(),
        "- b) merge through ferrule".to_owned(),
        "- c) resolved outside ferrule, push again".to_owned(),
        "- d) stop".to_owned(),
        "Answer: <1: a | b | c | d>".to_owned(),
    ])
}

fn blocked(run: &mut Run, stage: Option<u32>, reason: Option<&str>) -> Result<Vec<String>, Error> {
    let sid = sid(stage);
    let reason = reason.unwrap_or("");
    run.run.log(&Entry::Stop(StopKind::Blocked))?;
    Ok(vec![
        format!(
            "Question · {} · {sid} · fe-implementer · 1 decision",
            run.run.slug
        ),
        format!("## 1. {sid} is blocked: {reason}"),
        "Options:".to_owned(),
        "- a) answer: <text> — relayed to the implementer".to_owned(),
        "- b) re-plan — a fresh planner rewrites the stages not yet committed".to_owned(),
        "- c) stop — the run halts, the board stays for a resume".to_owned(),
        "Answer: <1: a <text> | b | c>".to_owned(),
    ])
}

struct Approval {
    title: String,
    will: Vec<String>,
    options: Vec<String>,
    answer: String,
}

impl Approval {
    /// The answer line follows from whether there are options.
    fn new(title: impl Into<String>, will: Vec<String>, options: Vec<String>) -> Self {
        let answer = if options.is_empty() {
            "approve · change <what> · stop"
        } else {
            "approve [<n>[: <value>] …] · change <what> · stop"
        };
        Approval {
            title: title.into(),
            will,
            options,
            answer: answer.to_owned(),
        }
    }
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|&x| x.to_owned()).collect()
}

/// Gate 2 and re-plan offer extra stops.
fn stop_options(example: &str) -> Vec<String> {
    vec![format!("1. also stop after: {example}")]
}

/// `- approve the brief` while the brief is pending.
fn brief(facts: &Facts) -> Vec<String> {
    if facts.brief_pending {
        vec!["- approve the brief".to_owned()]
    } else {
        Vec::new()
    }
}

fn approval_text(run: &Run, request: &Request, facts: &Facts) -> Result<Approval, Error> {
    Ok(match request {
        Request::Gate1 { epic, .. } => gate1(*epic),
        Request::Arch => arch(facts),
        Request::Epic { issue } => epic(run, issue.as_deref(), facts),
        Request::Gate2 { issue } => gate2(run, issue.as_deref(), facts)?,
        Request::Stage { stage: n, .. } => stage(run, *n)?,
        Request::Replan { from } => {
            let from = sid(*from);
            Approval::new(
                format!("Re-plan from {from}"),
                vec![
                    format!("- replace the cards of {from} onward"),
                    "- update the draft PR".to_owned(),
                    format!("- spawn a fresh implementer at {from}"),
                ],
                stop_options("<stages>"),
            )
        }
        Request::Gate4 { pr } => gate4(run, pr.as_deref())?,
        _ => return Err(Error::Usage),
    })
}

/// Only the last stage has no next stage to spawn. Without `--stage`
/// there is no stage to tell apart, so the text stays the general one.
fn stage(run: &Run, me: Option<u32>) -> Result<Approval, Error> {
    let sid = sid(me);
    let last = match me {
        Some(me) => next_stage(run, me)?.is_none(),
        None => false,
    };
    let batch = match me {
        Some(me) => {
            let main = Config::load(&run.run.layout.root)
                .map_or_else(|_| "main".to_owned(), |c| c.main_branch);
            let point = run.run.read(|r| {
                let wt = r.worktree()?;
                crate::run::tier::review_point(r.reader(), &wt, run.run.slug, me, &main)
            })?;
            match point {
                crate::run::tier::ReviewPoint::Batch(v) => Some(v),
                _ => None,
            }
        }
        None => None,
    };
    let commit = match batch {
        Some(v) => {
            let ids: Vec<String> = v.iter().map(|n| format!("s{n}")).collect();
            format!(
                "- commit the review fixes of {}, push, update the draft PR",
                ids.join(", ")
            )
        }
        None => format!("- commit {sid}, push, update the draft PR"),
    };
    Ok(Approval::new(
        format!("Stage {sid}"),
        vec![
            commit,
            if last {
                "- next stop: gate 4".to_owned()
            } else {
                "- spawn the next stage".to_owned()
            },
        ],
        Vec::new(),
    ))
}

fn gate1(epic: bool) -> Approval {
    if epic {
        return Approval::new(
            "Gate 1",
            strings(&[
                "- record the run as an epic (option 1) or a single run",
                "- hand the brief to the architect",
            ]),
            strings(&[
                "1. epic — a shared skeleton, one issue per slice (recommended)",
                "2. single run",
            ]),
        );
    }
    Approval::new(
        "Gate 1",
        strings(&["- hand the brief to the architect"]),
        Vec::new(),
    )
}

/// The architecture stop: the combined early stop also approves the brief
/// and lets gate 2 pass as a notice, and offers a stop at the plan too.
fn arch(facts: &Facts) -> Approval {
    let mut will = brief(facts);
    will.push(
        if facts.has_brief {
            "- hand brief and architecture to the planner"
        } else {
            "- hand the architecture to the planner"
        }
        .to_owned(),
    );
    let mut opts = Vec::new();
    if facts.stops == EarlyStops::Combined {
        will.push("- run gate 2 without a stop once the plan review is clean".to_owned());
        opts.push("1. stop at the plan too".to_owned());
    }
    Approval::new("Architecture", will, opts)
}

/// The epic stop's two filing lines: the epic itself, then its `n` slices.
fn epic_steps(issue: Option<&str>, n: usize, metadata: Metadata) -> [String; 2] {
    let existing = issue.filter(|i| !i.is_empty() && *i != "new");
    if metadata == Metadata::Native {
        let first = match existing {
            None => "file the milestone".to_owned(),
            Some(i) => format!("close issue {} and file the milestone", cite_text(i)),
        };
        return [
            first,
            format!("file {n} slice issues in order in the milestone"),
        ];
    }
    let first = match existing {
        None => "file the epic issue".to_owned(),
        Some(i) => format!("rewrite issue {} as the epic", cite_text(i)),
    };
    [
        first,
        format!("file {n} slice issues in order and link them from the epic"),
    ]
}

fn epic(run: &Run, issue: Option<&str>, facts: &Facts) -> Approval {
    let n = run.run_files().slices().unwrap_or_default().len();
    let [issue, slices] = epic_steps(issue, n, run.metadata);
    let mut w = brief(facts);
    w.push(format!("- {issue}"));
    w.push(format!("- {slices}"));
    w.push("- clean up — no code, no worktree".to_owned());
    Approval::new("Epic", w, Vec::new())
}

fn gate2(run: &Run, issue: Option<&str>, facts: &Facts) -> Result<Approval, Error> {
    let iw = match issue {
        None | Some("" | "new") => "file the issue".to_owned(),
        Some(i) => format!("rewrite issue {}", cite_text(i)),
    };
    let slug = run.run.slug;
    let branch = run
        .run
        .read(|r| r.field("branch"))?
        .unwrap_or_else(|| format!("<type>/{slug}"));
    let mut w = brief(facts);
    w.push(format!("- {iw}"));
    w.push(format!(
        "- create worktree .ferrule/worktrees/{slug} on branch {branch}"
    ));
    w.push(format!(
        "- create {} stage cards and spawn the implementer at {}",
        facts.stages,
        facts.first.as_deref().unwrap_or("s1"),
    ));
    w.push("- next stop: per the stage-stop rules".to_owned());
    Ok(Approval::new(
        "Gate 2",
        w,
        stop_options("<stages, e.g. s1,s3>"),
    ))
}

/// `  - <k>: <title> → milestone "<m>"` for follow-up draft `text`, or
/// `→ no milestone`: only a slice run files in the milestone its draft names.
fn follow_up_line(k: u32, text: &str, slice_run: bool) -> String {
    let d = artifacts::draft(text);
    match d.milestone.filter(|_| slice_run) {
        Some(m) => format!("  - {k}: {} → milestone \"{m}\"", d.title),
        None => format!("  - {k}: {} → no milestone", d.title),
    }
}

fn gate4(run: &Run, pr: Option<&str>) -> Result<Approval, Error> {
    let pr = match pr {
        Some(p) if !p.is_empty() => Some(p.to_owned()),
        _ => run.run.read(|r| r.field("pr"))?,
    };
    let k = run.run_files().follow_ups().len();
    let mut w = vec![format!(
        "- push, replace the draft's title and body, mark #{} ready",
        pr.as_deref().unwrap_or("<pr>")
    )];
    if k > 0 {
        w.push(format!("- file the {k} follow-up issues"));
        if run.metadata == Metadata::Native {
            let slice_run = run.run.read(|r| r.kind())? == RunKind::Slice;
            for (n, path) in run.run_files().follow_ups() {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                w.push(follow_up_line(n, &text, slice_run));
            }
        }
    }
    w.push("- wait for CI, clean up".to_owned());
    let hold = "stop (hold, e.g. for a manual run first)";
    let (opts, answer) = if k > 0 {
        (
            strings(&["1. follow-ups: <numbers | none> — file only these (default: all)"]),
            format!("approve [<n>[: <value>] …] · change <what> · re-plan: <why> · {hold}"),
        )
    } else {
        (
            Vec::new(),
            format!("approve · change <what> · re-plan: <why> · {hold}"),
        )
    };
    let mut a = Approval::new("Gate 4", w, opts);
    a.answer = answer;
    Ok(a)
}

/// Records what the last stop showed: `spec-rev=` and `arch-rev=` of the
/// files in its approval marker, and decisions.md's line count.
fn approved(run: &mut Run) -> Result<Vec<String>, Error> {
    let mut out = String::from("approved");
    for e in run
        .run
        .read(|r| seen(r.reader(), run.run.layout, run.run.slug))?
    {
        run.run.log(&e)?;
        let _ = write!(out, " {e}");
    }
    Ok(vec![out])
}

/// The events an approval records: `spec-rev=` and `arch-rev=` of the
/// files its marker shows, and decisions.md's line count. Read only, so a
/// gate can log them in the transaction that records it.
pub(crate) fn seen(r: &Reader<'_>, layout: &Layout, slug: &str) -> rusqlite::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for path in approval::shown(r, slug)? {
        let entry: fn(u32) -> Entry = match path.file_name().and_then(|n| n.to_str()) {
            Some("spec-diff.md") => Entry::SpecRev,
            Some("architecture.summary.md") => Entry::ArchRev,
            _ => continue,
        };
        out.extend(rev_of(&path).map(entry));
    }
    if let Some(d) = layout.run(slug).text(Artifact::Decisions) {
        out.push(Entry::DecisionsSeen(artifacts::line_count(&d)));
    }
    Ok(out)
}

/// The stage after `me`, if any.
fn next_stage(run: &Run, me: u32) -> Result<Option<u32>, Error> {
    Ok(run
        .run
        .read(|r| r.stages())?
        .into_iter()
        .map(|card| card.n)
        .find(|&n| n > me))
}

/// The one-line notice of a stage that auto-continues: its coverage comes from
/// the newest `gauntlet=pass` and its commit from the newest `pushed=`, each
/// after the run's last `rebase=`.
fn auto(run: &Run, stage: Option<u32>) -> Result<Vec<String>, Error> {
    let me = stage.ok_or(Error::Usage)?;
    let sid = sid(stage);
    let next = next_stage(run, me)?.map_or_else(|| "gate 4".to_owned(), |n| format!("s{n}"));
    let events = run
        .run
        .read(|r| r.events(&[Name::Gauntlet, Name::Pushed, Name::Rebase]))?;
    let after: Vec<_> = events
        .iter()
        .rev()
        .take_while(|e| !matches!(e.typed(), Typed::Rebase { .. }))
        .collect();
    let sha = after.iter().find_map(|e| match e.typed() {
        Typed::Pushed { sha } => Some(sha),
        _ => None,
    });
    let cov = after.iter().find_map(|e| match e.typed() {
        Typed::Gauntlet {
            result: Verdict::Pass,
            cov,
            ..
        } => Some(cov),
        _ => None,
    });
    let detail = run
        .run_files()
        .text(Artifact::ReviewVerdict)
        .and_then(|v| {
            v.lines().find_map(|l| {
                l.strip_prefix("Spec changes — ")
                    .and_then(|r| r.rsplit_once(" detail").map(|(d, _)| d.to_owned()))
            })
        })
        .unwrap_or_else(|| "none".to_owned());
    let minors = run
        .minors_fixed(Name::Review)?
        .map_or_else(String::new, |n| format!(" · minors fixed {n}"));
    Ok(vec![format!(
        "Landed {sid} · {} · review clean · gauntlet pass {} · pushed {} · spec detail: {detail}{minors} · next: {next} (auto-continue — say stop to hold)",
        run.run.slug,
        cov.flatten().unwrap_or("-"),
        sha.unwrap_or("-")
    )])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;
    use crate::card::board::testing as board;

    /// A missing card is refused before a missing `--stage` or `--from`.
    #[test]
    fn ut_render_refuses_a_missing_card_before_a_missing_flag() {
        let mut db = Board::memory().unwrap();
        let layout = Layout::new(PathBuf::from("."));
        let requests = [
            Request::Auto { stage: None },
            Request::ReplanNotice { from: None },
        ];
        let go = |db: &mut Board, request: &Request| {
            render(db, &layout, Metadata::Prose, "r", request, "t", &mut |_| {
                None
            })
        };
        for request in &requests {
            assert!(matches!(go(&mut db, request), Err(Error::Card)));
        }
        board::create(&mut db, "r", State::Open, &[], "t").unwrap();
        for request in &requests {
            assert!(matches!(go(&mut db, request), Err(Error::Usage)));
        }
    }

    /// The epic stop names a milestone on a tracker with them, an issue and its list otherwise.
    #[test]
    fn ut_epic_steps_name_a_milestone_or_an_issue() {
        assert_eq!(
            epic_steps(None, 3, Metadata::Native),
            [
                "file the milestone",
                "file 3 slice issues in order in the milestone"
            ]
        );
        assert_eq!(
            epic_steps(Some("12"), 3, Metadata::Native),
            [
                "close issue #12 and file the milestone",
                "file 3 slice issues in order in the milestone"
            ]
        );
        assert_eq!(
            epic_steps(Some("new"), 2, Metadata::Native)[0],
            "file the milestone"
        );
        assert_eq!(
            epic_steps(None, 3, Metadata::Prose),
            [
                "file the epic issue",
                "file 3 slice issues in order and link them from the epic"
            ]
        );
        assert_eq!(
            epic_steps(Some("12"), 3, Metadata::Prose)[0],
            "rewrite issue #12 as the epic"
        );
    }

    /// GA-R-201 — the epic stop cites a Jira issue by its bare key.
    #[test]
    fn ut_epic_steps_cite_a_jira_key() {
        assert_eq!(
            epic_steps(Some("KEY-1"), 3, Metadata::Native)[0],
            "close issue KEY-1 and file the milestone"
        );
        assert_eq!(
            epic_steps(Some("KEY-1"), 3, Metadata::Prose)[0],
            "rewrite issue KEY-1 as the epic"
        );
    }

    /// RU-R-029 — gate 4 shows each follow-up's milestone, or that it has none.
    #[test]
    fn ut_gate4_shows_each_follow_ups_milestone() {
        let text = "# Share the helper\n\nMilestone: Epic one\nBody\n";
        assert_eq!(
            follow_up_line(1, text, true),
            "  - 1: Share the helper → milestone \"Epic one\""
        );
        assert_eq!(
            follow_up_line(2, "# Other\n\nMilestone: none\nBody\n", true),
            "  - 2: Other → no milestone"
        );
        assert_eq!(
            follow_up_line(3, "# Plain\n\nBody\n", true),
            "  - 3: Plain → no milestone"
        );
        // A run that is no slice run files in no milestone, whatever the draft names.
        assert_eq!(
            follow_up_line(1, text, false),
            "  - 1: Share the helper → no milestone"
        );
    }

    #[test]
    fn ut_replan_unseen_reads_the_stop_by_key() {
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "r", State::Open, &[], "t").unwrap();
        board::insert_body(&mut db, "r", "t", "replan=pre-authorized");
        board::insert_body(&mut db, "r", "t", "stop gate=gate4 kind=approval");
        board::insert_body(&mut db, "r", "t", "note replan=pre-authorized");
        let layout = Layout::new(PathBuf::from("."));
        let run = Run {
            run: RunHandle::new(&mut db, &layout, "r", "t"),
            metadata: Metadata::Prose,
        };
        assert!(!run.replan_unseen().unwrap());
        board::insert_body(run.run.db, "r", "t", "replan=pre-authorized");
        assert!(run.replan_unseen().unwrap());
    }

    /// The stop `request` of a run whose card has `fields` and no files.
    fn stop_of(fields: &[(&str, &str)], request: &Request) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let mut db = Board::memory().unwrap();
        let fields: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        board::create(&mut db, "r", State::Open, &fields, "t").unwrap();
        render(
            &mut db,
            &layout,
            Metadata::Prose,
            "r",
            request,
            "t",
            &mut |_| None,
        )
        .unwrap()
    }

    /// Pins that the gate 2 text prints an empty `branch` field as empty,
    /// and names a branch only when there is no field.
    #[test]
    fn ut_gate2_text_keeps_an_empty_branch() {
        let request = Request::Gate2 { issue: None };
        let line = |fields: &[(&str, &str)]| {
            stop_of(fields, &request)
                .into_iter()
                .find(|l| l.starts_with("- create worktree"))
                .unwrap()
        };
        assert_eq!(
            line(&[("branch", "")]),
            "- create worktree .ferrule/worktrees/r on branch "
        );
        assert_eq!(
            line(&[]),
            "- create worktree .ferrule/worktrees/r on branch <type>/r"
        );
    }

    /// Pins that the gate 4 text prints an empty `pr` field as empty, and
    /// `<pr>` only when there is no field.
    #[test]
    fn ut_gate4_text_keeps_an_empty_pr() {
        let request = Request::Gate4 { pr: None };
        let line = |fields: &[(&str, &str)]| {
            stop_of(fields, &request)
                .into_iter()
                .find(|l| l.starts_with("- push"))
                .unwrap()
        };
        assert_eq!(
            line(&[("pr", "")]),
            "- push, replace the draft's title and body, mark # ready"
        );
        assert_eq!(
            line(&[]),
            "- push, replace the draft's title and body, mark #<pr> ready"
        );
    }

    #[test]
    fn ut_reorder_keeps_items_under_their_header() {
        let lines = [
            "Review: x",
            "Needs user:",
            "- a",
            "Plan: p",
            "Follow-up 1: one",
            "Issue: t",
            "Confirm:",
            "- c",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            reorder(lines, Some("41")),
            [
                "Plan: p",
                "Issue: reuse #41 — t",
                "Follow-ups:",
                "- 1: one",
                "Confirm:",
                "- c",
                "Review: x",
                "Needs user:",
                "- a"
            ]
        );
    }

    /// BO-R-029 — a stop whose line is rejected shows no stop text.
    #[test]
    fn ut_rejected_line_is_no_missing_card() {
        let mut db = Board::memory().unwrap();
        let layout = Layout::new(PathBuf::from("."));
        board::create(&mut db, "r", State::Open, &[], "t").unwrap();
        let late = "2026-10-05T09:00".repeat(12);
        let request = Request::Blocked {
            stage: Some(1),
            reason: None,
        };
        let got = render(
            &mut db,
            &layout,
            Metadata::Prose,
            "r",
            &request,
            &late,
            &mut |_| None,
        );
        let e = got.unwrap_err();
        assert!(
            matches!(
                e,
                Error::Board(WriteError {
                    cause: Cause::Rejected(_),
                    ..
                })
            ),
            "{e}"
        );
        assert!(e.to_string().contains("reason=length"), "{e}");
    }
}
