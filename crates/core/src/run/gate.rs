//! Starting a run and recording its approvals: the board work the
//! orchestrator does around each gate, so no card is written by hand.
//!
//! Gate 2 creates the stage cards from `plan.md`'s `## Shared` stage table,
//! the one plan read the orchestrator makes:
//!
//! ```text
//! | Stage | Title | Files | Blocked by |
//! |---|---|---|---|
//! | s0 | Land spec | docs/specs/modbus/requirements.md | — |
//! | s1 | Add backoff | ferrowl-modbus/src/client_core.rs, ferrowl-modbus/src/lib.rs | s0 |
//! ```

use crate::artifacts::Artifact;
use crate::artifacts::at;
use crate::card::board::{self, Cause, Event, NewCard, State, WriteError};
use crate::card::entry::Entry;
use crate::issue::filing::{self, SliceOrigin};
use std::path::{Path, PathBuf};

use crate::card::typed::{Change, Grant, Name, Typed};
use crate::config::Config;
use crate::git;
use crate::issue::request::{self, Part};
use crate::pr::publish;
use crate::project::Layout;
use crate::prompt;
use crate::refusal::Refusal;
use crate::remote::{self, Hosts, IssueTracker, ItemRef};
use crate::run::check;
use crate::run::steps::{self, Asker, Point, Skipped};
use crate::run::tier::{self, Risk, Tier, TierRefused};
use crate::store::{Board, Reader};

/// Why `run init`, `gate approve` or `stage replan` refused.
#[derive(Debug)]
pub enum GateRefusal {
    /// The run already has a card or stage cards.
    Exists,
    /// No such run or stage card.
    Card,
    /// A step before this one was skipped.
    Skipped(Skipped),
    /// plan.md is missing from the run directory.
    NoPlan,
    /// plan.md has no stage table.
    NoStages,
    /// The re-plan's stage table leaves the run with no stage.
    NoStageLeft,
    /// `--issue` is neither `new` nor a number.
    Usage,
    /// `git worktree add` failed.
    Worktree(git::GitError),
    /// The run card cannot move to inprogress.
    Move,
    /// No replan was started since the last approval.
    NoReplan,
    /// A gate approved before the one it follows: the missing gate and
    /// the flags its approval takes.
    Order {
        /// The gate to approve first.
        missing: &'static str,
        /// The flags its approval takes.
        flags: &'static str,
    },
    /// A gate approved while the run card is in a state it is not
    /// approved in.
    State {
        /// The gate to approve.
        gate: Gate,
        /// The run card's state.
        state: State,
    },
    /// `gate1 --epic` on a run past gate 1.
    Epic,
    /// `gate change` on a run whose `arch` field already holds a value.
    Answered {
        /// The gate that was answered.
        gate: Gate,
        /// The value the `arch` field holds.
        arch: String,
    },
    /// gate2's `--branch` differs from the branch the card records.
    Branch(String),
    /// The new plan redefines a stage already committed.
    Committed(u32),
    /// The stage numbers do not rise in plan order.
    StageOrder {
        /// The first wrong stage.
        order: Unordered,
        /// The first stage the re-plan may replace. `None` at gate 2.
        from: Option<u32>,
    },
    /// A skipped tier on a stage that carries a risk.
    Tier {
        /// The stage's number.
        stage: u32,
        /// The risk it carries.
        risk: Risk,
    },
    /// A plan risk word that names no risk.
    RiskWord {
        /// The stage's number.
        stage: u32,
        /// The unknown word.
        word: String,
    },
    /// A slice run on an issue with open blockers, before the user approved.
    Blocked {
        /// The issue the run was to start on.
        issue: String,
        /// The open blockers' cites. None when only hidden ones are open.
        blockers: Vec<String>,
        /// Open blockers the host counts but does not show.
        unreadable: u32,
    },
}

impl GateRefusal {
    /// The reason word.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            GateRefusal::Exists => "exists",
            GateRefusal::Card => "card",
            GateRefusal::Skipped(_) => "step",
            GateRefusal::NoPlan => "no-plan",
            GateRefusal::NoStages | GateRefusal::NoStageLeft => "no-stages",
            GateRefusal::Usage => "usage",
            GateRefusal::Worktree(_) => "worktree",
            GateRefusal::Move => "move",
            GateRefusal::NoReplan => "no-replan",
            GateRefusal::Order { .. } => "order",
            GateRefusal::State { .. } => "state",
            GateRefusal::Epic => "epic",
            GateRefusal::Answered { .. } => "answered",
            GateRefusal::Branch(_) => "branch",
            GateRefusal::Committed(_) => "committed",
            GateRefusal::StageOrder { .. } => "stage-order",
            GateRefusal::Tier { .. } | GateRefusal::RiskWord { .. } => "tier",
            GateRefusal::Blocked { .. } => "blocked",
        }
    }

    /// The `<verb>=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, verb: &'static str, slug: &str) -> Refusal {
        let r = Refusal::new(verb, self.as_str());
        match self {
            GateRefusal::Skipped(skipped) => skipped.refusal(verb),
            GateRefusal::StageOrder { order, from } => order.refusal(verb, *from),
            GateRefusal::Exists => r.hint(format!(
                "the run exists; resume it with `ferrule run reconcile {slug}`"
            )),
            GateRefusal::Card => Refusal::card(verb),
            GateRefusal::NoPlan => r.hint(format!("write .ferrule/runs/{slug}/plan.md first")),
            GateRefusal::NoStages => r.hint("add the `## Shared` stage table to plan.md"),
            GateRefusal::NoStageLeft => r.hint(format!(
                "the plan leaves the run with no stage; to give the run up: ferrule run abandon {slug}"
            )),
            GateRefusal::Usage => r.hint("--issue takes `new` or an issue number"),
            GateRefusal::Worktree(e) => r
                .detail(&e.stderr)
                .hint("git could not add the worktree; check `git worktree list` and --branch"),
            GateRefusal::Move => r.hint(format!(
                "the run card cannot move to inprogress; see `ferrule board show {slug}`"
            )),
            GateRefusal::NoReplan => r.hint(format!(
                "no replan is pending; start one: ferrule stage replan {slug} start"
            )),
            GateRefusal::Order { missing, flags } => r.field("missing", missing).hint(format!(
                "approve {missing} first: ferrule gate approve {slug} {missing}{flags}"
            )),
            GateRefusal::State { gate, state } => {
                let states: Vec<&str> = gate.states().iter().map(|s| s.as_str()).collect();
                r.field("state", state).hint(format!(
                    "{} is approved only while the run card is {}; see `ferrule run status {slug}`",
                    gate.as_str(),
                    states.join(" or ")
                ))
            }
            GateRefusal::Epic => r.hint(format!(
                "the run is past gate 1 (arch or gate2 recorded, or stage cards exist); \
                 an epic is chosen at gate 1 only; see `ferrule run status {slug}`"
            )),
            GateRefusal::Answered { gate, arch } => r.field("arch", arch).hint(format!(
                "the {} stop was answered on {arch}; a later change goes through a new revision; \
                 see `ferrule run status {slug}`",
                gate.as_str()
            )),
            GateRefusal::Branch(card) => r.field("branch", card).hint(format!(
                "the run's branch is {card}; drop --branch or pass --branch {card}"
            )),
            GateRefusal::Committed(n) => r.field("stage", format!("s{n}")).hint(format!(
                "s{n} is committed and stays; number the new plan's stages around it"
            )),
            GateRefusal::RiskWord { stage, word } => r
                .field("stage", format!("s{stage}"))
                .field("risk", word)
                .hint(format!(
                    "fix s{stage}'s Risk cell: `{word}` is none of host-writes, persisted-state, public-surface"
                )),
            GateRefusal::Tier { stage, risk } => r
                .field("stage", format!("s{stage}"))
                .field("risk", risk.as_str())
                .hint(format!(
                    "give s{stage} another tier with --tiers s{stage}=own or batched"
                )),
            GateRefusal::Blocked {
                issue,
                blockers,
                unreadable,
            } => {
                let named = if blockers.is_empty() {
                    "-".to_owned()
                } else {
                    blockers.join(",")
                };
                let r = r.field("issue", issue).field("blockers", named);
                let r = if *unreadable > 0 {
                    r.field("unreadable", unreadable)
                } else {
                    r
                };
                r.hint(format!(
                    "ask the user, naming the blockers; on approval: \
                     ferrule run init {slug} --issue {issue} --start-blocked"
                ))
            }
        }
    }
}

