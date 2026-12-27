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
use crate::card::entry::Entry;
use std::path::{Path, PathBuf};

use crate::card::board::{self, NewCard, State};
use crate::card::typed::{Change, Grant, Name, Typed};
use crate::config::Config;
use crate::git;
use crate::issue::request::{self, Part};
use crate::pr::publish::{self, Target};
use crate::project::Layout;
use crate::prompt;
use crate::refusal::Refusal;
use crate::remote::{self, Hosts, IssueTracker, Item, ItemRef, Milestones};
use crate::run::check;
use crate::run::tier::{self, Risk, Tier, TierRefused};
use crate::store::{Board, Reader};

/// Why `run init`, `gate approve` or `stage replan` refused.
#[derive(Debug)]
pub enum GateRefusal {
    /// The run already has a card or stage cards.
    Exists,
    /// No such run or stage card.
    Card,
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
    /// The parent card cannot move to inprogress.
    Move,
    /// No replan was started since the last approval.
    NoReplan,
    /// A gate approved before the one it follows: the missing gate and
    /// the flags its approval takes.
    Order {
        missing: &'static str,
        flags: &'static str,
    },
    /// A gate approved while the parent card is in a state it is not
    /// approved in.
    State { gate: Gate, state: State },
    /// `gate1 --epic` on a run past gate 1.
    Epic,
    /// `gate change` on a run whose `arch` field already holds a value.
    Answered { gate: Gate, arch: String },
    /// gate2's `--branch` differs from the branch the card records.
    Branch(String),
    /// The new plan redefines a stage already committed.
    Committed(u32),
    /// A skipped tier on a stage that carries a risk.
    Tier { stage: u32, risk: Risk },
    /// A plan risk word that names no risk.
    RiskWord { stage: u32, word: String },
    /// A slice run on an issue with open blockers, before the user approved.
    Blocked {
        issue: String,
        /// The open blockers' cites; none when only hidden ones are open.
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
            GateRefusal::Tier { .. } | GateRefusal::RiskWord { .. } => "tier",
            GateRefusal::Blocked { .. } => "blocked",
        }
    }

    /// The `<verb>=refused` line of run `slug`.
    #[must_use]
    pub fn refusal(&self, verb: &'static str, slug: &str) -> Refusal {
        let r = Refusal::new(verb, self.as_str());
        match self {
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
                "the parent card cannot move to inprogress; see `ferrule board show {slug}`"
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
                    "{} is approved only while the parent card is {}; see `ferrule run status {slug}`",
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

#[derive(Debug)]
pub enum Error {
    /// The status-line refusal.
    Refused(GateRefusal),
    Remote(remote::Error),
    Publish(publish::Error),
    Board(board::BatchError),
    Io(std::io::Error),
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

fn write_lines(path: &Path, lines: &[String]) -> std::io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    std::fs::write(path, format!("{}\n", lines.join("\n")))
}

/// The comments of an issue, as `issue request --comments` prints them.
fn comments(item: &Item) -> String {
    let text = item.text();
    let after = text.split_once(" comment(s) ---\n").map_or("", |(_, r)| r);
    after.strip_prefix('\n').unwrap_or(after).to_owned()
}

/// What `run init` starts a run on.
#[derive(Debug, Clone, Copy)]
pub struct Init<'a> {
    pub issue: Option<&'a ItemRef>,
    /// A `/fe-request` run: no slice is detected.
    pub request: bool,
    /// The user approved starting a slice with open blockers.
    pub start_blocked: bool,
}

/// What the issue of a new run is a slice of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SliceOf {
    /// The epic a `**Part of epic**` line names, on a tracker without milestones.
    Epic(String),
    /// A milestone, and the issue's place in it.
    Milestone { number: u64, rank: u32 },
}

/// The longest blocker text a `blocked-start` line carries, in chars.
const BLOCKER_TEXT: usize = 100;

