//! The task board in the state database: a parent card per run and a stage
//! card per plan stage, each in one state, with frontmatter fields and an
//! append-only event log.

use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::card::entry::Entry;
use crate::card::stage::{self, StageCard};
use crate::card::typed::{Change, Name, Typed, Verdict};
use crate::card::vocab::{self, Context, Reject};
use crate::store::{Board, Reader, Writer};

/// Where a card is on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Not started.
    Open,
    /// Being worked on.
    InProgress,
    /// Waiting for a review or an approval.
    InReview,
    /// Finished.
    Done,
}

impl State {
    /// Every state, in board order.
    pub const ALL: [State; 4] = [State::Open, State::InProgress, State::InReview, State::Done];

    /// The word the board stores and prints.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            State::Open => "open",
            State::InProgress => "inprogress",
            State::InReview => "inreview",
            State::Done => "done",
        }
    }

    /// The state a stored word names.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        State::ALL.into_iter().find(|st| st.as_str() == s)
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A card id split into its run and, for a stage card, the stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardId<'a> {
    /// The whole id, `<slug>` or `<slug>.s<n>`.
    pub id: &'a str,
    /// The run's slug.
    pub run: &'a str,
    /// `3` of `<slug>.s3`.
    pub stage: Option<&'a str>,
}

impl<'a> CardId<'a> {
    /// `<slug>.s<n>` is a stage card, anything else a parent card. A
    /// stage that is not a plain number is no stage.
    #[must_use]
    pub fn parse(id: &'a str) -> Self {
        if let Some((run, stage)) = id.rsplit_once(".s")
            && stage.bytes().all(|b| b.is_ascii_digit())
            && stage.parse::<u32>().is_ok()
        {
            return CardId {
                id,
                run,
                stage: Some(stage),
            };
        }
        CardId {
            id,
            run: id,
            stage: None,
        }
    }

    /// Whether the run part is a [`valid_slug`]. A parent card whose id
    /// reads as a stage (`fix.s2`) is caught by the parse itself.
    #[must_use]
    pub fn valid(&self) -> bool {
        valid_slug(self.run)
    }
}

/// The fewest hex digits a sha needs before two are compared as one
/// commit: git's own default abbreviation.
pub const SHA_MIN: usize = 7;

/// Whether `a` and `b` name one commit: both at least [`SHA_MIN`] hex
/// digits, one a prefix of the other (a short and a full sha of it).
#[must_use]
pub fn same_commit(a: &str, b: &str) -> bool {
    let sha = |s: &str| s.len() >= SHA_MIN && s.bytes().all(|b| b.is_ascii_hexdigit());
    sha(a) && sha(b) && (a.starts_with(b) || b.starts_with(a))
}

/// The longest slug a run takes.
pub const SLUG_MAX: usize = 64;

/// Whether `s` can name a run: ASCII letters, digits, `-`, `_` and `.`,
/// starting with a letter or digit, at most [`SLUG_MAX`] bytes. A slug
/// becomes a directory under `.ferrule/runs/`, a branch name and a card id,
/// so it holds no slash, no `..`, does not end in `.` or `.lock`, and does
/// not end in `.s<n>`, which would read as a stage card.
#[must_use]
pub fn valid_slug(s: &str) -> bool {
    s.len() <= SLUG_MAX
        && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !s.contains("..")
        && !s.ends_with('.')
        && !s.to_ascii_lowercase().ends_with(".lock")
        && CardId::parse(s).stage.is_none()
}

/// The `hint=` of a refused slug.
pub const SLUG_HINT: &str = "a slug is letters, digits, -, _ and single dots, starting with a letter or digit, at most 64 bytes, never ending in .s<n>";

/// A run's slug, checked by [`valid_slug`]. Commands parse their slug
/// arguments into one so no path or branch is built from another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Slug(String);

impl Slug {
    /// The slug as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for Slug {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if valid_slug(s) {
            Ok(Slug(s.to_owned()))
        } else {
            Err(SLUG_HINT.to_owned())
        }
    }
}

impl std::ops::Deref for Slug {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Slug {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl AsRef<Path> for Slug {
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A card id argument: a [`valid_slug`], or one followed by `.s<n>`.
pub fn parse_card_id(s: &str) -> Result<String, String> {
    if CardId::parse(s).valid() {
        Ok(s.to_owned())
    } else {
        Err(format!("a card id is <slug> or <slug>.s<n>; {SLUG_HINT}"))
    }
}

/// Parent fields an older board may carry: import skips them.
const RETIRED_FIELDS: &[&str] = &["gate3", "lane", "upstream", "with-arch", "with-plan"];

/// Stage fields an older board may carry: import skips them.
const RETIRED_STAGE_FIELDS: &[&str] = &["worktree"];

/// Frontmatter keys a parent card may carry. `id` is the card's own.
pub const PARENT_FIELDS: &[&str] = &[
    "kind",
    "epic",
    "slices",
    "issue",
    "pr",
    "branch",
    "plan-stop",
    "gate1",
    "skipped",
    "arch",
    "no-arch",
    "gate2",
    "gate4",
    "split",
    "artifacts",
    "worktree",
    "named-issue",
    "milestone",
    "slice",
    "live-repo",
    "diagnosis",
    "steps",
];
/// Frontmatter keys a stage card may carry. `id` and `parent` are derived.
pub const STAGE_FIELDS: &[&str] = &["title", "blocked-by", "files", "branch", "stop", "tier"];

/// Frontmatter keys only ferrule commands give a value, each with the
/// command that does: a hand-set one would approve a gate or point
/// cleanup's `git worktree remove` and `git branch -D` elsewhere. Clearing
/// one stays open, except `steps`.
pub const FERRULE_FIELDS: &[(&str, &str)] = &[
    ("steps", "ferrule run init <slug>"),
    ("gate2", "ferrule gate approve <slug> gate2"),
    ("tier", "ferrule gate approve <slug> gate2"),
    (
        "live-repo",
        "ferrule gate approve <slug> gate2 --live-repo <owner/name>",
    ),
    ("plan-stop", "ferrule gate approve <slug> arch --plan-stop"),
    ("gate4", "ferrule gate approve <slug> gate4"),
    ("branch", "ferrule gate approve <slug> gate2"),
    ("worktree", "ferrule gate approve <slug> gate2"),
    (
        "issue",
        "ferrule gate approve <slug> gate2 or ferrule issue post <slug>",
    ),
    ("named-issue", "ferrule run init <slug> --issue <n>"),
    (
        "milestone",
        "ferrule issue post <slug> or ferrule run init <slug> --issue <n>",
    ),
    ("slice", "ferrule run init <slug> --issue <n>"),
    ("pr", "ferrule pr open <slug>"),
];

/// The command that sets `key`, when only ferrule gives it a value.
#[must_use]
pub fn field_owner(key: &str) -> Option<&'static str> {
    FERRULE_FIELDS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, by)| *by)
}

/// Whether an empty value may clear `key`. `steps` turns on the step checks
/// of a run, so it stays.
#[must_use]
pub fn clearable(key: &str) -> bool {
    key != "steps"
}

/// The `hint=` of a refused field: the keys a stage or a parent card
/// takes.
#[must_use]
pub fn fields_hint(stage: bool) -> String {
    if stage {
        format!("a stage card takes only {}", STAGE_FIELDS.join(", "))
    } else {
        format!("a parent card takes only {}", PARENT_FIELDS.join(", "))
    }
}

/// Whether a card of this kind takes the field `key`.
#[must_use]
pub fn allowed(card: &CardId, key: &str) -> bool {
    if card.stage.is_some() {
        STAGE_FIELDS.contains(&key)
    } else {
        PARENT_FIELDS.contains(&key)
    }
}

/// `[a, b]` as a frontmatter list holds it.
#[must_use]
pub fn list(value: &str) -> Vec<&str> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether `s` is a stamp as the log writes it, `YYYY-MM-DDTHH:MM`.
#[must_use]
pub fn valid_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    let num = |from: usize, to: usize| -> Option<u32> {
        let digits = b.get(from..to)?;
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
    };
    b.len() == 16
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && num(0, 4).is_some()
        && num(5, 7).is_some_and(|m| (1..=12).contains(&m))
        && num(8, 10).is_some_and(|d| (1..=31).contains(&d))
        && num(11, 13).is_some_and(|h| h < 24)
        && num(14, 16).is_some_and(|m| m < 60)
}

/// The problem with `FERRULE_NOW`, when it is set and not a stamp.
#[must_use]
pub fn now_problem() -> Option<String> {
    let now = std::env::var("FERRULE_NOW").ok()?;
    (!valid_stamp(&now)).then(|| format!("FERRULE_NOW={now} is not a stamp like 2026-01-02T14:02"))
}

/// The current UTC minute, `YYYY-MM-DDTHH:MM`. `FERRULE_NOW` overrides it.
#[must_use]
pub fn now() -> String {
    if let Ok(now) = std::env::var("FERRULE_NOW") {
        return now;
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let (y, m, d) = civil(days);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60
    )
}

/// Days since 1970-01-01 as a proleptic Gregorian date (Howard Hinnant's
/// `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Minutes since 1970-01-01T00:00 of a `YYYY-MM-DDTHH:MM` stamp (Howard
/// Hinnant's `days_from_civil`, the inverse of `civil`). `None` unless the
/// stamp is valid.
#[must_use]
pub fn stamp_minutes(s: &str) -> Option<i64> {
    if !valid_stamp(s) {
        return None;
    }
    let num = |from: usize, to: usize| s[from..to].parse::<i64>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 1440 + num(11, 13)? * 60 + num(14, 16)?)
}

pub(super) fn state(conn: &Connection, id: &str) -> rusqlite::Result<Option<State>> {
    let s: Option<String> = conn
        .query_row("SELECT state FROM cards WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    Ok(s.and_then(|s| State::parse(&s)))
}

/// Whether `v` starts with a `YYYY-` date.
#[must_use]
pub fn is_date(v: Option<&str>) -> bool {
    v.is_some_and(|v| {
        let b = v.as_bytes();
        b.len() >= 5 && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-'
    })
}

/// One frontmatter field of a card.
pub(super) fn field(conn: &Connection, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM card_fields WHERE card = ?1 AND key = ?2",
        [id, key],
        |r| r.get(0),
    )
    .optional()
}