/// Why a gate command failed.
#[derive(Debug)]
pub enum Error {
    /// The status-line refusal.
    Refused(GateRefusal),
    /// The host failed.
    Remote(remote::Error),
    /// The issue or the PR could not be published.
    Publish(publish::Error),
    /// A rejected log line and every other cause without a variant of its own.
    Board(WriteError),
    /// A file could not be read or written.
    Io(std::io::Error),
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused(r) => write!(f, "refused: {}", r.as_str()),
            Error::Remote(e) => write!(f, "{e}"),
            Error::Publish(e) => write!(f, "{e}"),
            Error::Board(e) => write!(f, "{e}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Sql(e) => write!(f, "state database: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Refused(_) => None,
            Error::Remote(e) => Some(e),
            Error::Publish(e) => Some(e),
            Error::Board(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::Sql(e) => Some(e),
        }
    }
}

impl From<WriteError> for Error {
    fn from(e: WriteError) -> Self {
        match e.cause {
            Cause::NoCard => Error::Refused(GateRefusal::Card),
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

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<remote::Error> for Error {
    fn from(e: remote::Error) -> Self {
        Error::Remote(e)
    }
}

impl From<publish::Error> for Error {
    fn from(e: publish::Error) -> Self {
        Error::Publish(e)
    }
}

impl From<filing::Error> for Error {
    fn from(e: filing::Error) -> Self {
        match e {
            filing::Error::Remote(e) => Error::Remote(e),
            other => Error::Publish(other.into()),
        }
    }
}

fn write_lines(path: &Path, lines: &[String]) -> std::io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    std::fs::write(path, format!("{}\n", lines.join("\n"))).map_err(|e| at(path, e))
}

/// What `run init` starts a run on.
#[derive(Debug, Clone, Copy)]
pub struct Init<'a> {
    /// The issue to start from.
    pub issue: Option<&'a ItemRef>,
    /// A `/fe-request` run: no slice is detected.
    pub request: bool,
    /// The user approved starting a slice with open blockers.
    pub start_blocked: bool,
}

/// The longest blocker text a `blocked-start` line carries, in chars.
const BLOCKER_TEXT: usize = 100;

/// The open blockers as the card logs them: the cites joined by `, `, then
/// the unreadable count. Cites are dropped from the end, a `+<j> more`
/// standing for them, until the text fits.
fn blocker_text(cites: &[String], unreadable: u32) -> String {
    let unread = |lead: bool| match (unreadable, lead) {
        (0, _) => None,
        (k, true) => Some(format!("+{k} unreadable")),
        (k, false) => Some(format!("{k} unreadable")),
    };
    let join = |kept: usize| {
        let head = cites[..kept].join(", ");
        let more = (kept < cites.len()).then(|| format!("+{} more", cites.len() - kept));
        let lead = !head.is_empty() || more.is_some();
        [Some(head).filter(|h| !h.is_empty()), more, unread(lead)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    };
    (0..=cites.len())
        .rev()
        .map(join)
        .find(|t| t.chars().count() <= BLOCKER_TEXT)
        .unwrap_or_else(|| join(0))
}

/// Creates the run card and the run's directory. With an issue the user
/// named, stores its request and any brief it carries. On a tracker with
/// milestones an issue in one is a slice of it: the card records `kind:
/// slice`, `milestone` and `slice`, the milestone's description is
/// `epic.md`, and open blockers refuse the start until `start_blocked`
/// (the card then logs `blocked-start`). On a tracker without, a slice
/// issue gets its `**Part of epic**` line and the epic as it stands, and
/// the card records `kind: slice` and `epic`. The card records the named
/// issue as `named-issue`. With `request` the run is a `/fe-request` run:
/// the card records `kind: request` and nothing is looked up.
///
/// # Errors
///
/// The run exists, the issue or its links cannot be read, or an open
/// blocker is not approved.
pub fn init(
    db: &mut Board,
    layout: &Layout,
    tracker: &dyn IssueTracker,
    slug: &str,
    spec: Init<'_>,
    now: &str,
) -> Result<Option<SliceOrigin>, Error> {
    let Init {
        issue,
        request,
        start_blocked,
    } = spec;
    if db.read(|r| {
        Ok::<_, rusqlite::Error>(r.state(slug)?.is_some() || !r.stages(slug)?.is_empty())
    })? {
        return Err(Error::Refused(GateRefusal::Exists));
    }
    let item = issue.map(|n| tracker.view(n)).transpose()?;
    let mut fields = Vec::new();
    let mut log = Vec::new();
    if request {
        fields.push(("kind".to_owned(), "request".to_owned()));
    }
    if let Some(n) = issue {
        fields.push(("named-issue".to_owned(), n.to_string()));
    }
    let mut slice = None;
    if let (Some(n), Some(item), false) = (issue, &item, request) {
        slice = tracker.filing().slice_of(n, item)?;
    }
    if let (Some(n), Some(s)) = (issue, &slice) {
        fields.push(("kind".to_owned(), "slice".to_owned()));
        fields.push((s.epic.key.to_owned(), s.epic.id.to_string()));
        if let Some(rank) = s.rank {
            fields.push(("slice".to_owned(), rank.to_string()));
        }
        if !s.blockers.is_empty() || s.unreadable > 0 {
            if !start_blocked {
                return Err(Error::Refused(GateRefusal::Blocked {
                    issue: n.to_string(),
                    blockers: s.blockers.clone(),
                    unreadable: s.unreadable,
                }));
            }
            log.push(Entry::BlockedStart {
                blockers: blocker_text(&s.blockers, s.unreadable),
            });
        }
    }
    fields.push(("steps".to_owned(), "checked".to_owned()));
    let card = NewCard {
        id: slug.to_owned(),
        state: State::Open,
        fields,
        log,
    };
    db.write(|w| Ok::<_, Error>(w.create_all(&[card], now)?))?;
    let dir = layout.run_dir(slug);
    std::fs::create_dir_all(&dir).map_err(|e| at(&dir, e))?;
    let run = layout.run(slug);
    if let Some(item) = &item {
        write_lines(
            &run.path(Artifact::Request),
            &request::part(&item.body, Part::Request),
        )?;
        if request::ferrule_wrote(&item.body) {
            write_lines(
                &run.path(Artifact::IssueSpec),
                &request::part(&item.body, Part::Spec),
            )?;
        }
    }
    if let Some(s) = &slice {
        write_lines(&run.path(Artifact::SliceLine), &s.line)?;
        if !s.text.is_empty() {
            run.write(Artifact::Epic, &s.text)?;
        }
    }
    Ok(slice)
}

/// A gate the user approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The brief.
    Gate1,
    /// The architecture.
    Arch,
    /// An epic's shared core and its slices.
    Epic,
    /// The plan and the tracking issue.
    Gate2,
    /// A stage stop: only what was shown is recorded.
    Stage,
    /// A re-plan stop: only what was shown is recorded.
    Replan,
    /// The pull request.
    Gate4,
}

impl Gate {
    /// The word the command line and the log use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Gate::Gate1 => "gate1",
            Gate::Arch => "arch",
            Gate::Epic => "epic",
            Gate::Gate2 => "gate2",
            Gate::Stage => "stage",
            Gate::Replan => "replan",
            Gate::Gate4 => "gate4",
        }
    }

    /// The run card field the approval dates. `None` for the stops
    /// that recur.
    #[must_use]
    pub fn field(self) -> Option<&'static str> {
        match self {
            Gate::Gate1 => Some("gate1"),
            Gate::Arch | Gate::Epic => Some("arch"),
            Gate::Gate2 => Some("gate2"),
            Gate::Gate4 => Some("gate4"),
            Gate::Stage | Gate::Replan => None,
        }
    }

    /// The run card states the gate is approved in.
    #[must_use]
    pub fn states(self) -> &'static [State] {
        match self {
            Gate::Gate1 | Gate::Arch | Gate::Epic => &[State::Open],
            // Re-approving gate2 resumes a run that died after it.
            Gate::Gate2 => &[State::Open, State::InProgress],
            Gate::Stage | Gate::Replan | Gate::Gate4 => &[State::InProgress, State::InReview],
        }
    }
}

/// Whether `v` holds something: a date, or `no-arch`/`skipped`.
fn has(v: Option<&str>) -> bool {
    v.is_some_and(|v| !v.trim().is_empty())
}