/// The open blockers as the card logs them: the cites joined by `, `, then
/// the unreadable count; cites are dropped from the end, a `+<j> more`
/// standing for them, until the text fits.
fn blocker_text(cites: &[&str], unreadable: u32) -> String {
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

/// An issue's place in its milestone, read from the host.
struct InMilestone {
    number: u64,
    rank: u32,
    description: String,
    /// The `blocked-start` line of an approved start with open blockers.
    log: Vec<Entry>,
}

/// The milestone `n` is in, `None` when it is in none. Open blockers refuse
/// the start unless `start_blocked`.
fn milestone_slice(
    ms: &dyn Milestones,
    n: &ItemRef,
    start_blocked: bool,
) -> Result<Option<InMilestone>, Error> {
    let links = ms.links(n)?;
    let Some(m) = links.milestone else {
        return Ok(None);
    };
    let issues = ms.issues_in(m.number)?;
    let at = issues.iter().position(|i| Some(*i) == n.number());
    let open: Vec<&str> = links
        .blocked_by
        .iter()
        .filter(|b| b.open)
        .map(|b| b.cite.as_str())
        .collect();
    let mut log = Vec::new();
    if !open.is_empty() || links.unreadable > 0 {
        if !start_blocked {
            return Err(Error::Refused(GateRefusal::Blocked {
                issue: n.to_string(),
                blockers: open.iter().map(|c| (*c).to_owned()).collect(),
                unreadable: links.unreadable,
            }));
        }
        log.push(Entry::BlockedStart {
            blockers: blocker_text(&open, links.unreadable),
        });
    }
    Ok(Some(InMilestone {
        number: m.number,
        rank: u32::try_from(at.unwrap_or(issues.len()) + 1).unwrap_or(u32::MAX),
        description: m.description,
        log,
    }))
}

/// Creates the parent card and the run's directory. With an issue the user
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
) -> Result<Option<SliceOf>, Error> {
    let Init {
        issue,
        request,
        start_blocked,
    } = spec;
    let conn = db.conn_mut();
    if board::state(conn, slug)?.is_some() || !board::stages(conn, slug)?.is_empty() {
        return Err(Error::Refused(GateRefusal::Exists));
    }
    let item = issue.map(|n| tracker.view(n)).transpose()?;
    let mut fields = Vec::new();
    let mut log = Vec::new();
    let mut slice = None;
    let mut description = None;
    let mut epic_item = None;
    if request {
        fields.push(("kind".to_owned(), "request".to_owned()));
    }
    if let Some(n) = issue {
        fields.push(("named-issue".to_owned(), n.to_string()));
    }
    match (tracker.milestones(), issue) {
        (Some(ms), Some(n)) if !request => {
            if let Some(f) = milestone_slice(ms, n, start_blocked)? {
                fields.push(("kind".to_owned(), "slice".to_owned()));
                fields.push(("milestone".to_owned(), f.number.to_string()));
                fields.push(("slice".to_owned(), f.rank.to_string()));
                log.extend(f.log);
                slice = Some(SliceOf::Milestone {
                    number: f.number,
                    rank: f.rank,
                });
                description = Some(f.description);
            }
        }
        (None, Some(_)) if !request => {
            let epic = item
                .as_ref()
                .and_then(|i| request::part(&i.body, Part::Epic).into_iter().next());
            epic_item = epic
                .as_deref()
                .map(|e| ItemRef::parse(e).and_then(|e| tracker.view(&e)))
                .transpose()?;
            if let Some(e) = epic {
                fields.push(("kind".to_owned(), "slice".to_owned()));
                fields.push(("epic".to_owned(), e.clone()));
                slice = Some(SliceOf::Epic(e));
            }
        }
        _ => {}
    }
    board::create_all(
        conn,
        &[NewCard {
            id: slug.to_owned(),
            state: State::Open,
            fields,
            log,
        }],
        now,
    )
    .map_err(Error::Board)?;
    let dir = layout.run_dir(slug);
    std::fs::create_dir_all(&dir)?;
    let run = layout.run(slug);
    if let Some(item) = &item {
        write_lines(
            &run.path(Artifact::Request),
            &request::part(&item.body, Part::Request),
        )?;
        write_lines(
            &run.path(Artifact::IssueSpec),
            &request::part(&item.body, Part::Spec),
        )?;
        if let Some(e) = &epic_item {
            write_lines(
                &run.path(Artifact::SliceLine),
                &request::part(&item.body, Part::SliceLine),
            )?;
            let mut text = request::part(&e.body, Part::Spec).join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&comments(e));
            if !text.is_empty() {
                run.write(Artifact::Epic, &text)?;
            }
        }
    }
    if let Some(d) = description.filter(|d| !d.is_empty()) {
        run.write(Artifact::Epic, &d)?;
    }
    Ok(slice)
}