/// A card's frontmatter fields in their order.
fn fields(conn: &Connection, id: &str) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = conn.prepare("SELECT key, value FROM card_fields WHERE card = ?1 ORDER BY pos")?;
    st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// One log line as stored: its event name (through `=` when valued), the
/// value after that `=`, its args and its free text. Readers decide from
/// these, never from the rendered body, where a note's text could pass
/// for an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The line's row id, ascending in logged order.
    pub id: i64,
    /// The id of the card that carries the line.
    pub card: String,
    /// When it was logged, `YYYY-MM-DDTHH:MM`.
    pub at: String,
    /// The event's name, `=` included for a valued event.
    pub name: String,
    /// The value after the name's `=`.
    pub value: Option<String>,
    /// `(key, value)` in logged order. A positional has no key.
    pub args: Vec<(Option<String>, String)>,
    /// The free text after `--`.
    pub text: Option<String>,
}

impl Event {
    /// The value of the line's last `key=`.
    #[must_use]
    pub fn arg(&self, key: &str) -> Option<&str> {
        self.args
            .iter()
            .rev()
            .find(|(k, _)| k.as_deref() == Some(key))
            .map(|(_, v)| v.as_str())
    }

    /// Positional word `n`.
    #[must_use]
    pub fn positional(&self, n: usize) -> Option<&str> {
        self.args
            .iter()
            .filter(|(k, _)| k.is_none())
            .nth(n)
            .map(|(_, v)| v.as_str())
    }

    /// `body` parsed back as a log line of card `r`.
    #[cfg(test)]
    pub(crate) fn parsed(body: &str) -> Self {
        let (name, parts) = vocab::parse(body);
        Event {
            id: 0,
            card: "r".to_owned(),
            at: "2026-10-04T11:50".to_owned(),
            name: name.to_owned(),
            value: parts.value,
            args: parts
                .args
                .into_iter()
                .map(|a| (a.key.map(str::to_owned), a.value))
                .collect(),
            text: parts.text,
        }
    }
}

/// Whose log lines [`select`] reads.
enum Of<'a> {
    Card(&'a str),
    Run(&'a str),
}

/// The log lines of `of` that are one of `names` (every line when empty),
/// in the order they were logged. Only the newest when `last`.
fn select(conn: &Connection, of: &Of, names: &[Name], last: bool) -> rusqlite::Result<Vec<Event>> {
    let (scope, key) = match of {
        Of::Card(id) => ("card = ?1", *id),
        Of::Run(run) => ("card IN (SELECT id FROM cards WHERE run = ?1)", *run),
    };
    let id = if last { "max(id)" } else { "id" };
    let mut filter = format!("SELECT {id} FROM events WHERE {scope}");
    if !names.is_empty() {
        let marks: Vec<String> = (2..names.len() + 2).map(|i| format!("?{i}")).collect();
        let _ = write!(filter, " AND name IN ({})", marks.join(", "));
    }
    let mut st = conn.prepare(&format!(
        "SELECT e.id, e.card, e.at, e.name, e.value, e.text, a.key, a.value
         FROM events e LEFT JOIN event_args a ON a.event = e.id
         WHERE e.id IN ({filter})
         ORDER BY e.id, a.idx"
    ))?;
    let params = std::iter::once(key).chain(names.iter().map(|n| n.stored()));
    let mut rows = st.query(rusqlite::params_from_iter(params))?;
    let mut out: Vec<Event> = Vec::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if out.last().is_none_or(|e| e.id != id) {
            out.push(Event {
                id,
                card: r.get(1)?,
                at: r.get(2)?,
                name: r.get(3)?,
                value: r.get(4)?,
                args: Vec::new(),
                text: r.get(5)?,
            });
        }
        if let (Some(e), Some(value)) = (out.last_mut(), r.get::<_, Option<String>>(7)?) {
            e.args.push((r.get(6)?, value));
        }
    }
    Ok(out)
}

/// A card's log lines that are one of `names` (every line when empty),
/// oldest first.
fn events(conn: &Connection, id: &str, names: &[Name]) -> rusqlite::Result<Vec<Event>> {
    select(conn, &Of::Card(id), names, false)
}

/// The log lines of every card of run `run` that are one of `names`
/// (every line when empty), in the order they were logged.
fn run_events(conn: &Connection, run: &str, names: &[Name]) -> rusqlite::Result<Vec<Event>> {
    select(conn, &Of::Run(run), names, false)
}

/// A card's newest log line that is one of `names`.
fn last_event(conn: &Connection, id: &str, names: &[Name]) -> rusqlite::Result<Option<Event>> {
    Ok(select(conn, &Of::Card(id), names, true)?.pop())
}

/// The value of a card's newest `name` line.
pub(super) fn last_value(
    conn: &Connection,
    id: &str,
    name: Name,
) -> rusqlite::Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM events WHERE card = ?1 AND name = ?2 ORDER BY id DESC LIMIT 1",
            [id, name.stored()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// The value a card last logged under `key`: a `<key>=` event's own value
/// or a `key=` on any line, whichever is newer. Free text never counts.
fn last_logged(conn: &Connection, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT v FROM (
             SELECT id, -1 AS idx, value AS v FROM events
             WHERE card = ?1 AND name = ?2 || '=' AND value IS NOT NULL
             UNION ALL
             SELECT e.id, a.idx, a.value FROM events e JOIN event_args a ON a.event = e.id
             WHERE e.card = ?1 AND a.key = ?2
         )
         ORDER BY id DESC, idx DESC LIMIT 1",
        [id, key],
        |r| r.get(0),
    )
    .optional()
}

/// The `sha=` of every `gauntlet=pass` on a card logged after its last
/// `rebase=`, oldest first.
fn pass_shas(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut shas = Vec::new();
    for e in events(conn, id, &[Name::Gauntlet, Name::Rebase])? {
        match e.typed() {
            Typed::Rebase { .. } => shas.clear(),
            Typed::Gauntlet {
                result: Verdict::Pass,
                sha: Some(sha),
                ..
            } => shas.push(sha.to_owned()),
            _ => {}
        }
    }
    Ok(shas)
}

/// The `sha=` of every `gauntlet=pass` and the value of every `pushed=` on a
/// card logged after its last `rebase=`, oldest first.
fn verified_shas(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut shas = Vec::new();
    for e in events(conn, id, &[Name::Gauntlet, Name::Pushed, Name::Rebase])? {
        match e.typed() {
            Typed::Rebase { .. } => shas.clear(),
            Typed::Pushed { sha }
            | Typed::Gauntlet {
                result: Verdict::Pass,
                sha: Some(sha),
                ..
            } => shas.push(sha.to_owned()),
            _ => {}
        }
    }
    Ok(shas)
}

/// The value of the run card's newest `pushed=`. A card with none but a
/// `pr` (a run pushed before `pushed=`) takes the `sha=` of its newest
/// `gauntlet=pass`, a later `gauntlet=fail` or `rebase=` not hiding it.
fn last_pushed(conn: &Connection, run: &str) -> rusqlite::Result<Option<String>> {
    let log = events(conn, run, &[Name::Gauntlet, Name::Pushed])?;
    let pushed = log.iter().rev().find_map(|e| match e.typed() {
        Typed::Pushed { sha } => Some(sha.to_owned()),
        _ => None,
    });
    if pushed.is_none() && field(conn, run, "pr")?.is_none() {
        return Ok(None);
    }
    Ok(pushed.or_else(|| {
        log.iter().rev().find_map(|e| match e.typed() {
            Typed::Gauntlet {
                result: Verdict::Pass,
                sha: Some(sha),
                ..
            } => Some(sha.to_owned()),
            _ => None,
        })
    }))
}

/// Whether the run card's newest `rebase=` is newer than its newest
/// `pushed=`, or than its newest `gauntlet=pass` when it has no `pushed=` but
/// a `pr`. A run never pushed has nothing to force.
fn rebased_since_push(conn: &Connection, run: &str) -> rusqlite::Result<bool> {
    let newest = |name: &str, extra: &str| -> rusqlite::Result<Option<i64>> {
        conn.query_row(
            &format!("SELECT MAX(id) FROM events WHERE card = ?1 AND name = ?2{extra}"),
            [run, name],
            |r| r.get(0),
        )
    };
    let Some(rebase) = newest(Name::Rebase.stored(), "")? else {
        return Ok(false);
    };
    let pushed = match newest(Name::Pushed.stored(), "")? {
        Some(id) => id,
        None if field(conn, run, "pr")?.is_none() => return Ok(false),
        None => newest(Name::Gauntlet.stored(), " AND value = 'pass'")?.unwrap_or(0),
    };
    Ok(rebase > pushed)
}

/// IDs of run `run`'s requirements reworded after filing, from the
/// `spec-delta <ID> changed origin=…` lines on any of its cards.
fn reworded_ids(conn: &Connection, run: &str) -> rusqlite::Result<HashSet<String>> {
    Ok(run_events(conn, run, &[Name::SpecDelta])?
        .iter()
        .filter_map(|e| match e.typed() {
            Typed::SpecDelta {
                id,
                change: Some(Change::Changed),
                origin: Some(_),
                ..
            } => Some(id.to_owned()),
            _ => None,
        })
        .collect())
}

/// The SQL condition that log line `e` is event `?2`, either written with
/// or without its `=`. Every line when `?2` is null.
const NAMED: &str = "(?2 IS NULL OR rtrim(e.name, '=') = rtrim(?2, '='))";