/// The gate `gate` follows when it is not approved yet, and the flags its
/// approval takes: `epic` needs `kind: epic` (gate1 --epic), gate2 an
/// `arch` (a date, `no-arch` or `skipped`), every later gate `gate2`.
/// gate1 and arch have none: a non-behavior run starts at arch.
fn missing(
    r: &Reader<'_>,
    slug: &str,
    gate: Gate,
) -> rusqlite::Result<Option<(&'static str, &'static str)>> {
    let field = |k: &str| r.field(slug, k);
    Ok(match gate {
        Gate::Gate1 | Gate::Arch => None,
        Gate::Epic => (field("kind")?.as_deref() != Some("epic")).then_some(("gate1", " --epic")),
        Gate::Gate2 => (!has(field("arch")?.as_deref())).then_some(("arch", "")),
        Gate::Stage | Gate::Replan | Gate::Gate4 => {
            (!has(field("gate2")?.as_deref())).then_some(("gate2", ""))
        }
    })
}

/// One row of the `## Shared` stage table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStage {
    /// The stage number, `3` for `s3`.
    pub n: u32,
    /// The stage's title.
    pub title: String,
    /// The files it touches.
    pub files: Vec<String>,
    /// The stages it waits for, `s<n>` each.
    pub blocked_by: Vec<String>,
    /// The tier the plan proposes. `None` reads as own.
    pub tier: Option<Tier>,
    /// What forbids the skipped tier.
    pub risk: Vec<Risk>,
    /// Risk words that name no risk.
    pub unknown_risk: Vec<String>,
}

fn cells_list(cell: &str) -> Vec<String> {
    cell.split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != "—" && *c != "-")
        .map(|c| c.trim_matches('`').to_owned())
        .collect()
}

/// The stage table of `plan.md`'s `## Shared` section.
#[must_use]
pub fn plan_stages(plan: &str) -> Vec<PlanStage> {
    let mut on = false;
    let mut out = Vec::new();
    for line in crate::markdown::classified(plan) {
        if line.fenced || line.delimiter {
            continue;
        }
        let l = line.text;
        if l.starts_with("## ") {
            on = l == "## Shared";
            continue;
        }
        if !on {
            continue;
        }
        let cells: Vec<&str> = l.split('|').map(str::trim).collect();
        if cells.len() < 6 || !cells[0].is_empty() {
            continue;
        }
        let Some(n) = cells[1].strip_prefix('s').and_then(|n| n.parse().ok()) else {
            continue;
        };
        let (tier, risk, unknown_risk) = if cells.len() >= 8 {
            let words = cells_list(cells[6]);
            (
                Tier::parse(cells[5]),
                words.iter().filter_map(|w| Risk::parse(w)).collect(),
                words
                    .iter()
                    .filter(|w| Risk::parse(w).is_none())
                    .cloned()
                    .collect(),
            )
        } else {
            (None, Vec::new(), Vec::new())
        };
        out.push(PlanStage {
            n,
            title: cells[2].to_owned(),
            files: cells_list(cells[3]),
            blocked_by: cells_list(cells[4]),
            tier,
            risk,
            unknown_risk,
        });
    }
    out
}

/// The first stage whose number is not higher than the one above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unordered {
    /// The stage's number.
    pub stage: u32,
    /// The number of the stage above it.
    pub above: u32,
}

impl Unordered {
    /// `<verb>=refused reason=stage-order stage=s<n> hint=<fix>`
    ///
    /// `from`: the first stage the re-plan may replace. `None` at gate 2.
    #[must_use]
    pub fn refusal(&self, verb: &'static str, from: Option<u32>) -> Refusal {
        let Unordered { stage, above } = self;
        let fix = match from {
            None => "renumber the stages without a commit so that each number is higher than the \
                     one above"
                .to_owned(),
            Some(from) => format!(
                "sort the rows of committed stages by number, leave out those numbered s{from} or \
                 higher (their cards stay), and renumber the stages without a commit so that each \
                 number is higher than the one above"
            ),
        };
        Refusal::new(verb, "stage-order")
            .field("stage", format!("s{stage}"))
            .hint(format!(
                "s{stage} stands below s{above} in plan.md's stage table; {fix}"
            ))
    }
}

/// Takes the whole table in table order. Empty and one-row tables pass.
///
/// # Errors
///
/// The first stage whose number is not higher than the one above it.
pub fn check_order(stages: &[PlanStage]) -> Result<(), Unordered> {
    for pair in stages.windows(2) {
        let (above, stage) = (pair[0].n, pair[1].n);
        if stage <= above {
            return Err(Unordered { stage, above });
        }
    }
    Ok(())
}

/// The stages plan.summary.md's `Stop` column marks `yes`.
#[must_use]
pub fn summary_stops(summary: &str) -> Vec<u32> {
    crate::artifacts::rows(summary)
        .iter()
        .filter(|r| r.stop().is_some())
        .map(|r| r.n)
        .collect()
}

/// The new stage cards of `stages`, open, with the settled stops and tiers
/// (`own` for a stage `tiers` does not name).
#[must_use]
pub fn stage_cards(
    slug: &str,
    stages: &[PlanStage],
    stops: &[u32],
    tiers: &[(u32, Tier)],
    branch: &str,
) -> Vec<NewCard> {
    stages
        .iter()
        .map(|s| {
            let deps: Vec<String> = s.blocked_by.iter().map(|d| format!("{slug}.{d}")).collect();
            NewCard {
                id: format!("{slug}.s{}", s.n),
                state: State::Open,
                fields: vec![
                    ("title".to_owned(), s.title.clone()),
                    ("blocked-by".to_owned(), format!("[{}]", deps.join(", "))),
                    ("files".to_owned(), format!("[{}]", s.files.join(", "))),
                    ("branch".to_owned(), branch.to_owned()),
                    (
                        "stop".to_owned(),
                        if stops.contains(&s.n) { "yes" } else { "no" }.to_owned(),
                    ),
                    (
                        "tier".to_owned(),
                        tiers
                            .iter()
                            .find(|(n, _)| *n == s.n)
                            .map_or(Tier::Own, |(_, t)| *t)
                            .as_str()
                            .to_owned(),
                    ),
                ],
                log: Vec::new(),
            }
        })
        .collect()
}

/// `--stops` as given, when every item is an `s<n>`: a typo would
/// otherwise drop a stop the user asked for.
///
/// # Errors
/// The item that is no stage id.
pub fn parse_stops(v: &str) -> Result<String, String> {
    for item in v.split(',').map(str::trim) {
        let ok = item
            .strip_prefix('s')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            && item[1..].parse::<u32>().is_ok();
        if !ok {
            return Err(format!("'{item}' is no stage id; give them as s1,s3"));
        }
    }
    Ok(v.to_owned())
}

/// `--live-repo`: `<owner>/<name>`, each part plain characters.
///
/// # Errors
/// GA-E-005: the value that is no `<owner>/<name>`.
pub fn parse_live_repo(v: &str) -> Result<String, String> {
    let plain = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    match v.split_once('/') {
        Some((owner, name)) if plain(owner) && plain(name) => Ok(v.to_owned()),
        _ => Err(format!("'{v}' is no repository; give it as <owner>/<name>")),
    }
}

/// [`tier::settle`], its refusal as a gate refusal.
fn settle_tiers(stages: &[PlanStage], over: &[(u32, Tier)]) -> Result<Vec<(u32, Tier)>, Error> {
    tier::settle(stages, over).map_err(|e| match e {
        TierRefused::Risky { stage, risk } => Error::Refused(GateRefusal::Tier { stage, risk }),
        TierRefused::UnknownRisk { stage, word } => {
            Error::Refused(GateRefusal::RiskWord { stage, word })
        }
        // `parse_overrides` refuses these; `settle` never returns them.
        TierRefused::UnknownStage(_) | TierRefused::UnknownTier(_) => {
            Error::Refused(GateRefusal::Usage)
        }
    })
}

/// `stops=s1,s3`.
#[must_use]
pub fn stop_arg(v: Option<&str>) -> Vec<u32> {
    v.unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().strip_prefix('s')?.parse().ok())
        .collect()
}

/// A gate the user approved, with what that gate's approval takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Approval {
    /// `epic`: the run is an epic.
    Gate1 {
        /// The run is an epic.
        epic: bool,
    },
    /// `plan_stop`: gate 2 stops for the user instead of passing as a notice.
    Arch {
        /// Gate 2 stops for the user.
        plan_stop: bool,
    },
    /// The epic's approval.
    Epic,
    /// The plan's approval.
    Gate2(Gate2),
    /// A stage's approval.
    Stage,
    /// A re-plan's approval.
    Replan,
    /// The PR's approval.
    Gate4,
}