/// A gate the user approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Gate1,
    Arch,
    Epic,
    Gate2,
    /// A stage stop: only what was shown is recorded.
    Stage,
    /// A re-plan stop: only what was shown is recorded.
    Replan,
    Gate4,
}

impl Gate {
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

    /// The parent card field the approval dates; `None` for the stops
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

    /// The parent card states the gate is approved in.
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
    pub n: u32,
    pub title: String,
    pub files: Vec<String>,
    pub blocked_by: Vec<String>,
    /// The tier the plan proposes; `None` reads as own.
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
        epic: bool,
    },
    /// `plan_stop`: gate 2 stops for the user instead of passing as a notice.
    Arch {
        plan_stop: bool,
    },
    Epic,
    Gate2(Gate2),
    Stage,
    Replan,
    Gate4,
}

/// What gate 2 takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gate2 {
    /// As typed: read after the plan checks, so refusals keep their order.
    pub issue: Option<String>,
    pub branch: Option<String>,
    /// Stages that stop, beyond those plan.summary.md marks.
    pub stops: Vec<u32>,
    pub tiers: Vec<(u32, Tier)>,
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
    pub issue: Option<ItemRef>,
    pub worktree: Option<String>,
    pub stages: Option<usize>,
    /// The gate was approved already: its date is kept.
    pub recorded: bool,
}

/// Gate 2's work, in order: the issue filed or rewritten and the worktree
/// and branch (both idempotent), then one board transaction: the dates,
/// branch, the parent moved, the stage cards created. A refused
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
    let mut run = publish::Run {
        db,
        layout,
        config,
        slug,
        now,
        hosts,
    };
    out.issue = Some(run.file(Target::Run, reuse)?.0);
    let wt = db.read(|r| r.worktree(layout, slug, slug))?;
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
        .filter(|s| !existing.iter().any(|(n, _, _)| *n == s.n))
        .collect();
    let cards = stage_cards(slug, &fresh, &stops, &tiers, &branch);
    let moved = db.write(|w| {
        w.set_all(slug, &fields)
            .map_err(|e| board::BatchError::Card(slug.to_owned(), e))?;
        w.move_card(slug, State::InProgress, now, &|_, _| false)
            .map_err(|e| board::BatchError::Move(slug.to_owned(), e))?;
        w.create_all(&cards, now)
    });
    match moved {
        Ok(()) => {}
        Err(board::BatchError::Move(_, board::MoveError::Sql(e))) => return Err(Error::Sql(e)),
        Err(e @ board::BatchError::Move(_, board::MoveError::Log(_))) => {
            return Err(Error::Board(e));
        }
        Err(board::BatchError::Move(..)) => return Err(Error::Refused(GateRefusal::Move)),
        Err(e) => return Err(Error::Board(e)),
    }
    out.stages = Some(db.read(|r| r.stages(slug))?.len());
    Ok(())
}