/// A card's log lines as `(at, body)` for display, oldest first. `event`
/// (with or without its `=`) keeps that event's lines.
fn log_lines(
    conn: &Connection,
    id: &str,
    event: Option<&str>,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = conn.prepare(&format!(
        "SELECT e.at, e.body FROM events e WHERE e.card = ?1 AND {NAMED} ORDER BY e.id"
    ))?;
    st.query_map(params![id, event], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Every log line of run `run`'s cards as `(card, at, body)` for display,
/// in the order they were logged. `event` (with or without its `=`) keeps
/// that event's lines.
fn run_log_lines(
    conn: &Connection,
    run: &str,
    event: Option<&str>,
) -> rusqlite::Result<Vec<(String, String, String)>> {
    let mut st = conn.prepare(&format!(
        "SELECT e.card, e.at, e.body FROM events e JOIN cards c ON c.id = e.card
         WHERE c.run = ?1 AND {NAMED} ORDER BY e.id"
    ))?;
    st.query_map(params![run, event], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?
    .collect()
}

/// The card as markdown: frontmatter (with its state) and the log.
fn show(conn: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    let Some(st) = state(conn, id)? else {
        return Ok(None);
    };
    let card = CardId::parse(id);
    let mut out = format!("---\nid: {id}\n");
    if card.stage.is_some() {
        let _ = writeln!(out, "parent: {}", card.run);
    }
    let _ = writeln!(out, "state: {st}");
    for (k, v) in fields(conn, id)? {
        let _ = writeln!(out, "{k}: {v}");
    }
    out.push_str("---\n");
    for (at, body) in log_lines(conn, id, None)? {
        let _ = writeln!(out, "{at} {body}");
    }
    Ok(Some(out))
}

/// Every card, parent before its stages, runs in name order.
fn all(conn: &Connection) -> rusqlite::Result<Vec<(String, State)>> {
    let mut st = conn.prepare(
        "SELECT id, state FROM cards
         ORDER BY run, stage IS NOT NULL, length(stage), stage",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, s) = row?;
        if let Some(s) = State::parse(&s) {
            out.push((id, s));
        }
    }
    Ok(out)
}

/// A run's stage cards as `(n, id, state)`, in stage order.
pub(super) fn stages(conn: &Connection, run: &str) -> rusqlite::Result<Vec<(u32, String, State)>> {
    let mut st =
        conn.prepare("SELECT id, stage, state FROM cards WHERE run = ?1 AND stage IS NOT NULL")?;
    let rows = st.query_map([run], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, stage, st) = row?;
        if let (Ok(n), Some(st)) = (stage.parse(), State::parse(&st)) {
            out.push((n, id, st));
        }
    }
    out.sort_by_key(|(n, _, _)| *n);
    Ok(out)
}

/// A board write that failed: the card and why.
#[derive(Debug)]
pub struct WriteError {
    /// Empty when the database failed outside a card's write.
    pub card: String,
    /// Why the write failed.
    pub cause: Cause,
}

/// Why a board write failed.
#[derive(Debug)]
pub enum Cause {
    /// No card with that id.
    NoCard,
    /// The card exists already.
    Exists,
    /// An id whose run part is no [`valid_slug`].
    BadId,
    /// A frontmatter key the card's kind does not carry.
    Field(String),
    /// A log line the vocabulary refuses.
    Rejected(Reject),
    /// A move the board's rules forbid.
    Refused {
        /// The state the card is in.
        from: State,
        /// The rule that forbids the move.
        reason: Refusal,
        /// The stage commit an `Unverified` refusal names.
        commit: Option<String>,
    },
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cause::NoCard => f.write_str("no such card"),
            Cause::Exists => f.write_str("the card exists already"),
            Cause::BadId => write!(f, "not a card id: {SLUG_HINT}"),
            Cause::Field(k) => write!(f, "the card's kind does not carry {k}"),
            Cause::Rejected(r) => write!(f, "{r}"),
            Cause::Refused { from, reason, .. } => {
                write!(f, "move from {from} refused: {}", reason.as_str())
            }
            Cause::Sql(e) => write!(f, "state database: {e}"),
        }
    }
}

impl std::error::Error for Cause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Cause::Rejected(r) => Some(r),
            Cause::Sql(e) => Some(e),
            Cause::NoCard
            | Cause::Exists
            | Cause::BadId
            | Cause::Field(_)
            | Cause::Refused { .. } => None,
        }
    }
}

impl From<rusqlite::Error> for Cause {
    fn from(e: rusqlite::Error) -> Self {
        Cause::Sql(e)
    }
}

impl WriteError {
    /// The refusal line of moving the card to `to`. `None` for every cause
    /// but a missing card and a forbidden move.
    #[must_use]
    pub fn move_refusal(&self, to: State) -> Option<crate::refusal::Refusal> {
        match &self.cause {
            Cause::NoCard => Some(crate::refusal::Refusal::card("card-move")),
            Cause::Refused {
                from,
                reason,
                commit,
            } => {
                let line = crate::refusal::Refusal::new("card-move", reason.as_str())
                    .field("from", from)
                    .field("to", to);
                let line = match commit {
                    Some(sha) => line.field("commit", sha),
                    None => line,
                };
                Some(
                    line.hint(reason.hint(*from, CardId::parse(&self.card).stage.is_some()))
                        .exit(crate::refusal::Exit::Usage),
                )
            }
            Cause::Exists | Cause::BadId | Cause::Field(_) | Cause::Rejected(_) | Cause::Sql(_) => {
                None
            }
        }
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Rejected(r) => write!(f, "the log refused its own line: {r}"),
            Cause::Sql(_) => write!(f, "{}", self.cause),
            Cause::NoCard
            | Cause::Exists
            | Cause::BadId
            | Cause::Field(_)
            | Cause::Refused { .. } => write!(f, "card {}: {}", self.card, self.cause),
        }
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.source()
    }
}

impl From<rusqlite::Error> for WriteError {
    fn from(e: rusqlite::Error) -> Self {
        WriteError {
            card: String::new(),
            cause: Cause::Sql(e),
        }
    }
}

/// `cause` as the failure of a write to card `id`.
fn on(id: &str) -> impl FnOnce(Cause) -> WriteError + '_ {
    move |cause| WriteError {
        card: id.to_owned(),
        cause,
    }
}

/// A card to create with its first log lines.
#[derive(Debug, Clone)]
pub struct NewCard {
    /// The card's id, `<slug>` or `<slug>.s<n>`.
    pub id: String,
    /// The state it starts in.
    pub state: State,
    /// The frontmatter fields in their order.
    pub fields: Vec<(String, String)>,
    /// Each checked against the vocabulary.
    pub log: Vec<Entry>,
}

fn insert(
    conn: &Connection,
    id: &str,
    state: State,
    fields: &[(String, String)],
    now: &str,
) -> Result<(), Cause> {
    let card = CardId::parse(id);
    if !card.valid() {
        return Err(Cause::BadId);
    }
    if let Some((k, _)) = fields.iter().find(|(k, _)| !allowed(&card, k)) {
        return Err(Cause::Field(k.clone()));
    }
    if self::state(conn, id)?.is_some() {
        return Err(Cause::Exists);
    }
    conn.execute(
        "INSERT INTO cards (id, run, stage, state, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, card.run, card.stage, state.as_str(), now],
    )?;
    for (pos, (k, v)) in fields.iter().enumerate() {
        conn.execute(
            "INSERT INTO card_fields (card, pos, key, value) VALUES (?1, ?2, ?3, ?4)",
            params![id, pos, k, v],
        )?;
    }
    Ok(())
}

fn set_in(tx: &Connection, id: &str, fields: &[(String, String)]) -> Result<(), Cause> {
    let card = CardId::parse(id);
    if let Some((k, _)) = fields.iter().find(|(k, _)| !allowed(&card, k)) {
        return Err(Cause::Field(k.clone()));
    }
    if state(tx, id)?.is_none() {
        return Err(Cause::NoCard);
    }
    for (key, value) in fields {
        if value.is_empty() {
            tx.execute(
                "DELETE FROM card_fields WHERE card = ?1 AND key = ?2",
                [id, key],
            )?;
        } else {
            tx.execute(
                "INSERT INTO card_fields (card, pos, key, value)
                 VALUES (?1, (SELECT coalesce(max(pos), -1) + 1 FROM card_fields WHERE card = ?1), ?2, ?3)
                 ON CONFLICT (card, key) DO UPDATE SET value = excluded.value",
                [id, key, value],
            )?;
        }
    }
    Ok(())
}

/// The line [`append`] would store, checked against the card and the
/// vocabulary.
fn checked(
    conn: &Connection,
    id: &str,
    event: &str,
    args: &[String],
    now: &str,
    read_budget: usize,
    agent: bool,
) -> Result<vocab::Line, Cause> {
    let Some(st) = state(conn, id)? else {
        return Err(Cause::NoCard);
    };
    let card = CardId::parse(id);
    let reads: usize = conn.query_row(
        "SELECT count(*) FROM events WHERE card = ?1 AND name = 'read'",
        [id],
        |r| r.get(0),
    )?;
    let ctx = Context {
        stage: card.stage.is_some(),
        in_progress: st == State::InProgress,
        reads,
        read_budget,
        agent,
    };
    let line = vocab::check(event, args, ctx).map_err(Cause::Rejected)?;
    let spec = vocab::lookup(line.name);
    if spec.is_none_or(|s| s.bounded)
        && now.chars().count() + 1 + line.body.chars().count() > vocab::MAX_LINE
    {
        return Err(Cause::Rejected(Reject {
            event: line.name.trim_end_matches('=').to_owned(),
            reason: vocab::Reason::Length,
            spec,
        }));
    }
    Ok(line)
}

fn append(
    conn: &Connection,
    id: &str,
    event: &str,
    args: &[String],
    now: &str,
    read_budget: usize,
    agent: bool,
) -> Result<(), Cause> {
    let line = checked(conn, id, event, args, now, read_budget, agent)?;
    insert_event(conn, id, now, line.name, &line.parts, &line.body)?;
    Ok(())
}

/// Appends one log line with its value, args and text.
fn insert_event(
    conn: &Connection,
    id: &str,
    at: &str,
    name: &str,
    parts: &vocab::Parts,
    body: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO events (card, at, name, body, value, text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, at, name, body, parts.value, parts.text],
    )?;
    insert_args(conn, conn.last_insert_rowid(), &parts.args)
}

fn insert_args(conn: &Connection, event: i64, args: &[vocab::Arg]) -> rusqlite::Result<()> {
    let mut st = conn.prepare_cached(
        "INSERT INTO event_args (event, idx, key, value) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (idx, a) in args.iter().enumerate() {
        st.execute(params![event, idx, a.key, a.value])?;
    }
    Ok(())
}

/// Stores `body` on card `id` unchecked, as an import or the backfill
/// does: parsed back, its keys in the order written.
#[cfg(test)]
pub(crate) fn insert_body(conn: &Connection, id: &str, at: &str, body: &str) {
    let (name, parts) = vocab::parse(body);
    insert_event(conn, id, at, name, &parts, body).unwrap();
}