/// What gate 2 takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gate2 {
    /// As typed: read after the plan checks, so refusals keep their order.
    pub issue: Option<String>,
    /// The branch to work on instead of the default one.
    pub branch: Option<String>,
    /// Stages that stop, beyond those plan.summary.md marks.
    pub stops: Vec<u32>,
    /// Tiers that replace the plan's, by stage number.
    pub tiers: Vec<(u32, Tier)>,
    /// The repository a live check may write to, `<owner>/<name>`.
    pub live_repo: Option<String>,
}

impl Approval {
    /// The gate approved.
    #[must_use]
    pub fn gate(&self) -> Gate {
        match self {
            Approval::Gate1 { .. } => Gate::Gate1,
            Approval::Arch { .. } => Gate::Arch,
            Approval::Epic => Gate::Epic,
            Approval::Gate2(_) => Gate::Gate2,
            Approval::Stage => Gate::Stage,
            Approval::Replan => Gate::Replan,
            Approval::Gate4 => Gate::Gate4,
        }
    }
}

/// What an approval did, for the status line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Approved {
    /// The `prompt render approved` record (`spec-rev=… decisions-seen=…`).
    pub record: String,
    /// The tracking issue.
    pub issue: Option<ItemRef>,
    /// The run's worktree.
    pub worktree: Option<String>,
    /// The number of stage cards created.
    pub stages: Option<usize>,
    /// The gate was approved already: its date is kept.
    pub recorded: bool,
}

/// Gate 2's work, in order: the issue filed or rewritten and the worktree
/// and branch (both idempotent), then one board transaction: the dates,
/// branch, the run card moved, the stage cards created. A refused
/// move leaves no gate 2 field and no stage card.
#[allow(clippy::too_many_arguments)]
fn approve_gate2(
    db: &mut Board,
    layout: &Layout,
    config: &Config,
    hosts: &Hosts,
    slug: &str,
    gate2: &Gate2,
    now: &str,
    gate1_pending: bool,
    out: &mut Approved,
) -> Result<(), Error> {
    let today = now.get(..10).unwrap_or(now);
    let run = layout.run(slug);
    let stages = run
        .plan()
        .map_err(|_| Error::Refused(GateRefusal::NoPlan))?;
    if stages.is_empty() {
        return Err(Error::Refused(GateRefusal::NoStages));
    }
    check_order(&stages)
        .map_err(|order| Error::Refused(GateRefusal::StageOrder { order, from: None }))?;
    let mut stops = run.plan_stops();
    stops.extend(&gate2.stops);
    // A stage marked to stop takes its own review.
    let mut over = gate2.tiers.clone();
    over.extend(stops.iter().map(|&n| (n, Tier::Own)));
    let tiers = settle_tiers(&stages, &over)?;
    let reuse = match gate2.issue.as_deref() {
        None | Some("" | "new") => None,
        Some(n) => Some(n.parse().map_err(|_| Error::Refused(GateRefusal::Usage))?),
    };
    let recorded = db
        .read(|r| r.field(slug, "branch"))?
        .filter(|b| !b.is_empty());
    if let (Some(card), Some(asked)) = (&recorded, &gate2.branch)
        && card != asked
    {
        return Err(Error::Refused(GateRefusal::Branch(card.clone())));
    }
    let branch = recorded
        .or_else(|| gate2.branch.clone())
        .unwrap_or_else(|| format!("feat/{slug}"));
    let mut run = publish::Run::new(db, layout, config, slug, now, hosts);
    out.issue = Some(run.file_run(reuse)?.0);
    let wt = db.read(|r| r.run(layout, slug).worktree())?;
    super::ensure_worktree(layout, &wt, &branch, &config.main_branch)
        .map_err(|e| Error::Refused(GateRefusal::Worktree(e)))?;
    out.worktree = Some(
        wt.strip_prefix(&layout.root)
            .unwrap_or(&wt)
            .display()
            .to_string(),
    );
    let mut fields = vec![("branch".to_owned(), branch.clone())];
    if gate1_pending {
        fields.push(("gate1".to_owned(), today.to_owned()));
    }
    if !out.recorded {
        fields.push(("gate2".to_owned(), today.to_owned()));
    }
    if let Some(repo) = &gate2.live_repo {
        fields.push(("live-repo".to_owned(), repo.clone()));
    }
    let existing = db.read(|r| r.stages(slug))?;
    let fresh: Vec<PlanStage> = stages
        .into_iter()
        .filter(|s| !existing.iter().any(|card| card.n == s.n))
        .collect();
    let cards = stage_cards(slug, &fresh, &stops, &tiers, &branch);
    db.write(|w| {
        w.set_all(slug, &fields)?;
        w.move_card(slug, State::InProgress, now, &|_, _| false)
            .map_err(refused_move)?;
        Ok::<_, Error>(w.create_all(&cards, now)?)
    })?;
    out.stages = Some(db.read(|r| r.stages(slug))?.len());
    Ok(())
}

/// A move the board forbids is a refused gate. Every other cause converts.
fn refused_move(e: WriteError) -> Error {
    match e.cause {
        Cause::Refused { .. } => Error::Refused(GateRefusal::Move),
        Cause::NoCard
        | Cause::Exists
        | Cause::BadId
        | Cause::Field(_)
        | Cause::Rejected(_)
        | Cause::Sql(_) => e.into(),
    }
}

/// Records `approval`: its date, what was shown, and
/// at gate 2 the issue, the worktree, the run card's move and the stage
/// cards. Refused before anything is written when a gate it follows is
/// not approved or the run card is in a state the gate is not approved
/// in. Approving a gate again keeps its date (`recorded`).
pub fn approve(
    db: &mut Board,
    layout: &Layout,
    config: &Config,
    hosts: &Hosts,
    slug: &str,
    approval: &Approval,
    now: &str,
) -> Result<Approved, Error> {
    let gate = approval.gate();
    let today = now.get(..10).unwrap_or(now);
    let (gate1_pending, mut out, mut fields, seen) = db.read(|r| {
        let Some(state) = r.state(slug)? else {
            return Err(Error::Refused(GateRefusal::Card));
        };
        if let Some((missing, flags)) = missing(r, slug, gate)? {
            return Err(Error::Refused(GateRefusal::Order { missing, flags }));
        }
        if !gate.states().contains(&state) {
            return Err(Error::Refused(GateRefusal::State { gate, state }));
        }
        let gate1_pending = !board::is_date(r.field(slug, "gate1")?.as_deref());
        let out = Approved {
            recorded: match gate.field() {
                Some(f) => board::is_date(r.field(slug, f)?.as_deref()),
                None => false,
            },
            ..Approved::default()
        };
        let mut fields = Vec::new();
        if gate1_pending && matches!(gate, Gate::Arch | Gate::Epic) {
            fields.push(("gate1".to_owned(), today.to_owned()));
        }
        if let Some(f) = gate.field()
            && !out.recorded
            && gate != Gate::Gate2
        {
            fields.push((f.to_owned(), today.to_owned()));
        }
        if matches!(approval, Approval::Gate1 { epic: true })
            && r.field(slug, "kind")?.as_deref() != Some("epic")
        {
            let past = has(r.field(slug, "arch")?.as_deref())
                || has(r.field(slug, "gate2")?.as_deref())
                || !r.stages(slug)?.is_empty();
            if past {
                return Err(Error::Refused(GateRefusal::Epic));
            }
            fields.push(("kind".to_owned(), "epic".to_owned()));
        }
        let seen = prompt::render::seen(r, layout, slug)?;
        Ok::<_, Error>((gate1_pending, out, fields, seen))
    })?;
    if let Approval::Gate2(gate2) = approval {
        // Its issue, worktree and cards come first, each idempotent, and
        // write in their own transaction; what was shown follows.
        approve_gate2(
            db,
            layout,
            config,
            hosts,
            slug,
            gate2,
            now,
            gate1_pending,
            &mut out,
        )?;
        fields.clear();
    } else if matches!(approval, Approval::Arch { plan_stop: true }) {
        fields.push(("plan-stop".to_owned(), "yes".to_owned()));
    }
    let stop = matches!(gate, Gate::Arch | Gate::Epic);
    let answer_step = stop.then(|| check::Loop::load(layout, slug).approved());
    // The fields and what was shown in one transaction, the log lines
    // last: a refused line leaves the gate unapproved.
    db.write(|w| {
        if !fields.is_empty() {
            w.set_all(slug, &fields)?;
        }
        for e in &seen {
            w.record(slug, e, now)?;
        }
        for l in answer_step
            .iter()
            .filter(|_| !out.recorded)
            .flat_map(check::Step::events)
        {
            w.record(slug, &Entry::DesignCheck(l.clone()), now)?;
        }
        w.record(slug, &Entry::Approved(gate), now)?;
        Ok::<_, Error>(())
    })?;
    if let Some(answer_step) = &answer_step {
        answer_step.apply()?;
    }
    out.record = bodies(&seen);
    Ok(out)
}