/// Records `approval`: its date, what was shown, and
/// at gate 2 the issue, the worktree, the parent's move and the stage
/// cards. Refused before anything is written when a gate it follows is
/// not approved or the parent card is in a state the gate is not approved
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
    let checks = if stop && !out.recorded {
        check::pending(layout, slug, check::Answer::Approve)
    } else {
        Vec::new()
    };
    // The fields and what was shown in one transaction, the log lines
    // last: a refused line leaves the gate unapproved.
    db.write(|w| {
        if !fields.is_empty() {
            w.set_all(slug, &fields).map_err(|e| match e {
                board::CardError::Sql(e) => Error::Sql(e),
                e => Error::Board(board::BatchError::Card(slug.to_owned(), e)),
            })?;
        }
        for e in &seen {
            w.record(slug, e, now).map_err(|e| match e {
                board::LogError::Sql(e) => Error::Sql(e),
                e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
            })?;
        }
        for l in &checks {
            w.record(slug, &Entry::DesignCheck(l.clone()), now)
                .map_err(|e| match e {
                    board::LogError::Sql(e) => Error::Sql(e),
                    e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
                })?;
        }
        w.record(slug, &Entry::Approved(gate), now)
            .map_err(|e| match e {
                board::LogError::Sql(e) => Error::Sql(e),
                e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
            })?;
        Ok::<_, Error>(())
    })?;
    if stop {
        check::clear(layout, slug)?;
        check::Loop::remove(layout, slug)?;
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
/// `Order`, `State`, `Answered`; else the design-check lines in one
/// `db.write`. No result file is removed: each result logged is marked so a
/// later answer logs it no more.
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
    let marked: Vec<check::Check> = check::Check::ALL
        .into_iter()
        .filter(|&c| check::is_marked(layout, slug, c))
        .collect();
    let logged = check::pending(layout, slug, check::Answer::Change(answer));
    db.write(|w| {
        for l in &logged {
            w.record(slug, &Entry::DesignCheck(l.clone()), now)
                .map_err(|e| match e {
                    board::LogError::Sql(e) => Error::Sql(e),
                    e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
                })?;
        }
        Ok::<_, Error>(())
    })?;
    for l in &logged {
        check::mark(layout, slug, l.check)?;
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
    pub gate: Gate,
    /// The result files removed.
    pub removed: usize,
    /// The loop's check run the checks now start.
    pub run: u32,
}

/// Advances the design-check loop and removes the stop's check result files
/// before the checks rerun: refused as `change` is. With a pass-back pending
/// it logs one round event per check with a result and keeps the findings the
/// `verdict` marks for the user; otherwise the loop restarts and the verdict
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
    let mut lp = check::Loop::load(layout, slug);
    if lp.passed_back == Some(lp.run) {
        let mut logged = Vec::new();
        for (i, check) in check::Check::ALL.into_iter().enumerate() {
            if let Some(n) = lp.results[i] {
                let fixed = verdict.fixed_count(check, n);
                lp.fixed[i] += fixed;
                logged.push(check::Logged {
                    check,
                    findings: n,
                    changed: 0,
                    fixed,
                    round: Some(lp.run),
                });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for &(check, id) in &verdict.needs_user {
            if !seen.insert((check.letter(), id)) {
                continue;
            }
            let text = lp.passed(check).nth(id.wrapping_sub(1)).map(str::to_owned);
            if let Some(text) = text {
                lp.needs_user.push(check::Marked { check, text });
            }
        }
        db.write(|w| {
            for l in &logged {
                w.record(slug, &Entry::DesignCheck(l.clone()), now)
                    .map_err(|e| match e {
                        board::LogError::Sql(e) => Error::Sql(e),
                        e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
                    })?;
            }
            Ok::<_, Error>(())
        })?;
        lp.run += 1;
        lp.passed_back = None;
        lp.results = [None, None];
        lp.passed.clear();
    } else {
        lp = check::Loop::fresh();
    }
    let removed = check::clear(layout, slug)?;
    lp.save(layout, slug)?;
    Ok(Ready {
        gate,
        removed,
        run: lp.run,
    })
}

/// The stage a re-plan starts from: the lowest without a commit, or, when
/// every stage has one (asked at gate 4), the next free number.
fn replan_from(r: &Reader<'_>, slug: &str) -> rusqlite::Result<u32> {
    let stages = r.stages(slug)?;
    for (n, id, _) in &stages {
        if r.last_value(id, Name::Commit)?.is_none() {
            return Ok(*n);
        }
    }
    Ok(stages.iter().map(|(n, _, _)| n + 1).max().unwrap_or(1))
}

/// Starts a re-plan: logs `replan from=s<n>` and snapshots plan.md as
/// plan.prev.md. Asked at gate 4, the parent moves back to inprogress.
/// The board changes are one transaction, the log line last: a refused
/// move clears no gate.
pub fn replan_start(db: &mut Board, layout: &Layout, slug: &str, now: &str) -> Result<u32, Error> {
    let dir = layout.run_dir(slug);
    let snapshot = dir.join("plan.prev.md.tmp");
    let run = layout.run(slug);
    let plan = run.path(Artifact::Plan);
    if plan.is_file() {
        std::fs::copy(plan, &snapshot)?;
    }
    let started = db.write(|w| {
        let Some(st) = w.state(slug)? else {
            return Err(Error::Refused(GateRefusal::Card));
        };
        let from = replan_from(w, slug)?;
        // The run rejoins at gate 4, which is approved anew.
        let gates = [("gate4".to_owned(), String::new())];
        w.set_all(slug, &gates).map_err(|e| match e {
            board::CardError::Sql(e) => Error::Sql(e),
            _ => Error::Refused(GateRefusal::Card),
        })?;
        if st != State::InProgress {
            w.move_card(slug, State::InProgress, now, &|_, _| false)
                .map_err(|e| match e {
                    board::MoveError::Sql(e) => Error::Sql(e),
                    e @ board::MoveError::Log(_) => {
                        Error::Board(board::BatchError::Move(slug.to_owned(), e))
                    }
                    _ => Error::Refused(GateRefusal::Move),
                })?;
        }
        w.record(slug, &Entry::Replan { from }, now)
            .map_err(|e| match e {
                board::LogError::Sql(e) => Error::Sql(e),
                e => Error::Board(board::BatchError::Log(slug.to_owned(), e)),
            })?;
        Ok(from)
    });
    match started {
        Ok(from) => {
            if snapshot.is_file() {
                std::fs::rename(&snapshot, run.path(Artifact::PlanPrev))?;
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
/// the parent so the IDs stay retired, and `replan=approved` logged. A table
/// that adds no stage retires them and returns `(from, 0)`; refused when no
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
    let from: u32 = db
        .read(|r| r.events(slug, &[Name::Replan, Name::ReplanApproved]))?
        .iter()
        .rev()
        .map(board::Event::typed)
        .take_while(|k| *k != Typed::ReplanApproved(Grant::Approved))
        .find_map(|k| match k {
            Typed::Replan { from: Some(f) } => f.strip_prefix('s')?.parse().ok(),
            _ => None,
        })
        .ok_or(Error::Refused(GateRefusal::NoReplan))?;
    let run = layout.run(slug);
    let table = run
        .plan()
        .map_err(|_| Error::Refused(GateRefusal::NoPlan))?;
    let fresh: Vec<PlanStage> = table.iter().filter(|s| s.n >= from).cloned().collect();
    let mut all_stops = run.plan_stops();
    all_stops.extend_from_slice(stops);
    let over: Vec<(u32, Tier)> = all_stops.iter().map(|&n| (n, Tier::Own)).collect();
    let tiers = settle_tiers(&fresh, &over)?;
    let mut delete = Vec::new();
    let mut relog = Vec::new();
    let on_board = db.read(|r| r.stages(slug))?;
    let total = on_board.len();
    for (n, id, _) in on_board {
        if n < from {
            continue;
        }
        // A stage committed after the first uncommitted one is work on the
        // branch: its card stays, and the new plan may not reuse its number.
        if db.read(|r| r.last_value(&id, Name::Commit))?.is_some() {
            if fresh.iter().any(|s| s.n == n) {
                return Err(Error::Refused(GateRefusal::Committed(n)));
            }
            continue;
        }
        for e in db.read(|r| r.events(&id, &[Name::SpecDelta]))? {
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
        delete.push(id);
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
            w.record(slug, entry, now)
                .map_err(|e| board::BatchError::Log(slug.to_owned(), e))?;
        }
        for id in &delete {
            w.remove(id)?;
        }
        w.create_all(&cards, now)
    })
    .map_err(Error::Board)?;
    Ok((from, cards.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    ) -> Result<Option<SliceOf>, Error> {
        let issue = ItemRef::Number(11);
        let spec = Init {
            issue: Some(&issue),
            request: false,
            start_blocked,
        };
        init(db, layout, tracker, "r", spec, "2026-01-02T03:04")
    }

    fn blocked(r: Result<Option<SliceOf>, Error>) -> (Vec<String>, u32) {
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
        assert_eq!(got, Some(SliceOf::Milestone { number: 4, rank: 2 }));
        let mut f = |k| board::field(db.conn_mut(), "r", k).unwrap();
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
        assert_eq!(got, Some(SliceOf::Milestone { number: 4, rank: 3 }));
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
        assert_eq!(board::state(db.conn_mut(), "r").unwrap(), None);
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
        let events = board::events(db.conn_mut(), "r", &[Name::BlockedStart]).unwrap();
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
        let events = board::events(db.conn_mut(), "r", &[Name::BlockedStart]).unwrap();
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
        let events = board::events(db.conn_mut(), "r", &[Name::BlockedStart]).unwrap();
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
        assert_eq!(board::field(db.conn_mut(), "r", "kind").unwrap(), None);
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
        assert_eq!(got, Some(SliceOf::Epic("70".to_owned())));
        assert_eq!(
            board::field(db.conn_mut(), "r", "epic").unwrap().as_deref(),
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
            board::field(db.conn_mut(), "r", "kind").unwrap().as_deref(),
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
        board::create(db.conn_mut(), "r", State::Open, &fields, "2026-01-02T03:04").unwrap();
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
        assert!(board::stages(db.conn_mut(), "r").unwrap().is_empty());
        assert_eq!(board::field(db.conn_mut(), "r", "branch").unwrap(), None);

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
            board::field(db.conn_mut(), "r", "branch")
                .unwrap()
                .as_deref(),
            Some("feat/r")
        );
    }

    /// A gate 2 rerun files no second issue and creates only the missing cards.
    #[test]
    fn ut_gate2_rerun_writes_only_what_is_missing() {
        let (_d, mut db, layout, t, hosts) = gate2_setup(PLAN);
        let config = Config::default();
        gate2(&mut db, &layout, &config, &hosts, Gate2::default()).unwrap();
        board::set(db.conn_mut(), "r.s1", "title", "Kept").unwrap();
        let more = format!("{PLAN}| s2 | Add jitter | b.rs | s1 |\n");
        std::fs::write(layout.run_dir("r").join("plan.md"), more).unwrap();
        let got = gate2(&mut db, &layout, &config, &hosts, Gate2::default()).unwrap();
        assert!(got.recorded);
        assert_eq!(got.stages, Some(3));
        assert_eq!(filed(&t), 1);
        let mut title = |id| board::field(db.conn_mut(), id, "title").unwrap();
        assert_eq!(title("r.s1").as_deref(), Some("Kept"));
        assert_eq!(title("r.s2").as_deref(), Some("Add jitter"));
    }

    /// GA-R-071 — a refused plan, tier or issue leaves tracker and board untouched.
    #[test]
    fn ut_gate2_refusal_calls_no_host() {
        let risky = "## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | t | a.rs | — | skipped | public-surface |\n";
        for (plan, reason) in [("no table", "no-stages"), (risky, "tier")] {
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
            assert!(board::stages(db.conn_mut(), "r").unwrap().is_empty());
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
        board::record(
            db.conn_mut(),
            "r",
            &Entry::Replan { from: 1 },
            "2026-01-02T03:04",
        )
        .unwrap();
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
        board::create(db.conn_mut(), "q", State::Done, &[], "t").unwrap();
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
            assert_eq!(board::field(db.conn_mut(), "q", key).unwrap(), None);
        }
        assert!(board::stages(db.conn_mut(), "q").unwrap().is_empty());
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