/// Fills the value, args and text of log lines stored before they were
/// kept apart, by parsing each body back.
pub(crate) fn backfill_args(conn: &Connection) -> rusqlite::Result<()> {
    let rows: Vec<(i64, String)> = {
        let mut st = conn.prepare("SELECT id, body FROM events ORDER BY id")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (event, body) in rows {
        let (_, parts) = vocab::parse(&body);
        conn.execute(
            "UPDATE events SET value = ?1, text = ?2 WHERE id = ?3",
            params![parts.value, parts.text, event],
        )?;
        insert_args(conn, event, &parts.args)?;
    }
    Ok(())
}

/// A log line's args as `(key, value)` in order. A positional has no key.
#[cfg(test)]
pub(crate) fn event_args(
    conn: &Connection,
    event: i64,
) -> rusqlite::Result<Vec<(Option<String>, String)>> {
    let mut st = conn.prepare("SELECT key, value FROM event_args WHERE event = ?1 ORDER BY idx")?;
    st.query_map([event], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Why a move was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The board has no such move for this kind of card.
    Transition,
    /// A card in the stage's `blocked-by` is not done.
    BlockedBy,
    /// The stage has no logged `commit=`.
    Commit,
    /// No passed gauntlet and no push covers the stage's commit.
    Unverified,
    /// Gate 2 is not approved.
    Gate2,
}

impl Refusal {
    /// The word after `reason=`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::Transition => "transition",
            Refusal::BlockedBy => "blocked-by",
            Refusal::Commit => "commit",
            Refusal::Unverified => "unverified",
            Refusal::Gate2 => "gate2",
        }
    }
}

impl Refusal {
    /// How to get past the refusal, for the `hint=` of the status line.
    #[must_use]
    pub fn hint(self, from: State, stage: bool) -> String {
        match self {
            Refusal::Transition => {
                let to = if stage {
                    match from {
                        State::Open | State::Done => "inprogress",
                        State::InProgress => "inreview",
                        State::InReview => "done or inprogress",
                    }
                } else {
                    match from {
                        State::Open => "inprogress (after gate2), or inreview for an epic",
                        State::InProgress => "inreview",
                        State::InReview => "inprogress",
                        State::Done => "nowhere; a done parent stays done",
                    }
                };
                let kind = if stage { "stage" } else { "parent" };
                format!("from {from} a {kind} card can move only to {to}")
            }
            Refusal::BlockedBy => "move the cards in its blocked-by to done first".to_owned(),
            Refusal::Commit => {
                "commit the stage with `ferrule stage commit <card> -m <msg>` first".to_owned()
            }
            Refusal::Unverified => {
                "run `ferrule pr push <slug>`, which logs the pushed= that covers the commit sha"
                    .to_owned()
            }
            Refusal::Gate2 => {
                "approve gate 2 first: `ferrule gate approve <slug> gate2`".to_owned()
            }
        }
    }
}

fn refusal(
    conn: &Connection,
    card: &CardId,
    from: State,
    to: State,
    contains: &dyn Fn(&str, &str) -> bool,
) -> rusqlite::Result<Option<(Refusal, Option<String>)>> {
    use State::{Done, InProgress, InReview, Open};
    if card.stage.is_some() {
        let plain = |r: Option<Refusal>| r.map(|r| (r, None));
        return Ok(match (from, to) {
            (Open, InProgress) => {
                let deps = field(conn, card.id, "blocked-by")?.unwrap_or_default();
                let blockers = stage::blockers(card.run, &deps);
                let blocked = stage::blocked(conn, card.run, &blockers)?;
                plain(blocked.then_some(Refusal::BlockedBy))
            }
            (InProgress, InReview) | (InReview | Done, InProgress) => None,
            (InReview, Done) => match last_value(conn, card.id, Name::Commit)? {
                None => plain(Some(Refusal::Commit)),
                Some(sha) => {
                    let verified = verified_shas(conn, card.run)?
                        .iter()
                        .any(|p| same_commit(p, &sha) || contains(&sha, p));
                    (!verified).then_some((Refusal::Unverified, Some(sha)))
                }
            },
            _ => plain(Some(Refusal::Transition)),
        });
    }
    let plain = |r: Option<Refusal>| r.map(|r| (r, None));
    Ok(match (from, to) {
        (Open, InProgress) => plain(
            field(conn, card.id, "gate2")?
                .is_none_or(|v| v.trim().is_empty())
                .then_some(Refusal::Gate2),
        ),
        (Open, InReview) => plain(
            (field(conn, card.id, "kind")?.as_deref() != Some("epic"))
                .then_some(Refusal::Transition),
        ),
        (InProgress, InReview) | (InReview, InProgress) => None,
        _ => plain(Some(Refusal::Transition)),
    })
}

/// A card file of a markdown board: frontmatter and log lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardFile {
    /// The frontmatter fields in their order.
    pub fields: Vec<(String, String)>,
    /// `(at, body)` per log line.
    pub events: Vec<(String, String)>,
}

/// Parses a card file: `---`-fenced `key: value` lines, then log lines.
#[must_use]
pub fn parse_card(text: &str) -> CardFile {
    let mut fields = Vec::new();
    let mut events = Vec::new();
    let mut fences = 0;
    for line in text.lines() {
        if fences < 2 && line == "---" {
            fences += 1;
            continue;
        }
        if fences == 1 {
            if let Some((k, v)) = line.split_once(':') {
                fields.push((k.trim().to_owned(), v.trim().to_owned()));
            }
        } else if fences == 2 && !line.trim().is_empty() {
            let (at, body) = line.split_once(' ').unwrap_or((line, ""));
            events.push((at.to_owned(), body.to_owned()));
        }
    }
    CardFile { fields, events }
}

/// Why a markdown board was not imported.
#[derive(Debug)]
pub enum ImportError {
    /// A card file's frontmatter disagrees with its name, or carries a key
    /// its kind does not.
    Card {
        /// The card file's path.
        path: String,
        /// What is wrong with it.
        problem: String,
    },
    /// The board already has this card.
    Exists(String),
    /// A file could not be read.
    Io(std::io::Error),
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Card { path, problem } => write!(f, "{path}: {problem}"),
            ImportError::Exists(id) => write!(f, "card {id} is already on the board"),
            ImportError::Io(e) => write!(f, "{e}"),
            ImportError::Sql(e) => write!(f, "state database: {e}"),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ImportError::Io(e) => Some(e),
            ImportError::Sql(e) => Some(e),
            ImportError::Card { .. } | ImportError::Exists(_) => None,
        }
    }
}

impl From<rusqlite::Error> for ImportError {
    fn from(e: rusqlite::Error) -> Self {
        ImportError::Sql(e)
    }
}

/// The board reads, over a snapshot.
impl Reader<'_> {
    /// Whether the board would take `entry`'s line on `id`. Writes nothing.
    pub fn check(&self, id: &str, entry: &Entry, now: &str) -> Result<(), WriteError> {
        let (event, args) = entry.words();
        checked(
            self.conn(),
            id,
            &event,
            &args,
            now,
            vocab::READ_BUDGET,
            false,
        )
        .map_err(on(id))?;
        Ok(())
    }

    /// The state of card `id`. `None` when there is no such card.
    pub fn state(&self, id: &str) -> rusqlite::Result<Option<State>> {
        state(self.conn(), id)
    }

    /// The frontmatter field `key` of card `id`.
    pub fn field(&self, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
        field(self.conn(), id, key)
    }

    /// The frontmatter fields of card `id` in their order.
    pub fn fields(&self, id: &str) -> rusqlite::Result<Vec<(String, String)>> {
        fields(self.conn(), id)
    }

    /// The log lines of card `id` that are one of `names`, oldest first. An empty `names` takes every line.
    pub fn events(&self, id: &str, names: &[Name]) -> rusqlite::Result<Vec<Event>> {
        events(self.conn(), id, names)
    }

    /// The log lines of every card of run `run` that are one of `names`, in logged order. An empty `names` takes every line.
    pub fn run_events(&self, run: &str, names: &[Name]) -> rusqlite::Result<Vec<Event>> {
        run_events(self.conn(), run, names)
    }

    /// Stage `n` of run `run`.
    pub fn stage(&self, run: &str, n: u32) -> rusqlite::Result<Option<StageCard>> {
        stage::one(self.conn(), run, n)
    }

    /// The stage cards of run `run` in stage order.
    pub fn stages(&self, run: &str) -> rusqlite::Result<Vec<StageCard>> {
        stage::all(self.conn(), run)
    }

    /// The newest log line of card `id` that is one of `names`.
    pub fn last_event(&self, id: &str, names: &[Name]) -> rusqlite::Result<Option<Event>> {
        last_event(self.conn(), id, names)
    }

    /// The value of the newest `name` line of card `id`.
    pub fn last_value(&self, id: &str, name: Name) -> rusqlite::Result<Option<String>> {
        last_value(self.conn(), id, name)
    }

    /// The value card `id` last logged under `key`: a `<key>=` event's own value or a `key=` argument, whichever is newer.
    pub fn last_logged(&self, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
        last_logged(self.conn(), id, key)
    }

    /// The `sha=` of every `gauntlet=pass` on card `id` since its last `rebase=`, oldest first.
    pub fn pass_shas(&self, id: &str) -> rusqlite::Result<Vec<String>> {
        pass_shas(self.conn(), id)
    }

    /// The commits verified on card `id` since its last `rebase=`, oldest first: each `gauntlet=pass` sha and each `pushed=` value.
    pub fn verified_shas(&self, id: &str) -> rusqlite::Result<Vec<String>> {
        verified_shas(self.conn(), id)
    }

    /// The commit ferrule last pushed for run `run`.
    pub fn last_pushed(&self, run: &str) -> rusqlite::Result<Option<String>> {
        last_pushed(self.conn(), run)
    }

    /// Whether run `run` was rebased after its last push, so the next push has to force.
    pub fn rebased_since_push(&self, run: &str) -> rusqlite::Result<bool> {
        rebased_since_push(self.conn(), run)
    }

    /// The IDs of run `run`'s requirements reworded after filing.
    pub fn reworded_ids(&self, run: &str) -> rusqlite::Result<HashSet<String>> {
        reworded_ids(self.conn(), run)
    }

    /// The log lines of card `id` as `(at, body)`, oldest first. `event` keeps only that event's lines.
    pub fn log_lines(
        &self,
        id: &str,
        event: Option<&str>,
    ) -> rusqlite::Result<Vec<(String, String)>> {
        log_lines(self.conn(), id, event)
    }

    /// The log lines of every card of run `run` as `(card, at, body)`, in logged order. `event` keeps only that event's lines.
    pub fn run_log_lines(
        &self,
        run: &str,
        event: Option<&str>,
    ) -> rusqlite::Result<Vec<(String, String, String)>> {
        run_log_lines(self.conn(), run, event)
    }

    /// Card `id` as markdown: its frontmatter and its log.
    pub fn show(&self, id: &str) -> rusqlite::Result<Option<String>> {
        show(self.conn(), id)
    }

    /// Every card with its state, a parent before its stages, runs in name order.
    pub fn all(&self) -> rusqlite::Result<Vec<(String, State)>> {
        all(self.conn())
    }
}