/// The bodies of `entries`, space-separated.
fn bodies(entries: &[Entry]) -> String {
    let bodies: Vec<String> = entries.iter().map(ToString::to_string).collect();
    bodies.join(" ")
}

/// What a `change` answer did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// The gate that was answered.
    pub gate: Gate,
    /// The events this answer logged.
    pub logged: Vec<check::Logged>,
    /// The result files present in the run directory afterwards.
    pub results: Vec<PathBuf>,
    /// The checks whose result an earlier `change` answer had already logged.
    pub marked: Vec<check::Check>,
}

/// The refusals shared by `change` and `ready`: `Card`, `Order` (epic without
/// `kind: epic`), `State` (not open), `Answered` (`arch` holds a value).
fn stop_open(r: &Reader<'_>, slug: &str, gate: Gate) -> Result<(), Error> {
    let Some(state) = r.state(slug)? else {
        return Err(Error::Refused(GateRefusal::Card));
    };
    if let Some((missing, flags)) = missing(r, slug, gate)? {
        return Err(Error::Refused(GateRefusal::Order { missing, flags }));
    }
    if !gate.states().contains(&state) {
        return Err(Error::Refused(GateRefusal::State { gate, state }));
    }
    if let Some(arch) = r.field(slug, "arch")?.filter(|a| has(Some(a))) {
        return Err(Error::Refused(GateRefusal::Answered { gate, arch }));
    }
    Ok(())
}

/// Records a `change` answer at the arch or epic stop: refused `Card`,
/// `Order`, `State`, `Answered`. Else each check's design-check line is logged
/// in its own transaction, together with the mark on its result file. No
/// result file is removed. A marked result is logged no more.
///
/// # Errors
/// A refusal, or a board or file failure.
pub fn change(
    db: &mut Board,
    layout: &Layout,
    gate: Gate,
    slug: &str,
    answer: &str,
    now: &str,
) -> Result<Changed, Error> {
    db.read(|r| stop_open(r, slug, gate))?;
    let lp = check::Loop::load(layout, slug);
    let marked = lp.already_logged();
    let mut logged = Vec::new();
    for step in lp.changed(answer) {
        db.write(|w| {
            for l in step.events() {
                w.record(slug, &Entry::DesignCheck(l.clone()), now)?;
            }
            step.apply()?;
            Ok::<_, Error>(())
        })?;
        logged.extend_from_slice(step.events());
    }
    let results = check::Check::ALL
        .into_iter()
        .map(|c| layout.run(slug).path(Artifact::Check(c)))
        .filter(|p| p.is_file())
        .collect();
    Ok(Changed {
        gate,
        logged,
        results,
        marked,
    })
}

/// What a `ready` answer did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// The gate the run is before.
    pub gate: Gate,
    /// The result files removed.
    pub removed: usize,
    /// The loop's check run the checks now start.
    pub run: u32,
}

/// Advances the design-check loop and removes the stop's check result files
/// before the checks rerun: refused as `change` is. With a pass-back pending
/// it logs one round event per check with a result and keeps the findings the
/// `verdict` marks for the user. Otherwise the loop restarts and the verdict
/// is ignored.
///
/// # Errors
/// A refusal, or a board or file failure.
pub fn ready(
    db: &mut Board,
    layout: &Layout,
    gate: Gate,
    slug: &str,
    verdict: &check::Verdict,
    now: &str,
) -> Result<Ready, Error> {
    db.read(|r| stop_open(r, slug, gate))?;
    let config = Config::load(&layout.root).unwrap_or_default();
    let point = Point::AgentReady {
        asker: Asker::Architect,
        minors: None,
    };
    let skipped = db.read(|r| steps::skipped(&r.run(layout, slug), &config, point))?;
    if let Some(skipped) = skipped {
        return Err(Error::Refused(GateRefusal::Skipped(skipped)));
    }
    let (run, step) = check::Loop::load(layout, slug).ready(verdict);
    // The files change last, so their failure logs nothing.
    let removed = db.write(|w| {
        for l in step.events() {
            w.record(slug, &Entry::DesignCheck(l.clone()), now)?;
        }
        Ok::<_, Error>(step.apply()?)
    })?;
    Ok(Ready { gate, removed, run })
}

/// The stage a re-plan starts from: the lowest without a commit, or, when
/// every stage has one (asked at gate 4), the next free number.
fn replan_from(r: &Reader<'_>, slug: &str) -> rusqlite::Result<u32> {
    let stages = r.stages(slug)?;
    for card in &stages {
        if card.commit.is_none() {
            return Ok(card.n);
        }
    }
    Ok(stages.iter().map(|card| card.n + 1).max().unwrap_or(1))
}

/// The first stage of the newest re-plan started in `events`, oldest first.
/// `None` without a start. The caller picks the events.
pub(crate) fn last_replan_from(events: &[Event]) -> Option<u32> {
    events.iter().rev().find_map(|e| match e.typed() {
        Typed::Replan { from: Some(f) } => f.strip_prefix('s')?.parse().ok(),
        _ => None,
    })
}

/// Starts a re-plan: logs `replan from=s<n>` and snapshots plan.md as
/// plan.prev.md. Asked at gate 4, the run card moves back to inprogress.
/// The board changes are one transaction, the log line last: a refused
/// move clears no gate.
pub fn replan_start(db: &mut Board, layout: &Layout, slug: &str, now: &str) -> Result<u32, Error> {
    let dir = layout.run_dir(slug);
    let snapshot = dir.join("plan.prev.md.tmp");
    let run = layout.run(slug);
    let plan = run.path(Artifact::Plan);
    if plan.is_file() {
        std::fs::copy(plan, &snapshot).map_err(|e| at(&snapshot, e))?;
    }
    let started = db.write(|w| {
        let Some(st) = w.state(slug)? else {
            return Err(Error::Refused(GateRefusal::Card));
        };
        let from = replan_from(w, slug)?;
        // The run rejoins at gate 4, which is approved anew.
        let gates = [("gate4".to_owned(), String::new())];
        w.set_all(slug, &gates)?;
        if st != State::InProgress {
            w.move_card(slug, State::InProgress, now, &|_, _| false)
                .map_err(refused_move)?;
        }
        w.record(slug, &Entry::Replan { from }, now)?;
        Ok(from)
    });
    match started {
        Ok(from) => {
            if snapshot.is_file() {
                let prev = run.path(Artifact::PlanPrev);
                std::fs::rename(&snapshot, &prev).map_err(|e| at(&prev, e))?;
            }
            Ok(from)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&snapshot);
            Err(e)
        }
    }
}

/// The re-plan approved: the uncommitted stage cards from `from` on are
/// replaced by the new plan's, their `spec-delta … added` lines re-logged on
/// the run card so the IDs stay retired, and `replan=approved` logged. A table
/// that adds no stage retires them and returns `(from, 0)`. Refused when no
/// stage would remain.
pub fn replan_approve(
    db: &mut Board,
    layout: &Layout,
    slug: &str,
    stops: &[u32],
    now: &str,
) -> Result<(u32, usize), Error> {
    // Only a start logged after the last approval is pending; approving
    // again would recreate stages that have since progressed.
    let events = db.read(|r| r.events(slug, &[Name::Replan, Name::ReplanApproved]))?;
    let approved = events
        .iter()
        .rposition(|e| e.typed() == Typed::ReplanApproved(Grant::Approved));
    let pending = &events[approved.map_or(0, |i| i + 1)..];
    let from = last_replan_from(pending).ok_or(Error::Refused(GateRefusal::NoReplan))?;
    let run = layout.run(slug);
    let table = run
        .plan()
        .map_err(|_| Error::Refused(GateRefusal::NoPlan))?;
    check_order(&table).map_err(|order| {
        Error::Refused(GateRefusal::StageOrder {
            order,
            from: Some(from),
        })
    })?;
    let fresh: Vec<PlanStage> = table.iter().filter(|s| s.n >= from).cloned().collect();
    let mut all_stops = run.plan_stops();
    all_stops.extend_from_slice(stops);
    let over: Vec<(u32, Tier)> = all_stops.iter().map(|&n| (n, Tier::Own)).collect();
    let tiers = settle_tiers(&fresh, &over)?;
    let mut delete = Vec::new();
    let mut relog = Vec::new();
    let on_board = db.read(|r| r.stages(slug))?;
    let total = on_board.len();
    for card in on_board {
        let n = card.n;
        if n < from {
            continue;
        }
        // A stage committed after the first uncommitted one is work on the
        // branch: its card stays, and the new plan may not reuse its number.
        if card.commit.is_some() {
            if fresh.iter().any(|s| s.n == n) {
                return Err(Error::Refused(GateRefusal::Committed(n)));
            }
            continue;
        }
        for e in db.read(|r| r.events(&card.id, &[Name::SpecDelta]))? {
            if let Typed::SpecDelta {
                id: eid,
                change: Some(Change::Added),
                origin,
                ..
            } = e.typed()
            {
                let origin = origin.unwrap_or("impl");
                relog.push(Entry::SpecRetired {
                    id: eid.to_owned(),
                    origin: origin.to_owned(),
                });
            }
        }
        delete.push(card.id);
    }
    if total == delete.len() && fresh.is_empty() {
        return Err(Error::Refused(GateRefusal::NoStageLeft));
    }
    if table.is_empty() {
        return Err(Error::Refused(GateRefusal::NoStages));
    }
    relog.push(Entry::ReplanApproved(Grant::Approved));
    let branch = db.read(|r| r.field(slug, "branch"))?.unwrap_or_default();
    let cards = stage_cards(slug, &fresh, &all_stops, &tiers, &branch);
    db.write(|w| {
        for entry in &relog {
            w.record(slug, entry, now)?;
        }
        for id in &delete {
            w.remove(id)?;
        }
        Ok::<_, Error>(w.create_all(&cards, now)?)
    })?;
    Ok((from, cards.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::testing as board;

    /// GA-R-297 — The start of a re-plan is read from the newest start line
    /// that can be read.
    #[test]
    fn ut_last_replan_from_reads_the_newest_start() {
        let cases: [(&[&str], Option<u32>); 7] = [
            (&[], None),
            (&["replan=approved"], None),
            (&["replan from=s1"], Some(1)),
            (&["replan from=s1", "replan from=s2"], Some(2)),
            (&["replan from=s3", "replan from=s2"], Some(2)),
            (&["replan from=s1", "replan=approved"], Some(1)),
            (&["replan from=s1", "replan from=x"], Some(1)),
        ];
        for (lines, want) in cases {
            let events: Vec<Event> = lines.iter().map(|l| Event::parsed(l)).collect();
            assert_eq!(last_replan_from(&events), want, "{lines:?}");
        }
    }

    /// Pins that `run init` marks every kind of run to have its steps
    /// checked.
    #[test]
    fn ut_init_marks_the_run_checked() {
        let (_dir, mut db, layout) = setup();
        let t = tracker(|_| {});
        for (slug, request) in [("plain", false), ("req", true)] {
            let spec = Init {
                issue: None,
                request,
                start_blocked: false,
            };
            init(&mut db, &layout, &t, slug, spec, "2026-10-01T09:00").unwrap();
            let steps = db.read(|r| r.field(slug, "steps")).unwrap();
            assert_eq!(steps.as_deref(), Some("checked"), "{slug}");
        }
    }

    #[test]
    fn ut_plan_stage_table() {
        let plan = "# p\n\n## Shared\n| Stage | Title | Files | Blocked by |\n|---|---|---|---|\n| s0 | Land spec | docs/specs/a.md | — |\n| s1 | Add backoff | `a.rs`, b.rs | s0 |\n\n## Stage s0: Land spec\n| s9 | not | the | table |\n";
        let s = plan_stages(plan);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].files, ["a.rs", "b.rs"]);
        assert_eq!(s[1].blocked_by, ["s0"]);
        assert!(s[0].blocked_by.is_empty());
    }

    /// A risk word that names no risk is kept apart, not dropped.
    #[test]
    fn ut_plan_stage_keeps_unknown_risk_words() {
        let plan = "## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | t | a.rs | — | skipped | host-write, public-surface |\n";
        let s = plan_stages(plan);
        assert_eq!(s[0].risk, [Risk::PublicSurface]);
        assert_eq!(s[0].unknown_risk, ["host-write"]);
    }

    /// GA-R-293, GA-E-080 — the first stage whose number is not higher than the
    /// one above it is named, and gaps pass.
    #[test]
    fn ut_check_order_finds_the_first_wrong_stage() {
        let wrong = |stage, above| Err(Unordered { stage, above });
        for (numbers, want) in [
            (&[][..], Ok(())),
            (&[3], Ok(())),
            (&[0, 1, 2], Ok(())),
            (&[0, 2, 5], Ok(())),
            (&[2, 1], wrong(1, 2)),
            (&[0, 3, 1, 2], wrong(1, 3)),
            (&[0, 3, 2, 1], wrong(2, 3)),
            (&[1, 1], wrong(1, 1)),
        ] {
            let mut plan =
                "## Shared\n| Stage | Title | Files | Blocked by |\n|---|---|---|---|\n".to_owned();
            for n in numbers {
                let _ = std::fmt::Write::write_fmt(
                    &mut plan,
                    format_args!("| s{n} | t | a.rs | — |\n"),
                );
            }
            let stages = plan_stages(&plan);
            assert_eq!(stages.len(), numbers.len());
            assert_eq!(check_order(&stages), want, "{numbers:?}");
        }
    }

    #[test]
    fn ut_summary_stops() {
        let summary = "| Stage | What | Pins | Files | Stop |\n|---|---|---|---|---|\n| s0 | a | b | c | — |\n| s1 | a | b | c | yes — new variant |\n";
        assert_eq!(summary_stops(summary), [1]);
        assert_eq!(stop_arg(Some("s1, s3")), [1, 3]);
    }

    use crate::remote::fake::{FakeHost, FakeTracker, Issues};
    use crate::remote::{Blocker, IssueLinks, Milestone};

    fn setup() -> (tempfile::TempDir, Board, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_owned());
        (dir, Board::memory().unwrap(), layout)
    }

    fn tracker(setup: impl FnOnce(&mut Issues)) -> FakeTracker {
        let t = FakeTracker::default();
        setup(&mut t.0.borrow_mut());
        t
    }

    fn blocker(cite: &str, n: u64, open: bool) -> Blocker {
        Blocker {
            cite: cite.to_owned(),
            reference: ItemRef::Number(n),
            open,
        }
    }

    fn in_milestone(blocked_by: Vec<Blocker>, unreadable: u32) -> IssueLinks {
        IssueLinks {
            open: true,
            milestone: Some(Milestone {
                number: 4,
                title: "Retry".to_owned(),
                description: "The retry brief.".to_owned(),
                open: true,
            }),
            blocked_by,
            unreadable,
            ..IssueLinks::default()
        }
    }

    /// A tracker serving issue 11 in milestone 4 beside issues 10 and 12.
    fn slice_tracker(links: IssueLinks) -> FakeTracker {
        tracker(|s| {
            s.open = vec![(11, "Slice".to_owned())];
            s.bodies.insert(11, "Reconnect.".to_owned());
            s.issues_in.insert(4, vec![10, 11, 12]);
            s.links.insert(11, links);
        })
    }

    fn start(
        db: &mut Board,
        layout: &Layout,
        tracker: &FakeTracker,
        start_blocked: bool,
    ) -> Result<Option<SliceOrigin>, Error> {
        let issue = ItemRef::Number(11);
        let spec = Init {
            issue: Some(&issue),
            request: false,
            start_blocked,
        };
        init(db, layout, tracker, "r", spec, "2026-01-02T03:04")
    }

    /// A slice's epic field, epic and rank.
    fn placed(slice: Option<SliceOrigin>) -> Option<(&'static str, String, Option<u32>)> {
        slice.map(|s| (s.epic.key, s.epic.id.to_string(), s.rank))
    }

    fn blocked(r: Result<Option<SliceOrigin>, Error>) -> (Vec<String>, u32) {
        match r {
            Err(Error::Refused(GateRefusal::Blocked {
                blockers,
                unreadable,
                ..
            })) => (blockers, unreadable),
            other => panic!("not refused as blocked: {other:?}"),
        }
    }

    /// RU-R-017, RU-R-018, RU-E-004 — an issue in a milestone is a slice of
    /// it at its rank, and the milestone's description is its only epic
    /// context.
    #[test]
    fn ut_gate_slice_in_a_milestone() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(Vec::new(), 0));
        let got = start(&mut db, &layout, &t, false).unwrap();
        assert_eq!(placed(got), Some(("milestone", "4".to_owned(), Some(2))));
        let f = |k| board::field(&db, "r", k).unwrap();
        assert_eq!(f("kind").as_deref(), Some("slice"));
        assert_eq!(f("milestone").as_deref(), Some("4"));
        assert_eq!(f("slice").as_deref(), Some("2"));
        assert_eq!(f("epic"), None);
        let dir = layout.run_dir("r");
        assert_eq!(
            std::fs::read_to_string(dir.join("epic.md")).unwrap(),
            "The retry brief."
        );
        assert!(!dir.join("slice-line.md").exists());
    }

    /// RU-R-017 — an issue its milestone does not list ranks after the
    /// last.
    #[test]
    fn ut_gate_slice_absent_from_its_milestone_ranks_last() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(Vec::new(), 0));
        t.0.borrow_mut().issues_in.insert(4, vec![10, 12]);
        let got = start(&mut db, &layout, &t, false).unwrap();
        assert_eq!(placed(got), Some(("milestone", "4".to_owned(), Some(3))));
    }

    /// RU-R-032 — a blocked slice refuses, naming each open blocker and
    /// not the closed ones, and creates no card.
    #[test]
    fn ut_gate_blocked_slice_refuses_and_names_blockers() {
        let (_d, mut db, layout) = setup();
        let blockers = vec![
            blocker("#3", 3, true),
            blocker("#4", 4, false),
            blocker("o/r#5", 5, true),
        ];
        let t = slice_tracker(in_milestone(blockers, 0));
        let (names, unreadable) = blocked(start(&mut db, &layout, &t, false));
        assert_eq!(names, ["#3", "o/r#5"]);
        assert_eq!(unreadable, 0);
        assert_eq!(board::state(&db, "r").unwrap(), None);
        assert!(!layout.run_dir("r").exists());
    }

    /// RU-E-009 — a blocker GitHub counts but does not show is open.
    #[test]
    fn ut_gate_unreadable_blocker_counts_as_open() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(vec![blocker("#4", 4, false)], 2));
        let (names, unreadable) = blocked(start(&mut db, &layout, &t, false));
        assert!(names.is_empty());
        assert_eq!(unreadable, 2);
    }

    /// RU-R-033, RU-R-034 — with the flag a blocked slice starts and its
    /// card logs the blockers.
    #[test]
    fn ut_gate_blocked_slice_starts_with_the_flag() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(vec![blocker("#3", 3, true)], 1));
        start(&mut db, &layout, &t, true).unwrap();
        let events = board::events(&db, "r", &[Name::BlockedStart]).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text.as_deref(), Some("#3 +1 unreadable"));
        assert_eq!(
            events[0].typed(),
            Typed::BlockedStart {
                blockers: "#3 +1 unreadable"
            }
        );
    }

    /// RU-R-034 — the flag on a slice with no open blocker logs nothing.
    #[test]
    fn ut_gate_flag_without_open_blockers_logs_nothing() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(vec![blocker("#4", 4, false)], 0));
        start(&mut db, &layout, &t, true).unwrap();
        let events = board::events(&db, "r", &[Name::BlockedStart]).unwrap();
        assert!(events.is_empty());
    }

    /// RU-R-034 — a long blocker list is cut to fit the card's log line.
    #[test]
    fn ut_gate_long_blocker_list_fits_the_log_line() {
        let (_d, mut db, layout) = setup();
        let many: Vec<Blocker> = (0..30)
            .map(|n| blocker(&format!("owner/repo#{}", 1000 + n), 1000 + n, true))
            .collect();
        let t = slice_tracker(in_milestone(many, 3));
        start(&mut db, &layout, &t, true).unwrap();
        let events = board::events(&db, "r", &[Name::BlockedStart]).unwrap();
        let text = events[0].text.as_deref().unwrap();
        assert!(text.chars().count() <= 100, "{text}");
        assert!(text.starts_with("owner/repo#1000, "), "{text}");
        assert!(text.contains(" more"), "{text}");
        assert!(text.ends_with(" +3 unreadable"), "{text}");
    }

    /// RU-E-007 — an issue with the old marker and no milestone runs
    /// plain.
    #[test]
    fn ut_gate_marker_without_milestone_runs_plain() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(IssueLinks::default());
        t.0.borrow_mut().bodies.insert(
            11,
            "**Part of epic** #70 · **Slice** 1 of 3 · **Depends on** none".to_owned(),
        );
        let got = start(&mut db, &layout, &t, false).unwrap();
        assert_eq!(got, None);
        assert_eq!(board::field(&db, "r", "kind").unwrap(), None);
        assert!(!t.calls().iter().any(|c| c == "view 70"));
    }

    /// A tracker without milestones keeps reading the marker.
    #[test]
    fn ut_gate_prose_path_reads_the_marker() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(IssueLinks::default());
        {
            let mut s = t.0.borrow_mut();
            s.no_milestones = true;
            s.open.push((70, "Epic".to_owned()));
            s.bodies.insert(
                11,
                "**Part of epic** #70 · **Slice** 1 of 3 · **Depends on** none".to_owned(),
            );
            s.bodies
                .insert(70, "## Spec (rev 1)\n\nthe epic".to_owned());
        }
        let got = start(&mut db, &layout, &t, false).unwrap();
        assert_eq!(placed(got), Some(("epic", "70".to_owned(), None)));
        assert_eq!(
            board::field(&db, "r", "epic").unwrap().as_deref(),
            Some("70")
        );
        let dir = layout.run_dir("r");
        assert!(dir.join("slice-line.md").exists());
        assert!(
            std::fs::read_to_string(dir.join("epic.md"))
                .unwrap()
                .starts_with("## Spec (rev 1)")
        );
        assert!(!t.calls().iter().any(|c| c.starts_with("links")));
    }

    /// RU-E-003 — a request run reads no links and is no slice.
    #[test]
    fn ut_gate_request_reads_no_links() {
        let (_d, mut db, layout) = setup();
        let t = slice_tracker(in_milestone(vec![blocker("#3", 3, true)], 0));
        let issue = ItemRef::Number(11);
        let spec = Init {
            issue: Some(&issue),
            request: true,
            start_blocked: false,
        };
        let got = init(&mut db, &layout, &t, "r", spec, "2026-01-02T03:04").unwrap();
        assert_eq!(got, None);
        assert!(!t.calls().iter().any(|c| c.starts_with("links")));
        assert_eq!(
            board::field(&db, "r", "kind").unwrap().as_deref(),
            Some("request")
        );
    }

    const PLAN: &str = "## Shared\n| Stage | Title | Files | Blocked by |\n|---|---|---|---|\n| s0 | Land spec | a.md | — |\n| s1 | Add backoff | a.rs | s0 |\n";

    fn git_in(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A git repository whose run `r` waits for gate 2, with `plan` as its
    /// plan.md, on a fake host and tracker.
    fn gate2_setup(plan: &str) -> (tempfile::TempDir, Board, Layout, FakeTracker, Hosts) {
        let (dir, mut db, layout) = setup();
        git_in(dir.path(), &["init", "-q", "-b", "main"]);
        git_in(dir.path(), &["commit", "-q", "--allow-empty", "-m", "init"]);
        let run = layout.run_dir("r");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("plan.md"), plan).unwrap();
        std::fs::write(
            run.join("issue.md"),
            "# Retry clients\n\n## Goal\nReconnect.\n",
        )
        .unwrap();
        let fields = [("arch".to_owned(), "2026-01-01".to_owned())];
        board::create(&mut db, "r", State::Open, &fields, "2026-01-02T03:04").unwrap();
        let t = FakeTracker::default();
        let hosts = Hosts {
            code: Box::new(FakeHost::default()),
            tracker: Box::new(t.clone()),
        };
        (dir, db, layout, t, hosts)
    }

    fn gate2(
        db: &mut Board,
        layout: &Layout,
        config: &Config,
        hosts: &Hosts,
        gate2: Gate2,
    ) -> Result<Approved, Error> {
        let approval = Approval::Gate2(gate2);
        let now = "2026-01-02T03:04";
        approve(db, layout, config, hosts, "r", &approval, now)
    }

    fn filed(tracker: &FakeTracker) -> usize {
        let calls = tracker.calls();
        calls.iter().filter(|c| c.starts_with("create ")).count()
    }

    /// Gate 2 files the issue before the worktree, and writes no card without one.
    #[test]
    fn ut_gate2_files_the_issue_before_it_writes_the_cards() {
        let (_d, mut db, layout, t, hosts) = gate2_setup(PLAN);
        let mut broken = Config::default();
        "no-such-branch".clone_into(&mut broken.main_branch);
        let got = gate2(&mut db, &layout, &broken, &hosts, Gate2::default());
        assert!(
            matches!(got, Err(Error::Refused(GateRefusal::Worktree(_)))),
            "{got:?}"
        );
        assert_eq!(filed(&t), 1, "the issue comes first");
        assert!(board::stages(&db, "r").unwrap().is_empty());
        assert_eq!(board::field(&db, "r", "branch").unwrap(), None);

        let got = gate2(
            &mut db,
            &layout,
            &Config::default(),
            &hosts,
            Gate2::default(),
        )
        .unwrap();
        assert_eq!(got.stages, Some(2));
        assert!(layout.worktree("r").is_dir());
        assert_eq!(
            board::field(&db, "r", "branch").unwrap().as_deref(),
            Some("feat/r")
        );
    }

    /// A gate 2 rerun files no second issue and creates only the missing cards.
    #[test]
    fn ut_gate2_rerun_writes_only_what_is_missing() {
        let (_d, mut db, layout, t, hosts) = gate2_setup(PLAN);
        let config = Config::default();
        gate2(&mut db, &layout, &config, &hosts, Gate2::default()).unwrap();
        board::set(&mut db, "r.s1", "title", "Kept").unwrap();
        let more = format!("{PLAN}| s2 | Add jitter | b.rs | s1 |\n");
        std::fs::write(layout.run_dir("r").join("plan.md"), more).unwrap();
        let got = gate2(&mut db, &layout, &config, &hosts, Gate2::default()).unwrap();
        assert!(got.recorded);
        assert_eq!(got.stages, Some(3));
        assert_eq!(filed(&t), 1);
        let title = |id| board::field(&db, id, "title").unwrap();
        assert_eq!(title("r.s1").as_deref(), Some("Kept"));
        assert_eq!(title("r.s2").as_deref(), Some("Add jitter"));
    }

    /// GA-R-071, GA-R-291 — a refused plan, tier or issue leaves tracker and board
    /// untouched.
    #[test]
    fn ut_gate2_refusal_calls_no_host() {
        let risky = "## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | t | a.rs | — | skipped | public-surface |\n";
        let unordered = "## Shared\n| Stage | Title | Files | Blocked by |\n|---|---|---|---|\n| s2 | t | a.rs | — |\n| s1 | u | b.rs | — |\n";
        for (plan, reason) in [
            ("no table", "no-stages"),
            (risky, "tier"),
            (unordered, "stage-order"),
        ] {
            let (_d, mut db, layout, t, hosts) = gate2_setup(plan);
            let got = gate2(
                &mut db,
                &layout,
                &Config::default(),
                &hosts,
                Gate2::default(),
            );
            assert!(
                matches!(&got, Err(Error::Refused(r)) if r.as_str() == reason),
                "{got:?}"
            );
            assert!(t.calls().is_empty());
            assert!(board::stages(&db, "r").unwrap().is_empty());
            assert!(!layout.worktree("r").exists());
        }
        let (_d, mut db, layout, t, hosts) = gate2_setup(PLAN);
        let over = Gate2 {
            issue: Some("seven".to_owned()),
            ..Gate2::default()
        };
        let got = gate2(&mut db, &layout, &Config::default(), &hosts, over);
        assert!(
            matches!(got, Err(Error::Refused(GateRefusal::Usage))),
            "{got:?}"
        );
        assert!(t.calls().is_empty());
    }

    /// Each approval names its own gate.
    /// Pins that a gate 2 approval and a re-plan approval of a run without a
    /// plan.md are refused as `no-plan`.
    #[test]
    fn ut_an_approval_without_a_plan_is_refused() {
        let (_d, mut db, layout, t, hosts) = gate2_setup(PLAN);
        std::fs::remove_file(layout.run_dir("r").join("plan.md")).unwrap();
        let config = Config::default();
        let got = gate2(&mut db, &layout, &config, &hosts, Gate2::default());
        assert!(
            matches!(got, Err(Error::Refused(GateRefusal::NoPlan))),
            "{got:?}"
        );
        assert!(t.calls().is_empty());
        board::record(&mut db, "r", &Entry::Replan { from: 1 }, "2026-01-02T03:04").unwrap();
        let got = replan_approve(&mut db, &layout, "r", &[], "2026-01-02T03:04");
        assert!(
            matches!(got, Err(Error::Refused(GateRefusal::NoPlan))),
            "{got:?}"
        );
    }

    /// Pins that a gate 2 approval whose card refuses the move writes no
    /// gate field and no stage card.
    #[test]
    fn ut_gate2_refused_move_writes_nothing() {
        let (_d, mut db, layout, _t, hosts) = gate2_setup(PLAN);
        board::create(&mut db, "q", State::Done, &[], "t").unwrap();
        std::fs::rename(layout.run_dir("r"), layout.run_dir("q")).unwrap();
        let now = "2026-01-02T03:04";
        let got = approve_gate2(
            &mut db,
            &layout,
            &Config::default(),
            &hosts,
            "q",
            &Gate2::default(),
            now,
            false,
            &mut Approved::default(),
        );
        assert!(
            matches!(got, Err(Error::Refused(GateRefusal::Move))),
            "{got:?}"
        );
        for key in ["branch", "gate2"] {
            assert_eq!(board::field(&db, "q", key).unwrap(), None);
        }
        assert!(board::stages(&db, "q").unwrap().is_empty());
    }

    #[test]
    fn ut_an_approval_names_its_gate() {
        let cases = [
            (Approval::Gate1 { epic: true }, Gate::Gate1),
            (Approval::Arch { plan_stop: true }, Gate::Arch),
            (Approval::Epic, Gate::Epic),
            (Approval::Gate2(Gate2::default()), Gate::Gate2),
            (Approval::Stage, Gate::Stage),
            (Approval::Replan, Gate::Replan),
            (Approval::Gate4, Gate::Gate4),
        ];
        for (approval, gate) in cases {
            assert_eq!(approval.gate(), gate);
        }
    }

    /// GA-E-005 — `--live-repo` takes exactly `<owner>/<name>` of plain characters.
    #[test]
    fn ut_live_repo_must_be_owner_slash_name() {
        assert_eq!(parse_live_repo("o/r"), Ok("o/r".to_owned()));
        assert_eq!(parse_live_repo("a-b_c.d/e.f"), Ok("a-b_c.d/e.f".to_owned()));
        for bad in [
            "o", "o/r/x", "/r", "o/", "o/..", "./r", "o/r;x", "o/r x", "",
        ] {
            let e = parse_live_repo(bad).unwrap_err();
            assert!(e.contains("<owner>/<name>"), "{bad}: {e}");
        }
    }

    /// BO-R-029 — a re-plan or a gate 2 approval whose `moved=` or `replan`
    /// line is rejected fails as a board write, not as a refused gate.
    #[test]
    fn ut_rejected_line_is_no_missing_card() {
        let late = "2026-10-05T09:00".repeat(12);
        for state in [State::InProgress, State::InReview] {
            let (_dir, mut db, layout) = setup();
            db.write(|w| w.create("demo", state, &[], "t")).unwrap();
            let e = replan_start(&mut db, &layout, "demo", &late).unwrap_err();
            assert!(matches!(e, Error::Board(_)), "{e}");
            assert!(e.to_string().contains("reason=length"), "{e}");
        }
        let (_dir, mut db, layout, _, hosts) = gate2_setup(PLAN);
        let approval = Approval::Gate2(Gate2::default());
        let config = Config::default();
        let e = approve(&mut db, &layout, &config, &hosts, "r", &approval, &late).unwrap_err();
        assert!(matches!(e, Error::Board(_)), "{e}");
        assert!(e.to_string().contains("event=moved"), "{e}");
    }
}