/// The board writes, inside the writer's transaction.
impl Writer<'_> {
    /// Creates card `id` in `state` with `fields`.
    pub fn create(
        &self,
        id: &str,
        state: State,
        fields: &[(String, String)],
        now: &str,
    ) -> Result<(), WriteError> {
        insert(self.conn(), id, state, fields, now).map_err(on(id))
    }

    /// Creates every card and logs its lines.
    pub fn create_all(&self, cards: &[NewCard], now: &str) -> Result<(), WriteError> {
        for c in cards {
            insert(self.conn(), &c.id, c.state, &c.fields, now).map_err(on(&c.id))?;
            for entry in &c.log {
                self.record(&c.id, entry, now)?;
            }
        }
        Ok(())
    }

    /// Deletes card `id`. An absent card is no error.
    pub fn remove(&self, id: &str) -> Result<(), WriteError> {
        self.conn()
            .execute("DELETE FROM cards WHERE id = ?1", [id])
            .map_err(|e| on(id)(e.into()))?;
        Ok(())
    }

    /// Sets the given fields of card `id`.
    pub fn set_all(&self, id: &str, fields: &[(String, String)]) -> Result<(), WriteError> {
        set_in(self.conn(), id, fields).map_err(on(id))
    }

    /// Appends `entry`'s line.
    pub fn record(&self, id: &str, entry: &Entry, now: &str) -> Result<(), WriteError> {
        let (event, args) = entry.words();
        self.log_with_budget(id, &event, &args, now, vocab::READ_BUDGET, false)
    }

    /// Validates one event against the vocabulary and the card, and appends
    /// it. `read_budget` is the project's. `agent` is a line from `ferrule
    /// board log`, which may not carry an event only ferrule writes.
    pub fn log_with_budget(
        &self,
        id: &str,
        event: &str,
        args: &[String],
        now: &str,
        read_budget: usize,
        agent: bool,
    ) -> Result<(), WriteError> {
        append(self.conn(), id, event, args, now, read_budget, agent).map_err(on(id))
    }

    /// Moves a card, refusing what the board's rules forbid, and logs
    /// `moved=<state>` in the same transaction. Moving to the current state is
    /// a no-op. `contains(commit, head)` tells whether `head` holds `commit`.
    /// A stage's done move asks it of each verified sha.
    pub fn move_card(
        &self,
        id: &str,
        to: State,
        now: &str,
        contains: &dyn Fn(&str, &str) -> bool,
    ) -> Result<(), WriteError> {
        let conn = self.conn();
        let fail = |e: rusqlite::Error| on(id)(e.into());
        let Some(from) = state(conn, id).map_err(fail)? else {
            return Err(on(id)(Cause::NoCard));
        };
        if from == to {
            return Ok(());
        }
        let refused = refusal(conn, &CardId::parse(id), from, to, contains).map_err(fail)?;
        if let Some((reason, commit)) = refused {
            return Err(on(id)(Cause::Refused {
                from,
                reason,
                commit,
            }));
        }
        conn.execute(
            "UPDATE cards SET state = ?1 WHERE id = ?2",
            [to.as_str(), id],
        )
        .map_err(fail)?;
        self.record(id, &Entry::Moved(to), now)
    }
}

impl Board {
    /// Loads every card of a markdown board (`<board>/<state>/<id>.md`) in
    /// one transaction, around the file reads: all or nothing. Returns the
    /// number of cards.
    pub fn import(&mut self, board: &Path, now: &str) -> Result<usize, ImportError> {
        let mut files = Vec::new();
        for st in State::ALL {
            let dir = board.join(st.as_str());
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(ImportError::Io(e)),
            };
            for entry in entries {
                let path = entry.map_err(ImportError::Io)?.path();
                if path.extension().is_some_and(|e| e == "md") {
                    files.push((st, path));
                }
            }
        }
        files.sort_by(|a, b| a.1.cmp(&b.1));
        self.write(|w| {
            for (st, path) in &files {
                let shown = path.display().to_string();
                let bad = |problem: String| ImportError::Card {
                    path: shown.clone(),
                    problem,
                };
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| bad("file name is not UTF-8".to_owned()))?;
                let text = std::fs::read_to_string(path).map_err(ImportError::Io)?;
                let card = parse_card(&text);
                let cid = CardId::parse(id);
                let mut fields = Vec::new();
                for (k, v) in card.fields {
                    match k.as_str() {
                        "id" if v != id => {
                            return Err(bad(format!("id: {v} differs from the file name")));
                        }
                        "parent" if cid.stage.is_none() || v != cid.run => {
                            return Err(bad(format!("parent: {v} differs from the card id")));
                        }
                        "state" if State::parse(&v).is_none() => {
                            return Err(bad(format!("state: {v} is not a card state")));
                        }
                        "state" if State::parse(&v) != Some(*st) => {
                            return Err(bad(format!("state: {v} differs from the {st} directory")));
                        }
                        "id" | "parent" | "state" => {}
                        k if cid.stage.is_none() && RETIRED_FIELDS.contains(&k) => {}
                        k if cid.stage.is_some() && RETIRED_STAGE_FIELDS.contains(&k) => {}
                        _ => fields.push((k, v)),
                    }
                }
                match insert(w.conn(), id, *st, &fields, now) {
                    Ok(()) => {}
                    Err(Cause::Exists) => return Err(ImportError::Exists(id.to_owned())),
                    Err(Cause::Field(k)) => {
                        return Err(bad(format!("unknown frontmatter key {k}")));
                    }
                    Err(Cause::BadId) => {
                        return Err(bad(format!("{id} is not a card id: {SLUG_HINT}")));
                    }
                    Err(Cause::Sql(e)) => return Err(ImportError::Sql(e)),
                    // Insert looks no card up, logs no line and moves nothing.
                    Err(e @ (Cause::NoCard | Cause::Rejected(_) | Cause::Refused { .. })) => {
                        return Err(bad(e.to_string()));
                    }
                }
                for (at, body) in card.events {
                    if !valid_stamp(&at) {
                        return Err(bad(format!(
                            "log stamp {at} is not a stamp like 2026-01-02T14:02"
                        )));
                    }
                    let (name, parts) = vocab::parse(&body);
                    insert_event(w.conn(), id, &at, name, &parts, &body)?;
                }
            }
            Ok(files.len())
        })
    }
}

/// The board's reads and writes, one transaction each, for tests that
/// seed or inspect one card.
#[cfg(test)]
pub(crate) mod testing {
    use std::collections::HashSet;

    pub(crate) use super::*;

    pub(crate) fn state(db: &Board, id: &str) -> rusqlite::Result<Option<State>> {
        db.read(|r| r.state(id))
    }

    pub(crate) fn field(db: &Board, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
        db.read(|r| r.field(id, key))
    }

    pub(crate) fn fields(db: &Board, id: &str) -> rusqlite::Result<Vec<(String, String)>> {
        db.read(|r| r.fields(id))
    }

    pub(crate) fn events(db: &Board, id: &str, names: &[Name]) -> rusqlite::Result<Vec<Event>> {
        db.read(|r| r.events(id, names))
    }

    pub(crate) fn run_events(
        db: &Board,
        run: &str,
        names: &[Name],
    ) -> rusqlite::Result<Vec<Event>> {
        db.read(|r| r.run_events(run, names))
    }

    pub(crate) fn last_event(
        db: &Board,
        id: &str,
        names: &[Name],
    ) -> rusqlite::Result<Option<Event>> {
        db.read(|r| r.last_event(id, names))
    }

    pub(crate) fn last_value(db: &Board, id: &str, name: Name) -> rusqlite::Result<Option<String>> {
        db.read(|r| r.last_value(id, name))
    }

    pub(crate) fn last_logged(db: &Board, id: &str, key: &str) -> rusqlite::Result<Option<String>> {
        db.read(|r| r.last_logged(id, key))
    }

    pub(crate) fn pass_shas(db: &Board, id: &str) -> rusqlite::Result<Vec<String>> {
        db.read(|r| r.pass_shas(id))
    }

    pub(crate) fn verified_shas(db: &Board, id: &str) -> rusqlite::Result<Vec<String>> {
        db.read(|r| r.verified_shas(id))
    }

    pub(crate) fn last_pushed(db: &Board, run: &str) -> rusqlite::Result<Option<String>> {
        db.read(|r| r.last_pushed(run))
    }

    pub(crate) fn rebased_since_push(db: &Board, run: &str) -> rusqlite::Result<bool> {
        db.read(|r| r.rebased_since_push(run))
    }

    pub(crate) fn reworded_ids(db: &Board, run: &str) -> rusqlite::Result<HashSet<String>> {
        db.read(|r| r.reworded_ids(run))
    }

    pub(crate) fn log_lines(
        db: &Board,
        id: &str,
        event: Option<&str>,
    ) -> rusqlite::Result<Vec<(String, String)>> {
        db.read(|r| r.log_lines(id, event))
    }

    pub(crate) fn run_log_lines(
        db: &Board,
        run: &str,
        event: Option<&str>,
    ) -> rusqlite::Result<Vec<(String, String, String)>> {
        db.read(|r| r.run_log_lines(run, event))
    }

    pub(crate) fn stages(db: &Board, run: &str) -> rusqlite::Result<Vec<StageCard>> {
        db.read(|r| r.stages(run))
    }

    pub(crate) fn create(
        db: &mut Board,
        id: &str,
        state: State,
        fields: &[(String, String)],
        now: &str,
    ) -> Result<(), WriteError> {
        db.write(|w| w.create(id, state, fields, now))
    }

    pub(crate) fn create_all(
        db: &mut Board,
        cards: &[NewCard],
        now: &str,
    ) -> Result<(), WriteError> {
        db.write(|w| w.create_all(cards, now))
    }

    pub(crate) fn set_all(
        db: &mut Board,
        id: &str,
        fields: &[(String, String)],
    ) -> Result<(), WriteError> {
        db.write(|w| w.set_all(id, fields))
    }

    pub(crate) fn record(
        db: &mut Board,
        id: &str,
        entry: &Entry,
        now: &str,
    ) -> Result<(), WriteError> {
        db.write(|w| w.record(id, entry, now))
    }

    pub(crate) fn move_card(
        db: &mut Board,
        id: &str,
        to: State,
        now: &str,
        contains: &dyn Fn(&str, &str) -> bool,
    ) -> Result<(), WriteError> {
        db.write(|w| w.move_card(id, to, now, contains))
    }

    pub(crate) fn log_with_budget(
        db: &mut Board,
        id: &str,
        event: &str,
        args: &[String],
        now: &str,
        read_budget: usize,
        agent: bool,
    ) -> Result<(), WriteError> {
        db.write(|w| w.log_with_budget(id, event, args, now, read_budget, agent))
    }

    pub(crate) fn set(db: &mut Board, id: &str, key: &str, value: &str) -> Result<(), WriteError> {
        set_all(db, id, &[(key.to_owned(), value.to_owned())])
    }

    pub(crate) fn log(
        db: &mut Board,
        id: &str,
        event: &str,
        args: &[String],
        now: &str,
    ) -> Result<(), WriteError> {
        log_with_budget(db, id, event, args, now, vocab::READ_BUDGET, false)
    }

    pub(crate) fn event_args(
        db: &Board,
        event: i64,
    ) -> rusqlite::Result<Vec<(Option<String>, String)>> {
        db.read(|r| super::event_args(r.conn(), event))
    }

    /// [`super::insert_body`] on `db`.
    pub(crate) fn insert_body(db: &mut Board, id: &str, at: &str, body: &str) {
        super::insert_body(db.raw(), id, at, body);
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{
        create, event_args, events, field, fields, insert_body, last_event, last_logged,
        last_pushed, last_value, log, log_lines, move_card, pass_shas, rebased_since_push, record,
        reworded_ids, run_events, run_log_lines, set, stages, state, verified_shas,
    };
    use super::*;

    use crate::store::{Board, Build, Site};

    fn raw(s: &mut Board, card: &str, at: &str, body: &str) {
        insert_body(s, card, at, body);
    }

    #[test]
    fn ut_stamp_minutes() {
        assert_eq!(stamp_minutes("1970-01-01T00:00"), Some(0));
        assert_eq!(stamp_minutes("2026-10-17T00:00"), Some(20_743 * 1440));
        assert_eq!(stamp_minutes("2026-10-17T01:02"), Some(20_743 * 1440 + 62));
        assert_eq!(stamp_minutes("not a stamp"), None);
        for (y, m, d) in [(2024, 2, 29), (2000, 3, 1), (1999, 12, 31), (2026, 1, 1)] {
            let days = stamp_minutes(&format!("{y:04}-{m:02}-{d:02}T00:00")).unwrap() / 1440;
            assert_eq!(civil(days), (y, m, d));
        }
    }

    #[test]
    fn ut_slug_is_one_plain_path_segment() {
        for ok in [
            "demo",
            "add-backoff",
            "a_1",
            "7",
            "my.slug",
            &"x".repeat(SLUG_MAX),
        ] {
            assert!(valid_slug(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a..b",
            "a.",
            "a.lock",
            "-x",
            "_x",
            "a b",
            "fix.s2",
            "é",
            &"x".repeat(SLUG_MAX + 1),
        ] {
            assert!(!valid_slug(bad), "{bad}");
        }
        assert!(same_commit("abc1234", "abc1234def") && same_commit("abc1234def", "abc1234"));
        assert!(!same_commit("abc123", "abc1234def") && !same_commit("", "abc1234"));
        assert!(!same_commit("abc1234", "abc1235") && !same_commit("zzzzzzz", "zzzzzzz"));
        assert!(parse_card_id("demo.s3").is_ok());
        assert!(parse_card_id("../x.s3").is_err());
        let mut s = store();
        assert!(matches!(
            create(&mut s, "../x", State::Open, &[], "t"),
            Err(WriteError {
                cause: Cause::BadId,
                ..
            })
        ));
    }

    /// BO-E-018 — a stored `upstream` of a run card still prints, moves and
    /// is dumped.
    #[test]
    fn ut_a_stored_upstream_still_prints() {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        s.raw()
            .execute(
                "INSERT INTO card_fields (card, pos, key, value) VALUES ('r', 9, 'upstream', '[o/r#1]')",
                [],
            )
            .unwrap();
        set(&mut s, "r", "gate2", "2026-01-01").unwrap();
        move_card(&mut s, "r", State::InProgress, "t", &|_, _| true).unwrap();
        set(&mut s, "r", "branch", "b").unwrap();
        let shown = s.read(|r| r.show("r")).unwrap().unwrap();
        assert!(shown.contains("upstream: [o/r#1]"), "{shown}");
        assert_eq!(fields(&s, "r").unwrap()[0].0, "upstream");
        let dumped = s
            .read(|r| crate::card::dump::dump(r, Some("r"), &State::ALL, false))
            .unwrap();
        let json = serde_json::to_string(&dumped).unwrap();
        assert!(json.contains(r#""upstream":"[o/r#1]""#), "{json}");
    }

    /// BO-E-016 — a `worktree` value a stage card holds cannot be cleared.
    #[test]
    fn ut_a_stored_stage_worktree_stays() {
        let mut s = store();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        s.raw()
            .execute(
                "INSERT INTO card_fields (card, pos, key, value) VALUES ('r.s1', 9, 'worktree', 'w')",
                [],
            )
            .unwrap();
        let clear = [("worktree".to_owned(), String::new())];
        assert!(matches!(
            s.write(|w| w.set_all("r.s1", &clear)),
            Err(WriteError {
                cause: Cause::Field(k),
                ..
            }) if k == "worktree"
        ));
        assert_eq!(
            fields(&s, "r.s1").unwrap(),
            [("worktree".to_owned(), "w".to_owned())]
        );
    }

    #[test]
    fn ut_reworded_needs_origin_among_leading_keys() {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        raw(
            &mut s,
            "r",
            "t",
            "spec-delta MB-R-294 changed origin=user popup",
        );
        raw(
            &mut s,
            "r.s1",
            "t",
            "spec-delta MB-R-301 changed quote=\"a b\" origin=user box",
        );
        raw(
            &mut s,
            "r",
            "t",
            "spec-delta MB-R-302 changed popup origin=user",
        );
        raw(&mut s, "r", "t", "spec-delta MB-R-303 added origin=user");
        raw(
            &mut s,
            "r",
            "t",
            "note spec-delta MB-R-304 changed origin=user",
        );
        let mut ids: Vec<String> = reworded_ids(&s, "r").unwrap().into_iter().collect();
        ids.sort();
        assert_eq!(ids, ["MB-R-294", "MB-R-301"]);
    }

    /// `milestone` and `slice` are parent fields only a ferrule command sets.
    #[test]
    fn ut_milestone_and_slice_are_ferrule_only_parent_fields() {
        assert!(PARENT_FIELDS.contains(&"milestone") && PARENT_FIELDS.contains(&"slice"));
        assert_eq!(
            field_owner("milestone"),
            Some("ferrule issue post <slug> or ferrule run init <slug> --issue <n>")
        );
        assert_eq!(
            field_owner("slice"),
            Some("ferrule run init <slug> --issue <n>")
        );
    }

    #[test]
    fn ut_card_ids() {
        assert_eq!(CardId::parse("demo.s3").stage, Some("3"));
        assert_eq!(CardId::parse("demo.s3").run, "demo");
        assert_eq!(CardId::parse("demo").stage, None);
        assert_eq!(CardId::parse("my.slug").stage, None);
        assert_eq!(CardId::parse("a.stuff").stage, None);
        assert_eq!(CardId::parse("my.slug.s1").run, "my.slug");
        assert_eq!(CardId::parse("my.slug.s1").stage, Some("1"));
        assert_eq!(CardId::parse("r.s1x").stage, None);
        assert_eq!(CardId::parse("r.s1x").run, "r.s1x");
        assert_eq!(CardId::parse("r.s+1").stage, None);
        assert_eq!(CardId::parse("r.s99999999999").stage, None);
    }

    #[test]
    fn ut_civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_743), (2026, 10, 17));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn ut_list_values() {
        assert_eq!(list("[demo.s0, s2]"), ["demo.s0", "s2"]);
        assert!(list("[]").is_empty());
    }

    #[test]
    fn ut_parse_card_file() {
        let c = parse_card("---\nid: x\ntitle: a: b\n---\n2026-10-03T09:00 spawn agent=impl\n\n");
        assert_eq!(c.fields[1], ("title".into(), "a: b".into()));
        assert_eq!(
            c.events,
            [("2026-10-03T09:00".into(), "spawn agent=impl".into())]
        );
    }

    fn store() -> Board {
        Board::memory().unwrap()
    }

    #[test]
    fn ut_move_logs_and_rolls_back_together() {
        let mut s = store();
        let f = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        create(&mut s, "r", State::Open, &[f("gate2", "2026-10-03")], "t").unwrap();
        create(&mut s, "r.s1", State::Open, &[f("blocked-by", "[s0]")], "t").unwrap();
        create(&mut s, "r.s0", State::Done, &[], "t").unwrap();
        move_card(&mut s, "r", State::InProgress, "t1", &|_, _| false).unwrap();
        move_card(&mut s, "r.s1", State::InProgress, "t2", &|_, _| false).unwrap();
        assert_eq!(
            log_lines(&s, "r.s1", None).unwrap(),
            [("t2".into(), "moved=inprogress".into())]
        );
        let err = move_card(&mut s, "r.s1", State::Done, "t3", &|_, _| false).unwrap_err();
        assert!(matches!(
            err,
            WriteError {
                cause: Cause::Refused {
                    reason: Refusal::Transition,
                    ..
                },
                ..
            }
        ));
        assert_eq!(state(&s, "r.s1").unwrap(), Some(State::InProgress));
        assert_eq!(events(&s, "r.s1", &[]).unwrap().len(), 1);
    }

    /// The writes gate 2 makes, in one transaction.
    fn set_move_create(
        db: &mut Board,
        id: &str,
        fields: &[(String, String)],
        to: State,
        create: &[NewCard],
        now: &str,
    ) -> Result<(), WriteError> {
        db.write(|w| {
            w.set_all(id, fields)?;
            w.move_card(id, to, now, &|_, _| false)?;
            w.create_all(create, now)
        })
    }

    #[test]
    fn ut_a_refused_move_writes_no_field_and_no_card() {
        let mut s = store();
        let f = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        create(&mut s, "r", State::Done, &[f("issue", "12")], "t").unwrap();
        let card = NewCard {
            id: "r.s0".to_owned(),
            state: State::Open,
            fields: vec![f("title", "Land spec")],
            log: Vec::new(),
        };
        let set = [f("gate2", "2026-10-03"), f("branch", "feat/r")];
        let err = set_move_create(
            &mut s,
            "r",
            &set,
            State::InProgress,
            std::slice::from_ref(&card),
            "t1",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            WriteError {
                card,
                cause: Cause::Refused {
                    reason: Refusal::Transition,
                    ..
                },
            } if card == "r"
        ));
        assert_eq!(fields(&s, "r").unwrap(), [f("issue", "12")]);
        assert!(stages(&s, "r").unwrap().is_empty());
        assert!(events(&s, "r", &[]).unwrap().is_empty());

        // From open, the gate2 written in the same transaction lets it move.
        create(&mut s, "q", State::Open, &[], "t").unwrap();
        let card = NewCard {
            id: "q.s0".to_owned(),
            ..card
        };
        set_move_create(&mut s, "q", &set, State::InProgress, &[card], "t1").unwrap();
        assert_eq!(state(&s, "q").unwrap(), Some(State::InProgress));
        assert_eq!(
            field(&s, "q", "gate2").unwrap().as_deref(),
            Some("2026-10-03")
        );
        assert_eq!(stages(&s, "q").unwrap().len(), 1);
    }

    /// Pins that a refused card of `create_all` leaves none of the batch,
    /// and that `remove` deletes one card.
    #[test]
    fn ut_create_all_is_one_write() {
        let mut db = crate::store::Board::memory().unwrap();
        let card = |id: &str| NewCard {
            id: id.to_owned(),
            state: State::Open,
            fields: Vec::new(),
            log: Vec::new(),
        };
        db.write(|w| w.create("r.s1", State::Open, &[], "t"))
            .unwrap();
        let err = db
            .write(|w| w.create_all(&[card("r.s0"), card("r.s1")], "t"))
            .unwrap_err();
        assert!(matches!(
            err,
            WriteError { card, cause: Cause::Exists } if card == "r.s1"
        ));
        assert_eq!(db.read(|r| r.state("r.s0")).unwrap(), None);
        db.write(|w| {
            w.create_all(&[card("r.s0")], "t")?;
            w.remove("r.s1")?;
            Ok::<_, WriteError>(())
        })
        .unwrap();
        assert_eq!(db.read(|r| r.state("r.s0")).unwrap(), Some(State::Open));
        assert_eq!(db.read(|r| r.state("r.s1")).unwrap(), None);
    }

    /// BO-R-010 — a long `test-replaced` line is appended in full; any other long line is refused for its length.
    #[test]
    fn ut_append_exempts_only_test_replaced_from_the_length_limit() {
        let mut s = store();
        let now = "2026-10-05T09:00";
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        create(&mut s, "r.s1", State::InProgress, &[], "t").unwrap();
        let (old, new) = ("o".repeat(100), "n".repeat(100));
        log(
            &mut s,
            "r.s1",
            "test-replaced",
            &[format!("old={old}"), format!("new={new}")],
            now,
        )
        .unwrap();
        let body: String = s
            .raw()
            .query_row(
                "SELECT body FROM events WHERE name = 'test-replaced'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(body.contains(&old) && body.contains(&new), "{body}");

        let text = |n: usize| vec!["--".to_owned(), "x".repeat(n)];
        log(&mut s, "r.s1", "stopped", &text(135), now).unwrap();
        let Err(WriteError {
            cause: Cause::Rejected(r),
            ..
        }) = log(&mut s, "r.s1", "stopped", &text(136), now)
        else {
            panic!("a 161-character line is refused");
        };
        assert_eq!(r.reason, vocab::Reason::Length);
        let n: i64 = s
            .raw()
            .query_row(
                "SELECT count(*) FROM events WHERE name = 'stopped'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn ut_log_stores_args_and_text_apart() {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        let a = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        log(&mut s, "r", "stop", &a("gate=gate2 kind=approval"), "t").unwrap();
        let reason = vec!["user=dl".to_owned(), "reason=a b".to_owned()];
        log(&mut s, "r.s1", "files+=src/x.rs", &reason, "t").unwrap();
        log(&mut s, "r.s1", "note", &a("-- then commit=zzz"), "t").unwrap();
        let rows: Vec<(i64, String, Option<String>, Option<String>)> = s
            .raw()
            .prepare("SELECT id, body, value, text FROM events ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let kv = |k: &str, v: &str| (Some(k.to_owned()), v.to_owned());

        assert_eq!(rows[0].1, "stop kind=approval gate=gate2");
        assert_eq!(
            event_args(&s, rows[0].0).unwrap(),
            [kv("kind", "approval"), kv("gate", "gate2")]
        );
        assert_eq!(rows[1].1, "files+=src/x.rs user=dl reason=\"a b\"");
        assert_eq!(rows[1].2.as_deref(), Some("src/x.rs"));
        assert_eq!(
            event_args(&s, rows[1].0).unwrap(),
            [kv("user", "dl"), kv("reason", "a b")]
        );
        assert_eq!(rows[2].3.as_deref(), Some("then commit=zzz"));
        assert!(event_args(&s, rows[2].0).unwrap().is_empty());
    }

    #[test]
    fn ut_note_text_is_no_evidence() {
        let mut s = store();
        let gate2 = [("gate2".to_owned(), "2026-10-03".to_owned())];
        create(&mut s, "r", State::InProgress, &gate2, "t").unwrap();
        create(&mut s, "r.s1", State::InReview, &[], "t").unwrap();
        let a = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        log(&mut s, "r.s1", "commit=abc1234", &[], "t").unwrap();
        log(
            &mut s,
            "r",
            "note",
            &a("-- saw gauntlet=pass sha=abc1234"),
            "t",
        )
        .unwrap();
        log(&mut s, "r.s1", "note", &a("-- then commit=zzz"), "t").unwrap();

        assert!(pass_shas(&s, "r").unwrap().is_empty());
        assert_eq!(
            last_logged(&s, "r.s1", "commit").unwrap().as_deref(),
            Some("abc1234")
        );
        assert!(matches!(
            move_card(&mut s, "r.s1", State::Done, "t", &|_, _| false),
            Err(WriteError {
                cause: Cause::Refused {
                    reason: Refusal::Unverified,
                    ..
                },
                ..
            })
        ));
        log(&mut s, "r", "gauntlet=pass", &a("sha=abc1234"), "t").unwrap();
        assert_eq!(pass_shas(&s, "r").unwrap(), ["abc1234"]);
        move_card(&mut s, "r.s1", State::Done, "t", &|_, _| false).unwrap();
    }

    /// A run `r` with stage `r.s1` in review at commit `abc1234`.
    fn review_store() -> Board {
        let mut s = store();
        let gate2 = [("gate2".to_owned(), "2026-10-03".to_owned())];
        create(&mut s, "r", State::InProgress, &gate2, "t").unwrap();
        create(&mut s, "r.s1", State::InReview, &[], "t").unwrap();
        log(&mut s, "r.s1", "commit=abc1234", &[], "t").unwrap();
        s
    }

    /// GW-R-102 — a commit contained in a pushed sha moves to done.
    #[test]
    fn ut_done_move_accepts_a_commit_contained_in_a_pushed_sha() {
        let mut s = review_store();
        log(&mut s, "r", "pushed=def5678", &[], "t").unwrap();
        let contains = |c: &str, h: &str| (c, h) == ("abc1234", "def5678");
        move_card(&mut s, "r.s1", State::Done, "t", &contains).unwrap();
        assert_eq!(state(&s, "r.s1").unwrap(), Some(State::Done));
    }

    /// GW-R-101 — a commit no verified sha contains is refused, naming it.
    #[test]
    fn ut_done_move_refuses_a_commit_no_verified_sha_contains() {
        let mut s = review_store();
        log(&mut s, "r", "pushed=def5678", &[], "t").unwrap();
        let err = move_card(&mut s, "r.s1", State::Done, "t", &|_, _| false).unwrap_err();
        assert!(matches!(
            err,
            WriteError {
                cause: Cause::Refused {
                    reason: Refusal::Unverified,
                    commit: Some(ref c),
                    ..
                },
                ..
            } if c == "abc1234"
        ));
    }

    /// GW-R-103 — a sha logged before the last rebase never verifies.
    #[test]
    fn ut_done_move_ignores_shas_before_the_last_rebase() {
        let mut s = review_store();
        let a = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        log(&mut s, "r", "pushed=def5678", &[], "t").unwrap();
        log(
            &mut s,
            "r",
            "rebase=111aaaa",
            &a("base=222bbbb from=def5678"),
            "t",
        )
        .unwrap();
        let err = move_card(&mut s, "r.s1", State::Done, "t", &|_, _| true).unwrap_err();
        assert!(matches!(
            err,
            WriteError {
                cause: Cause::Refused {
                    reason: Refusal::Unverified,
                    ..
                },
                ..
            }
        ));
    }

    /// GW-E-036 — ancestry is asked of the logged sha, no remote lookup.
    #[test]
    fn ut_done_move_asks_ancestry_of_the_logged_sha() {
        let mut s = review_store();
        log(&mut s, "r", "pushed=def5678", &[], "t").unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let contains = |c: &str, h: &str| {
            asked.borrow_mut().push((c.to_owned(), h.to_owned()));
            true
        };
        move_card(&mut s, "r.s1", State::Done, "t", &contains).unwrap();
        assert_eq!(
            *asked.borrow(),
            [("abc1234".to_owned(), "def5678".to_owned())]
        );
    }

    /// GW-E-040 — a sha equal to the commit verifies without asking git.
    #[test]
    fn ut_done_move_verifies_an_equal_sha_without_asking() {
        let mut s = review_store();
        log(&mut s, "r", "pushed=abc1234", &[], "t").unwrap();
        let contains = |_: &str, _: &str| -> bool { panic!("asked") };
        move_card(&mut s, "r.s1", State::Done, "t", &contains).unwrap();
        assert_eq!(state(&s, "r.s1").unwrap(), Some(State::Done));
    }

    fn run_card() -> Board {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        s
    }

    /// GW-R-045 — only passes logged after the run's last `rebase=` count.
    #[test]
    fn ut_pass_shas_skips_passes_before_the_last_rebase() {
        let mut s = run_card();
        raw(&mut s, "r", "t1", "gauntlet=pass cov=? sha=aaa1111");
        raw(
            &mut s,
            "r",
            "t2",
            "rebase=xxx2222 base=origin/main from=aaa1111",
        );
        raw(&mut s, "r", "t3", "gauntlet=pass cov=? sha=bbb2222");
        assert_eq!(pass_shas(&s, "r").unwrap(), ["bbb2222"]);
        raw(&mut s, "r", "t4", "rebase=yyy3333");
        assert!(pass_shas(&s, "r").unwrap().is_empty());
    }

    fn pr_run_card() -> Board {
        let mut s = store();
        let pr = [("pr".to_owned(), "34".to_owned())];
        create(&mut s, "r", State::Open, &pr, "t").unwrap();
        s
    }

    /// The last pushed head survives a later fail and a rebase.
    #[test]
    fn ut_last_pushed_reads_the_last_pass_across_rebases() {
        let mut s = pr_run_card();
        assert_eq!(last_pushed(&s, "r").unwrap(), None);
        raw(&mut s, "r", "t1", "gauntlet=pass cov=? sha=aaa1111");
        raw(&mut s, "r", "t2", "rebase=xxx2222");
        raw(&mut s, "r", "t3", "gauntlet=fail reason=x");
        assert_eq!(last_pushed(&s, "r").unwrap().as_deref(), Some("aaa1111"));
    }

    /// A push and a pass logged after the last `rebase=` both verify a
    /// commit; those before it do not.
    #[test]
    fn ut_verified_shas_take_pushes_and_passes_after_the_last_rebase() {
        let mut s = run_card();
        raw(&mut s, "r", "t1", "pushed=aaa1111");
        raw(&mut s, "r", "t2", "gauntlet=pass cov=? sha=bbb2222");
        assert_eq!(verified_shas(&s, "r").unwrap(), ["aaa1111", "bbb2222"]);
        raw(&mut s, "r", "t3", "rebase=xxx3333");
        assert!(verified_shas(&s, "r").unwrap().is_empty());
        raw(&mut s, "r", "t4", "pushed=ccc4444");
        raw(&mut s, "r", "t5", "gauntlet=fail sha=ddd5555");
        assert_eq!(verified_shas(&s, "r").unwrap(), ["ccc4444"]);
    }

    /// The newest `pushed=` wins over a newer `gauntlet=pass`.
    #[test]
    fn ut_last_pushed_prefers_pushed() {
        let mut s = run_card();
        raw(&mut s, "r", "t1", "pushed=aaa1111");
        raw(&mut s, "r", "t2", "gauntlet=pass cov=? sha=bbb2222");
        assert_eq!(last_pushed(&s, "r").unwrap().as_deref(), Some("aaa1111"));
    }

    /// GW-R-050 — with a `pushed=` on the card a later `gauntlet=pass` does
    /// not end a rebase's need to force.
    #[test]
    fn ut_rebased_since_push_ignores_a_later_pass_when_pushed_exists() {
        let mut s = run_card();
        raw(&mut s, "r", "t1", "pushed=aaa1111");
        raw(&mut s, "r", "t2", "rebase=xxx2222");
        raw(&mut s, "r", "t3", "gauntlet=pass cov=? sha=bbb2222");
        assert!(rebased_since_push(&s, "r").unwrap());
        raw(&mut s, "r", "t4", "pushed=ccc3333");
        assert!(!rebased_since_push(&s, "r").unwrap());
    }

    /// A run never pushed, with a pass but no `pr`, takes no lease: nothing
    /// to force and no head pushed.
    #[test]
    fn ut_a_gauntlet_pass_alone_is_no_push() {
        let mut s = run_card();
        raw(&mut s, "r", "t1", "gauntlet=pass cov=? sha=aaa1111");
        raw(&mut s, "r", "t2", "rebase=xxx2222");
        assert!(!rebased_since_push(&s, "r").unwrap());
        assert_eq!(last_pushed(&s, "r").unwrap(), None);
    }

    /// A rebase counts as unpushed until a later pass.
    #[test]
    fn ut_rebased_since_push_compares_the_last_rebase_and_pass() {
        let mut s = pr_run_card();
        assert!(!rebased_since_push(&s, "r").unwrap());
        raw(&mut s, "r", "t1", "gauntlet=pass cov=? sha=aaa1111");
        assert!(!rebased_since_push(&s, "r").unwrap());
        raw(&mut s, "r", "t2", "rebase=xxx2222");
        assert!(rebased_since_push(&s, "r").unwrap());
        raw(&mut s, "r", "t3", "gauntlet=pass cov=? sha=bbb2222");
        assert!(!rebased_since_push(&s, "r").unwrap());
        raw(&mut s, "r", "t4", "rebase=yyy3333");
        assert!(rebased_since_push(&s, "r").unwrap());
    }

    #[test]
    fn ut_readers_take_args_by_key_unquoted() {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        let reason = vec!["reason=a b".to_owned(), "user=dl".to_owned()];
        log(&mut s, "r.s1", "files+=src/x.rs", &reason, "t").unwrap();
        raw(&mut s, "r", "t", "stop gate=gate4 kind=approval");

        assert_eq!(
            last_logged(&s, "r.s1", "reason").unwrap().as_deref(),
            Some("a b")
        );
        let files = last_event(&s, "r.s1", &[]).unwrap().unwrap();
        assert_eq!(
            (files.value.as_deref(), files.arg("user")),
            (Some("src/x.rs"), Some("dl"))
        );
        let stop = last_event(&s, "r", &[Name::Stop]).unwrap().unwrap();
        assert_eq!(
            stop.typed(),
            Typed::Stop {
                kind: Some("approval"),
                gate: Some("gate4"),
                agent: None,
                count: None,
                user: None
            }
        );
        assert_eq!(last_event(&s, "r", &[Name::ReplanApproved]).unwrap(), None);
    }

    #[test]
    fn ut_latest_in_a_minute_is_the_last_logged() {
        let mut s = store();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        let note = |t: &str| vec!["--".to_owned(), t.to_owned()];
        let at = "2026-10-04T11:50";
        log(&mut s, "r.s1", "note", &note("first"), at).unwrap();
        log(&mut s, "r", "note", &note("second"), at).unwrap();
        log(&mut s, "r", "ci=1", &[], at).unwrap();
        log(&mut s, "r", "ci=0", &[], at).unwrap();

        let run: Vec<String> = run_events(&s, "r", &[])
            .unwrap()
            .into_iter()
            .filter_map(|e| e.text)
            .collect();
        assert_eq!(run, ["first", "second"]);
        assert_eq!(
            run_log_lines(&s, "r", None).unwrap().pop().unwrap().2,
            "ci=0"
        );
        assert_eq!(last_value(&s, "r", Name::Ci).unwrap().as_deref(), Some("0"));
        assert_eq!(log_lines(&s, "r", Some("ci")).unwrap().len(), 2);
    }

    #[test]
    fn ut_a_stamp_is_year_to_minute() {
        assert!(valid_stamp("2026-10-05T09:00"));
        for bad in [
            "",
            "t",
            "2026-10-05",
            "2026-10-05 09:00",
            "2026-10-05T09:00:00",
            "2026-13-05T09:00",
            "2026-10-05T24:00",
            "2026-10-05T09:60",
            "2026-1a-05T09:00",
        ] {
            assert!(!valid_stamp(bad), "{bad}");
        }
    }

    #[test]
    fn ut_two_writers_at_once_lose_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let site = Site::new(root.clone(), root, Build::Release);
        let mut s = Board::create(&site).unwrap();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        let writers: Vec<_> = (0..2)
            .map(|w| {
                let site = site.clone();
                std::thread::spawn(move || {
                    let mut s = Board::create(&site).unwrap();
                    for i in 0..50 {
                        let text = vec!["--".to_owned(), format!("w{w} n{i}")];
                        log(&mut s, "r", "note", &text, "t").unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert_eq!(events(&s, "r", &[]).unwrap().len(), 100);
    }

    /// BO-R-029 — a rejected `moved=` line has no refusal, so no command
    /// reports it as a refused move or a missing card.
    #[test]
    fn ut_rejected_line_is_no_missing_card() {
        let mut s = Board::memory().unwrap();
        create(&mut s, "r.s1", State::Open, &[], "t").unwrap();
        let late = "2026-10-05T09:00".repeat(12);
        let e = move_card(&mut s, "r.s1", State::InProgress, &late, &|_, _| false).unwrap_err();
        assert!(e.to_string().contains("reason=length"), "{e}");
        assert_eq!(e.move_refusal(State::InProgress), None);
    }

    /// BO-R-029 — a rejected line says that the log refused it. A missing
    /// card names the card, and a database failure names none.
    #[test]
    fn ut_write_error_texts() {
        let mut s = Board::memory().unwrap();
        create(&mut s, "r", State::Open, &[], "t").unwrap();
        let late = "2026-10-05T09:00".repeat(12);
        let e = record(&mut s, "r", &Entry::Abandoned, &late).unwrap_err();
        assert!(
            e.to_string().starts_with("the log refused its own line: "),
            "{e}"
        );
        let e = record(&mut s, "demo", &Entry::Abandoned, "t").unwrap_err();
        assert_eq!(e.to_string(), "card demo: no such card");
        let e = WriteError::from(rusqlite::Error::QueryReturnedNoRows);
        assert_eq!(
            e.to_string(),
            format!("state database: {}", rusqlite::Error::QueryReturnedNoRows)
        );
        assert!(e.card.is_empty());
    }
}
