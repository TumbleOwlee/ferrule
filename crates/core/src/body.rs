//! The tracking issue's and the pull request's bodies, assembled from a
//! run's artifacts and cards. The issue holds what the user gets. The PR
//! holds how it is built. Line 1 of either is `# <title>`.
//!
//! Neither body may name a stage (`s3`) or an agent in its visible text:
//! that is workflow vocabulary a reader of the issue never sees.

use crate::artifacts::Artifact;
use crate::run::record::{RunKind, RunRecord};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::card::board::{self, State};
use crate::card::typed::{Change, Name, Typed};
use crate::issue::request;
use crate::project::Layout;
use crate::refusal::{Exit, Refusal};
use crate::run::tier::Tier;
use crate::spec::{
    self,
    diff::{Part, Render, SpecDiff},
};
use crate::stage_list::{self, StageLine, Status, Word};
use crate::store::Reader;
use crate::{artifacts, git, install, markdown, remote};

/// Why a body was not assembled.
#[derive(Debug)]
pub enum Error {
    /// An artifact the body needs is absent.
    Missing(PathBuf),
    /// slices.md has no such slice.
    NoSlice(u32),
    /// The visible text names a stage or an agent: the token found.
    StageRef(String),
    /// `pr.md` has no `## Merge risk` section, or an empty one.
    NoMergeRisk,
    /// Nothing to print.
    Empty,
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl Error {
    /// The `<verb>=refused` line: `stage-ref` (exit 3) for a body that
    /// names a stage or an agent, `no-merge-risk` (exit 3) for a `pr.md`
    /// without its merge risk, `missing` or `no-slice` for an input it
    /// lacks. `None` for an empty body and the state database.
    #[must_use]
    pub fn refusal(&self, verb: &'static str) -> Option<Refusal> {
        match self {
            Error::StageRef(t) => Some(
                Refusal::new(verb, "stage-ref")
                    .field("stage-ref", t)
                    .hint("reword the source text so it names no stage or agent")
                    .exit(Exit::Content),
            ),
            Error::Missing(p) => Some(
                Refusal::new(verb, "missing")
                    .field(
                        "file",
                        p.file_name().unwrap_or(p.as_os_str()).to_string_lossy(),
                    )
                    .hint("write the run artifact first; `ferrule prompt render` names it"),
            ),
            Error::NoSlice(n) => Some(
                Refusal::new(verb, "no-slice")
                    .field("slice", n)
                    .hint("name a slice slices.md lists"),
            ),
            Error::NoMergeRisk => Some(
                Refusal::new(verb, "no-merge-risk")
                    .hint("add a `## Merge risk` section to pr.md: how to roll the change back and what it could break")
                    .exit(Exit::Content),
            ),
            Error::Empty | Error::Sql(_) => None,
        }
    }

    /// The refusal of a body whose text the rules reject. `None` for every
    /// other failure.
    pub(crate) fn text_refusal(&self, verb: &'static str) -> Option<Refusal> {
        match self {
            Error::StageRef(_) | Error::NoMergeRisk => self.refusal(verb),
            Error::Missing(_) | Error::NoSlice(_) | Error::Empty | Error::Sql(_) => None,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "{} is missing", p.display()),
            Error::NoSlice(n) => write!(f, "slices.md has no slice {n}"),
            Error::StageRef(t) => write!(f, "the text names a stage or an agent: {t}"),
            Error::NoMergeRisk => f.write_str("pr.md has no merge risk section"),
            Error::Empty => f.write_str("nothing to print"),
            Error::Sql(e) => write!(f, "state database: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sql(e) => Some(e),
            Error::Missing(_)
            | Error::NoSlice(_)
            | Error::StageRef(_)
            | Error::NoMergeRisk
            | Error::Empty => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

/// The names a PR or issue text may not say: every installed agent and
/// the orchestrator.
fn banned_names() -> impl Iterator<Item = String> {
    install::agent_names().chain(["orchestrator".to_owned()])
}

/// `s` when its trimmed content is a whole stage id or an agent name.
fn bare(s: &str) -> Option<String> {
    let t = s.trim();
    if stage_word(t).as_deref() == Some(t) {
        return Some(t.to_owned());
    }
    let lower = t.to_ascii_lowercase();
    banned_names().any(|a| a == lower).then_some(lower)
}

/// The agent name that comes first in `line` as a whole word.
fn agent_word(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    banned_names()
        .filter_map(|a| {
            let at = lower.match_indices(&a).map(|(i, _)| i).find(|&i| {
                (i == 0 || !is_word(b[i - 1])) && b.get(i + a.len()).is_none_or(|&c| !is_word(c))
            })?;
            Some((at, a))
        })
        .min()
        .map(|(_, a)| a)
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `text` without its "Original request" blocks.
fn without_request(text: &str) -> String {
    let mut kept: Vec<&str> = markdown::lines(text).collect();
    loop {
        let rest = kept.join("\n");
        let Some(start) = markdown::classified(&rest).position(|l| {
            !l.fenced
                && l.text
                    .starts_with("<details><summary>Original request</summary>")
        }) else {
            return rest;
        };
        let end = start + 1 + request::block_end(&kept[start + 1..]);
        kept.drain(start..kept.len().min(end + 1));
    }
}

/// The first stage id or agent name in the visible text. HTML comments, the
/// original request, and code (spans and fenced blocks) are not scanned,
/// except code whose whole content is a bare stage id or agent name.
#[must_use]
pub fn stage_ref(text: &str) -> Option<String> {
    let mut block: Option<String> = None;
    for line in markdown::classified(&without_request(text)) {
        if line.fenced {
            if line.delimiter {
                if let Some(buf) = block.take() {
                    if let Some(t) = bare(&buf) {
                        return Some(t);
                    }
                } else {
                    block = Some(String::new());
                }
            } else if let Some(buf) = block.as_mut() {
                buf.push_str(line.text);
                buf.push('\n');
            }
            continue;
        }
        let line = line.text;
        let visible = visible(line);
        if let Some(t) = stage_word(&visible) {
            return Some(t);
        }
        if let Some(agent) = agent_word(&visible) {
            return Some(agent);
        }
    }
    block.and_then(|buf| bare(&buf))
}

/// The line without HTML comments and without code spans, except a span
/// whose whole content is a bare stage id or agent name.
fn visible(line: &str) -> String {
    let mut s = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("<!--") {
        s.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
    }
    s.push_str(rest);
    let mut out = String::new();
    for (i, seg) in s.split('`').enumerate() {
        if i % 2 == 0 || bare(seg).is_some() {
            out.push_str(seg);
            out.push(' ');
        }
    }
    out
}

/// `s<digits>` as a whole word.
fn stage_word(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] != b's' || (i > 0 && is_word(b[i - 1])) {
            continue;
        }
        let d = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && b.get(i + 1 + d).is_none_or(|&c| !is_word(c)) {
            return Some(line[i..=i + d].to_owned());
        }
    }
    None
}

/// Text without its trailing blank lines, ending in one newline.
fn trim_end(text: &str) -> String {
    let t = text.trim_end_matches('\n');
    if t.is_empty() {
        String::new()
    } else {
        format!("{t}\n")
    }
}

fn finish(text: &str) -> Result<String, Error> {
    let out = trim_end(text);
    if out.is_empty() {
        return Err(Error::Empty);
    }
    if let Some(t) = stage_ref(&out) {
        return Err(Error::StageRef(t));
    }
    Ok(out)
}

/// The run's artifacts and run card.
struct Ctx<'a> {
    r: &'a Reader<'a>,
    run: RunRecord<'a>,
    slug: &'a str,
}

impl Ctx<'_> {
    fn read(&self, a: Artifact) -> Option<String> {
        self.run.artifacts().text(a)
    }

    fn need(&self, a: Artifact) -> Result<String, Error> {
        self.run.artifacts().need(a).map_err(Error::Missing)
    }

    fn field(&self, key: &str) -> Result<Option<String>, Error> {
        Ok(self.run.text(key)?)
    }

    fn spec(&self) -> Option<SpecDiff> {
        self.run.artifacts().brief()
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}

/// `[71, -, KEY-3]` → its n-th item, 1-based, as a body cites it (`#71`,
/// `KEY-3`). `None` for `-`.
fn nth(list: Option<&str>, n: usize) -> Option<String> {
    remote::slots(list)
        .get(n.checked_sub(1)?)
        .cloned()
        .flatten()
        .map(|r| r.cite())
}

/// An issue.md section's lines without blanks, under its heading.
fn section(issue: &str, name: &str) -> String {
    let body: Vec<&str> = md_section(issue, name)
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect();
    if body.is_empty() {
        String::new()
    } else {
        format!("## {name}\n{}\n\n", body.join("\n"))
    }
}

fn render(diff: &SpecDiff, part: Part, only: Option<Vec<String>>) -> String {
    spec::diff::render(
        diff,
        part,
        &Render {
            only,
            first: false,
            issue_ids: None,
        },
    )
}

/// `Decide:` line, the summary's component table, the public surface.
fn surface(summary: &str) -> Vec<String> {
    artifacts::list(summary, "Public surface:")
        .iter()
        .map(|it| format!("- {}", it.text))
        .collect()
}

fn decide(summary: &str) -> &str {
    summary
        .lines()
        .find_map(|l| l.strip_prefix("Decide: "))
        .unwrap_or("")
}

/// The lines under every `## <name>` heading, up to the next heading of
/// the same or a shallower level. Headings in fenced blocks are text.
fn md_section<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let heading = format!("## {name}");
    markdown::section_lines(text, &heading, markdown::Match::Exact)
        .into_iter()
        .filter(|l| *l != heading)
        .collect()
}

/// Where an issue's milestone and relationships live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metadata {
    /// The tracker carries milestone and relationships.
    Native,
    /// Today's marker line, title prefix and slice list.
    Prose,
}

/// The tracking issue's body, or slice `slice`'s own issue.
///
/// # Errors
/// A missing artifact, an unknown slice, a stage or agent name in the text,
/// or an empty body.
pub fn issue(
    r: &Reader<'_>,
    layout: &Layout,
    slug: &str,
    slice: Option<u32>,
    metadata: Metadata,
) -> Result<String, Error> {
    let c = Ctx {
        r,
        run: r.run(layout, slug),
        slug,
    };
    let issue = c.need(Artifact::Issue)?;
    let text = match slice {
        Some(n) => slice_issue(&c, &issue, n, metadata)?,
        None => run_issue(&c, &issue, metadata)?,
    };
    finish(&text)
}

fn slice_issue(c: &Ctx, issue: &str, n: u32, metadata: Metadata) -> Result<String, Error> {
    let all = c.run.artifacts().slices().map_err(Error::Missing)?;
    let Some(s) = all.iter().find(|s| s.n == n) else {
        return Err(Error::NoSlice(n));
    };
    let mut out = match metadata {
        Metadata::Native => format!("# {}\n\n", s.title),
        Metadata::Prose => format!("{}: {}\n\n", first_line(issue), s.title),
    };
    let slices_field = c.field("slices")?;
    let deps: Vec<String> = s
        .get("Depends on")
        .split(',')
        .map(str::trim)
        .filter(|d| !d.is_empty() && *d != "none")
        .map(|d| {
            let num = d.parse().ok().and_then(|i| nth(slices_field.as_deref(), i));
            num.unwrap_or_else(|| format!("slice {d}"))
        })
        .collect();
    let deps = if deps.is_empty() {
        "none".to_owned()
    } else {
        deps.join(", ")
    };
    if metadata == Metadata::Prose {
        let _ = write!(
            out,
            "{} · **Slice** {n} of {} · **Depends on** {deps}\n\n",
            request::epic_mark(c.run.issue()?.as_ref()),
            all.len()
        );
    }
    let _ = write!(out, "## Goal\n{}\n\n", s.get("Goal"));
    let only: Vec<String> = format!("{} {}", s.get("Scenarios"), s.get("Entries"))
        .split([',', ' '])
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(diff) = c.spec() {
        let only = Some(only).filter(|o| !o.is_empty());
        out.push_str(&render(&diff, Part::Requirements, only.clone()));
        out.push_str(&render(&diff, Part::Scenarios, only));
    }
    Ok(out)
}

fn run_issue(c: &Ctx, issue: &str, metadata: Metadata) -> Result<String, Error> {
    let kind = c.run.kind()?;
    let mut out = format!("{}\n\n", first_line(issue));
    if metadata == Metadata::Prose
        && kind == RunKind::Slice
        && let Some(line) = c.read(Artifact::SliceLine).filter(|t| !t.is_empty())
    {
        let _ = write!(out, "{}\n\n", first_line(&line));
    }
    out.push_str(&section(issue, "Goal"));
    if let Some(diff) = c.spec() {
        out.push_str(&render(&diff, Part::Requirements, None));
        out.push_str(&render(&diff, Part::Scenarios, None));
    }
    out.push_str(&section(issue, "Out of scope"));
    if kind == RunKind::Epic {
        epic_parts(c, &mut out, metadata)?;
    }
    if let Some(req) = c.read(Artifact::Request).filter(|t| !t.is_empty()) {
        let _ = write!(
            out,
            "<details><summary>Original request</summary>\n\n{}{}</details>\n",
            req,
            if req.ends_with('\n') { "" } else { "\n" }
        );
    }
    Ok(out)
}

fn epic_parts(c: &Ctx, out: &mut String, metadata: Metadata) -> Result<(), Error> {
    if let Some(summary) = c.read(Artifact::ArchitectureSummary) {
        let _ = write!(out, "## Architecture\n{}\n\n", decide(&summary));
        for l in summary.lines().filter(|l| l.starts_with('|')) {
            let _ = writeln!(out, "{l}");
        }
        out.push('\n');
        let surface = surface(&summary);
        if !surface.is_empty() {
            let _ = write!(out, "Public surface:\n{}\n\n", surface.join("\n"));
        }
        if let Some(arch) = c.read(Artifact::Architecture) {
            out.push_str("### Interfaces\n");
            for l in md_section(&arch, "Interfaces") {
                match l.strip_prefix("### ") {
                    Some(r) => {
                        let _ = writeln!(out, "#### {r}");
                    }
                    None => {
                        let _ = writeln!(out, "{l}");
                    }
                }
            }
        }
    }
    if metadata == Metadata::Prose
        && let Ok(all) = c.run.artifacts().slices()
    {
        let slices_field = c.field("slices")?;
        out.push_str("## Slices\n");
        for s in all {
            let link = nth(slices_field.as_deref(), s.n as usize)
                .unwrap_or_else(|| "not filed yet".to_owned());
            let _ = writeln!(out, "- [ ] **Slice {}: {}** — {link}", s.n, s.title);
            let _ = writeln!(out, "  - {}", s.get("Goal"));
            let _ = writeln!(out, "  - depends on: {}", s.get("Depends on"));
        }
        out.push('\n');
    }
    Ok(())
}

/// The PR body's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Until `ferrule pr publish`: progress, rendered again on every body
    /// sync.
    Draft,
    /// From `ferrule pr publish` on, from pr.md. Rendered again on every
    /// body sync.
    Full,
}

/// An assembled PR body: its title and its sections in order.
#[derive(Debug)]
pub struct PrBody {
    /// The PR's title, without `# `.
    pub title: String,
    sections: Vec<Section>,
    /// The tracking issue as the body cites it, `#71` or `KEY-3`.
    #[expect(dead_code, reason = "read when a body is shortened")]
    issue: Option<String>,
    /// `ferrule pr body <slug> draft` or `full`.
    #[expect(dead_code, reason = "read when a body is shortened")]
    command: String,
}

impl PrBody {
    /// `# <title>` and every section in full: what `ferrule pr body` prints.
    #[must_use]
    pub fn complete(&self) -> String {
        let mut out = format!("# {}\n\n", self.title);
        for s in &self.sections {
            out.push_str(&s.text);
        }
        trim_end(&out)
    }
}

#[derive(Debug)]
struct Section {
    /// Heading, content and trailing blank line.
    text: String,
    /// Also decides which source the section's line names.
    #[expect(dead_code, reason = "read when a body is shortened")]
    cut: Cut,
}

/// How a section of a PR body is shortened.
#[derive(Debug)]
enum Cut {
    /// Status line, `## Why`, `## Stages`, `## Merge risk`,
    /// `## Before and after`, closing line.
    Never,
    /// Requirements table: the `Requirement` cell, last row first.
    Entries,
    /// The one line of scenario IDs and titles, whole.
    Scenarios,
    /// Whole lines from the end.
    Lines,
}

/// Appends `text` as a section. An empty text is no section.
fn add(sections: &mut Vec<Section>, cut: Cut, text: String) {
    if !text.is_empty() {
        sections.push(Section { text, cut });
    }
}

/// A card's `spec-delta <ID> <kind> [origin=…] [quote=…] <text>` line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Delta {
    id: String,
    kind: String,
    origin: String,
    quote: String,
    text: String,
}

fn delta(e: &board::Event) -> Option<Delta> {
    let Typed::SpecDelta {
        id,
        change,
        origin,
        quote,
        text,
    } = e.typed()
    else {
        return None;
    };
    let owned = |v: Option<&str>| v.unwrap_or_default().to_owned();
    Some(Delta {
        id: id.to_owned(),
        kind: owned(change.map(Change::as_str)),
        origin: owned(origin),
        quote: owned(quote),
        text: owned(text),
    })
}

/// `## Spec changes since filing` from change lines `- <ID> …`: each ID
/// gets its local ID, and a user's change its quoted words. Returns the IDs
/// listed.
fn spec_changes(
    diff: &SpecDiff,
    deltas: &[Delta],
    lines: &[String],
    out: &mut String,
) -> HashSet<String> {
    let mut ids = HashSet::new();
    if lines.is_empty() {
        return ids;
    }
    out.push_str("## Spec changes since filing\n");
    for line in lines {
        let mut line = line.clone();
        if let Some(rest) = line.strip_prefix("- ") {
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if crate::spec::fixed_id_len(id.as_bytes()) == Some(id.len()) {
                ids.insert(id.clone());
                let mut l = format!("- {id}");
                if let Some(local) = diff.was.get(&id) {
                    let _ = write!(l, " ({local})");
                }
                l.push_str(&rest[id.len()..]);
                let quote = deltas
                    .iter()
                    .rev()
                    .find(|d| d.id == id && !d.quote.is_empty());
                if let Some(q) = quote
                    && let Some(head) = l.strip_suffix(" — user")
                {
                    l = format!("{head} — user: \"{}\"", q.quote);
                }
                line = l;
            }
        }
        let _ = writeln!(out, "{line}");
    }
    out.push('\n');
    ids
}

/// Whether `id` is a local spec ID (`R<n>`, `E<n>`) the brief no longer
/// holds: no heading starts with it and none carries it as `· was <id>`.
fn retired(id: &str, brief: Option<&str>) -> bool {
    let local = id
        .strip_prefix(['R', 'E'])
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let Some(brief) = brief.filter(|_| local) else {
        return false;
    };
    let head = format!("## {id} ");
    let was = format!(" · was {id}");
    !brief
        .lines()
        .any(|l| l.starts_with(&head) || l.ends_with(&was))
}

/// decisions.md's design choices and its chosen spec decisions not already
/// under the spec changes. A choice a later decision names with
/// `supersedes` is left out.
fn decisions(text: Option<&str>, changed: &HashSet<String>, brief: Option<&str>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for d in artifacts::unsuperseded(text.unwrap_or("")) {
        let keep = match d.tag {
            Some(("design", None)) => true,
            Some(("spec", Some(id))) => {
                d.by == artifacts::By::Chosen && !changed.contains(id) && !retired(id, brief)
            }
            _ => false,
        };
        let who = match d.by {
            artifacts::By::Chosen => "chosen",
            artifacts::By::User => "user",
        };
        let r = format!("- {} ({who})", d.choice);
        if keep && !seen.contains(&r) {
            seen.push(r);
        }
    }
    if seen.is_empty() {
        String::new()
    } else {
        format!("## Decisions\n{}\n\n", seen.join("\n"))
    }
}

/// The architecture.md component table.
fn architecture(c: &Ctx) -> String {
    let Some(summary) = c.read(Artifact::ArchitectureSummary) else {
        return String::new();
    };
    let mut out = format!("## Architecture\n{}\n\n", decide(&summary));
    if let Some(arch) = c.read(Artifact::Architecture) {
        let table: Vec<&str> = md_section(&arch, "Components")
            .into_iter()
            .filter(|l| l.starts_with('|'))
            .collect();
        if !table.is_empty() {
            let _ = write!(out, "{}\n\n", table.join("\n"));
        }
    }
    let surface = surface(&summary);
    if !surface.is_empty() {
        let _ = writeln!(out, "Public surface:\n{}", surface.join("\n"));
    }
    out.push('\n');
    out
}

fn scenarios(diff: Option<&SpecDiff>) -> Option<(usize, String)> {
    let diff = diff?;
    (!diff.scenarios.is_empty()).then(|| {
        (
            diff.scenarios.len(),
            diff.scenarios
                .iter()
                .map(|s| format!("{} {}", s.id, s.title))
                .collect::<Vec<_>>()
                .join(" · "),
        )
    })
}

/// The pull request's body.
pub fn pr(
    r: &Reader<'_>,
    layout: &Layout,
    slug: &str,
    form: Form,
    main_branch: &str,
) -> Result<PrBody, Error> {
    let c = Ctx {
        r,
        run: r.run(layout, slug),
        slug,
    };
    let issue = c.need(Artifact::Issue)?;
    let deltas: Vec<Delta> = r
        .run_events(slug, &[Name::SpecDelta])?
        .iter()
        .filter_map(delta)
        .collect();
    let (mut sections, form_word) = match form {
        Form::Draft => (
            draft(&c, &issue, &deltas, &layout.root, main_branch)?,
            "draft",
        ),
        Form::Full => (full(&c, &deltas)?, "full"),
    };
    if let Some(i) = c.field("issue")? {
        let closes = format!("Closes {}\n", remote::cite_text(&i));
        add(&mut sections, Cut::Never, closes);
    }
    let line = first_line(&issue);
    let body = PrBody {
        title: line.strip_prefix("# ").unwrap_or(line).trim().to_owned(),
        sections,
        issue: c.run.issue()?.map(|i| i.cite()),
        command: format!("ferrule pr body {slug} {form_word}"),
    };
    // Refuses the complete text, not the parts a shortened one keeps.
    finish(&body.complete())?;
    Ok(body)
}

fn spec_rev(c: &Ctx) -> Option<u32> {
    c.run.artifacts().rev(Artifact::SpecDiff)
}

fn issue_ref(c: &Ctx) -> Result<String, Error> {
    Ok(c.run
        .issue()?
        .map_or_else(|| "the tracking issue".to_owned(), |i| i.cite()))
}

/// The requirements table with its Issue column, then the other spec
/// changes.
fn requirements(
    c: &Ctx,
    diff: Option<&SpecDiff>,
    sections: &mut Vec<Section>,
) -> Result<(), Error> {
    let Some(diff) = diff else {
        return Ok(());
    };
    let req = spec::diff::render(
        diff,
        Part::Entries,
        &Render {
            only: None,
            first: false,
            issue_ids: Some(c.r.reworded_ids(c.slug)?),
        },
    );
    let mut table = trim_end(&req);
    if table.is_empty() {
        return Ok(());
    }
    table.push('\n');
    let other = table
        .match_indices("### Other spec changes\n")
        .map(|(at, _)| at)
        .find(|&at| at == 0 || table[..at].ends_with('\n'));
    let other = other.map_or_else(String::new, |at| table.split_off(at));
    add(sections, Cut::Entries, table);
    add(sections, Cut::Lines, other);
    Ok(())
}

fn draft(
    c: &Ctx,
    issue: &str,
    deltas: &[Delta],
    root: &Path,
    main_branch: &str,
) -> Result<Vec<Section>, Error> {
    let diff = c.spec();
    let mut sections = Vec::new();
    let mut status = "Draft".to_owned();
    match spec_rev(c) {
        Some(r) => {
            let _ = write!(status, " · spec rev {r}");
        }
        None => status.push_str(" · no spec change"),
    }
    if let Some(sha) = c.r.pass_shas(c.slug)?.pop() {
        let _ = write!(status, " · gauntlet green at {sha}");
    }
    let goal = md_section(issue, "Goal")
        .into_iter()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    add(&mut sections, Cut::Never, format!("{status}\n\n"));
    add(&mut sections, Cut::Never, format!("## Why\n{goal}\n\n"));
    if let Some((n, list)) = scenarios(diff.as_ref()) {
        let text = format!(
            "## Scenarios\nThe {n} scenarios of {}: {list}\n\n",
            issue_ref(c)?
        );
        add(&mut sections, Cut::Scenarios, text);
    }
    let summary = c.read(Artifact::PlanSummary).unwrap_or_default();
    let mut out = String::new();
    stages(c, &summary, &mut out)?;
    add(&mut sections, Cut::Never, out);
    let mut out = String::new();
    review_here(c, &summary, &mut out)?;
    add(&mut sections, Cut::Lines, out);
    requirements(c, diff.as_ref(), &mut sections)?;
    let lines = live_changes(c, deltas, root, main_branch)?;
    let mut out = String::new();
    let changed = match &diff {
        Some(d) => spec_changes(d, deltas, &lines, &mut out),
        None => HashSet::new(),
    };
    add(&mut sections, Cut::Lines, out);
    tail(c, &changed, &mut sections);
    Ok(sections)
}

/// The sections both forms end with, before the closing line.
fn tail(c: &Ctx, changed: &HashSet<String>, sections: &mut Vec<Section>) {
    add(sections, Cut::Lines, architecture(c));
    let decided = decisions(
        c.read(Artifact::Decisions).as_deref(),
        changed,
        c.read(Artifact::SpecDiff).as_deref(),
    );
    add(sections, Cut::Lines, decided);
}

/// The text of `pr.md` as one section per `## ` heading outside fences.
/// Joined, the sections are `text`.
fn pr_sections(text: &str, sections: &mut Vec<Section>) {
    let mut start = 0;
    let mut cut = Cut::Lines;
    for line in markdown::classified(text) {
        if line.fenced || !line.text.starts_with("## ") {
            continue;
        }
        let at = line.text.as_ptr() as usize - text.as_ptr() as usize;
        add(sections, cut, text[start..at].to_owned());
        start = at;
        cut = match line.text.trim_end() {
            "## Why" | "## Merge risk" | "## Before and after" => Cut::Never,
            _ => Cut::Lines,
        };
    }
    add(sections, cut, text[start..].to_owned());
}

/// `(sid, what)` of the plan summary's stage table.
fn plan_stages(summary: &str) -> Vec<(String, String)> {
    artifacts::rows(summary)
        .iter()
        .map(|r| (r.sid(), r.cell(2).to_owned()))
        .collect()
}

/// `(sid, what)` of the stages the body shows: every summary row while the run
/// has no stage card, else every card in number order, so the body follows the
/// board. A card without a summary row of its own goes by its title.
fn listed_stages(c: &Ctx, summary: &str) -> Result<Vec<(String, String)>, Error> {
    let cards = c.r.stages(c.slug)?;
    let rows = plan_stages(summary);
    if cards.is_empty() {
        return Ok(rows);
    }
    let mut listed = Vec::new();
    for card in cards {
        let sid = format!("s{}", card.n);
        let row = rows.iter().find(|(s, w)| *s == sid && !w.is_empty());
        let what = match row {
            Some((_, what)) => what.clone(),
            None => card.title.unwrap_or_else(|| "untitled".to_owned()),
        };
        listed.push((sid, what));
    }
    Ok(listed)
}

fn stages(c: &Ctx, summary: &str, out: &mut String) -> Result<(), Error> {
    let cards = c.r.stages(c.slug)?;
    let mut stages = Vec::new();
    for (sid, title) in listed_stages(c, summary)? {
        let card = cards.iter().find(|card| format!("s{}", card.n) == sid);
        let status = match card {
            Some(card) => match card.state {
                State::Done => Status::Done {
                    commit: card.commit.clone(),
                },
                State::InReview => Status::Open(Some(Word::InReview)),
                State::InProgress => Status::Open(Some(Word::Implementing)),
                State::Open if card.blocked => Status::Open(Some(Word::Blocked)),
                State::Open => Status::Open(Some(Word::Next)),
            },
            None => Status::Open(None),
        };
        let blocked_by = card.map_or_else(Vec::new, |card| card.blocked_by.clone());
        let tier = card
            .filter(|card| card.tier != Tier::Own)
            .map(|card| card.tier.as_str().to_owned());
        let stop = card.is_some_and(|card| card.stop);
        let verification = artifacts::verifications(summary, &sid)
            .into_iter()
            .map(|(what, nested)| {
                (
                    what.to_owned(),
                    nested.into_iter().map(str::to_owned).collect(),
                )
            })
            .collect();
        stages.push(StageLine {
            sid,
            title,
            status,
            blocked_by,
            tier,
            stop,
            verification,
        });
    }
    out.push_str("## Stages\n");
    out.push_str(&stage_list::render(&stages));
    out.push('\n');
    Ok(())
}

fn review_here(c: &Ctx, summary: &str, out: &mut String) -> Result<(), Error> {
    out.push_str("## Review here\n");
    let plan = listed_stages(c, summary)?;
    let landed: Vec<&str> =
        c.r.stages(c.slug)?
            .iter()
            .filter(|card| card.state == State::Done)
            .filter_map(|card| {
                plan.iter()
                    .find(|(sid, _)| *sid == format!("s{}", card.n))
                    .map(|(_, w)| w.as_str())
            })
            .collect();
    if landed.is_empty() {
        out.push_str(
            "- nothing on the branch yet — inline comments are answered once a stage lands\n",
        );
    } else {
        let _ = writeln!(
            out,
            "- on the branch: {} — inline comments on their files are answered before the next stop",
            landed.join(", ")
        );
    }
    out.push_str("- later stages land per their tier\n");
    out.push('\n');
    Ok(())
}

/// The cards' spec-delta lines for the IDs the committed branch diff
/// touches, the last line per ID, as `- <ID> <kind>: <text> — <origin>`.
fn live_changes(
    c: &Ctx,
    deltas: &[Delta],
    root: &Path,
    main_branch: &str,
) -> Result<Vec<String>, Error> {
    let Some(branch) = c.run.branch()? else {
        return Ok(Vec::new());
    };
    let range = format!("{main_branch}...{branch}");
    let Some(diff) = git::out(root, &["diff", &range, "--", "docs/specs"]) else {
        return Ok(Vec::new());
    };
    let mut touched: HashSet<String> = HashSet::new();
    for l in diff.lines().filter(|l| {
        (l.starts_with('+') || l.starts_with('-')) && !l.starts_with("+++") && !l.starts_with("---")
    }) {
        for part in l.split("**").skip(1).step_by(2) {
            if crate::spec::fixed_id_len(part.as_bytes()) == Some(part.len()) {
                touched.insert(part.to_owned());
            }
        }
    }
    let mut order: Vec<(&str, String)> = Vec::new();
    for d in deltas.iter().filter(|d| touched.contains(&d.id)) {
        order.retain(|(id, _)| *id != d.id);
        order.push((
            &d.id,
            format!("- {} {}: {} — {}", d.id, d.kind, d.text, d.origin),
        ));
    }
    Ok(order.into_iter().map(|(_, l)| l).collect())
}

fn full(c: &Ctx, deltas: &[Delta]) -> Result<Vec<Section>, Error> {
    let pr = c.need(Artifact::PrBody)?;
    if md_section(&pr, "Merge risk")
        .iter()
        .all(|l| l.trim().is_empty())
    {
        return Err(Error::NoMergeRisk);
    }
    let diff = c.spec();
    let mut status = match spec_rev(c) {
        Some(r) => format!("Spec rev {r}"),
        None => "No spec change".to_owned(),
    };
    let summary = c.read(Artifact::PlanSummary).unwrap_or_default();
    let nstages = listed_stages(c, &summary)?.len();
    if nstages > 0 {
        let _ = write!(status, " · {nstages} stages");
    }
    if let Some(d) = &diff {
        let count = |k: &str| {
            d.entries
                .iter()
                .filter(|e| crate::spec::fixed_id_len(e.id.as_bytes()) == Some(e.id.len()))
                .filter(|e| e.kind == k)
                .count()
        };
        let (new, changed, violated, dropped) = (
            count("new"),
            count("changed"),
            count("violated"),
            count("dropped"),
        );
        if violated > 0 {
            let _ = write!(status, " · {violated} entries now honoured");
        } else if dropped > 0 {
            let _ = write!(
                status,
                " · {} entries ({new} new, {changed} changed, {dropped} dropped)",
                new + changed + dropped
            );
        } else {
            let _ = write!(
                status,
                " · {} entries ({new} new, {changed} changed)",
                new + changed
            );
        }
    }
    let gauntlets = c.r.events(c.slug, &[Name::Gauntlet, Name::Rebase])?;
    if let Some(cov) = gauntlets
        .iter()
        .rev()
        .take_while(|e| !matches!(e.typed(), Typed::Rebase { .. }))
        .find_map(|e| match e.typed() {
            Typed::Gauntlet { cov, .. } => cov,
            _ => None,
        })
    {
        let _ = write!(status, " · coverage {cov}");
    }
    if let Some(review) = c.r.last_value(c.slug, Name::Review)? {
        let _ = write!(status, " · review {review}");
    }
    if let Some(split) = c.field("split")? {
        let list: Vec<String> = remote::refs(Some(&split))
            .iter()
            .map(remote::ItemRef::cite)
            .collect();
        let _ = write!(status, " · split off: {}", list.join(", "));
    }
    let mut sections = Vec::new();
    add(&mut sections, Cut::Never, format!("{status}\n\n"));
    let body: Vec<&str> = pr.lines().skip(1).collect();
    let body = if body.first() == Some(&"") {
        &body[1..]
    } else {
        &body[..]
    };
    pr_sections(&format!("{}\n\n", body.join("\n")), &mut sections);
    let mut changed = HashSet::new();
    if let Some(d) = &diff {
        if let Some((n, list)) = scenarios(Some(d)) {
            let text = format!(
                "## Scenarios covered\nAll {n} scenarios of {}: {list}\n\n",
                issue_ref(c)?
            );
            add(&mut sections, Cut::Scenarios, text);
        }
        requirements(c, Some(d), &mut sections)?;
        let lines: Vec<String> = trim_end(&render(d, Part::Changes, None))
            .lines()
            .map(str::to_owned)
            .collect();
        let mut out = String::new();
        changed = spec_changes(d, deltas, &lines, &mut out);
        add(&mut sections, Cut::Lines, out);
    }
    tail(c, &changed, &mut sections);
    Ok(sections)
}

#[cfg(test)]
mod tests {
    /// SP-R-003 — the spec-change list names a three-letter ID.
    #[test]
    fn ut_spec_changes_list_a_three_letter_id() {
        let diff = SpecDiff::parse("");
        let mut out = String::new();
        let ids = spec_changes(
            &diff,
            &[],
            &["- OPS-R-002 changed — text".to_owned()],
            &mut out,
        );
        assert!(ids.contains("OPS-R-002"));
        assert!(out.contains("- OPS-R-002"), "{out}");
    }

    use super::*;

    const DECISIONS: &str = "# d\n\n- keep it (chosen) [spec R2] — why · planner\n- gone (chosen) [spec R9] — why · planner\n- fixed (chosen) [spec MB-R-005] — why · planner\n";

    fn listed(brief: Option<&str>) -> String {
        decisions(Some(DECISIONS), &HashSet::new(), brief)
    }

    /// GW-R-067 — a chosen decision tagged with a local ID the brief no longer holds is omitted.
    #[test]
    fn ut_decisions_omit_a_retired_local_id() {
        let out = listed(Some("## R2 · added\ntext\n"));
        assert!(!out.contains("gone"), "{out}");
        assert!(out.contains("- keep it (chosen)"), "{out}");
    }

    /// GW-R-067 — an `E<n>` tag the brief no longer holds is retired like an `R<n>`.
    #[test]
    fn ut_decisions_omit_a_retired_edge_id() {
        let text = "- edge gone (chosen) [spec E4] — why · planner\n- edge kept (chosen) [spec E5] — why · planner\n";
        let out = decisions(Some(text), &HashSet::new(), Some("## E5 · added\n"));
        assert!(!out.contains("edge gone"), "{out}");
        assert!(out.contains("- edge kept (chosen)"), "{out}");
    }

    /// GW-R-067 — a local ID the brief still heads is kept.
    #[test]
    fn ut_decisions_keep_a_held_local_id() {
        let out = listed(Some("## R2 · added\ntext\n## R9 · added\ntext\n"));
        assert!(out.contains("- gone (chosen)"), "{out}");
    }

    /// GW-R-067 — a local ID a heading carries as `· was <id>` is kept.
    #[test]
    fn ut_decisions_keep_a_was_suffix_id() {
        let out = listed(Some("## MB-R-001 · was R9\ntext\n"));
        assert!(out.contains("- gone (chosen)"), "{out}");
    }

    /// GW-R-067 — a fixed ID and an absent brief are never retired.
    #[test]
    fn ut_decisions_keep_a_fixed_id() {
        let out = listed(Some("## R2 · added\n"));
        assert!(out.contains("- fixed (chosen)"), "{out}");
        let out = listed(None);
        assert!(out.contains("- gone (chosen)"), "{out}");
    }

    /// GW-R-170 — a choice a later line names is left out, a design one and
    /// one on a spec entry alike.
    #[test]
    fn ut_decisions_omit_a_superseded_choice() {
        let text = "- old design (chosen) [design] — why · planner\n\
                    - old limit (chosen) [spec GW-R-001] — why · planner\n\
                    - new design (chosen) [design] — supersedes \"old design\" · planner\n\
                    - new limit (chosen) [spec GW-R-002] — supersedes \"old limit\" · planner\n";
        let out = decisions(Some(text), &HashSet::new(), None);
        assert_eq!(
            out,
            "## Decisions\n- new design (chosen)\n- new limit (chosen)\n\n"
        );
    }

    /// GW-E-070 — two choices on one spec entry both stay, as neither names
    /// the other.
    #[test]
    fn ut_decisions_keep_two_on_one_entry() {
        let text = "- first (chosen) [spec GW-R-001] — why · planner\n\
                    - second (chosen) [spec GW-R-001] — why · planner\n\
                    - third (user) [spec GW-R-001]\n";
        let out = decisions(Some(text), &HashSet::new(), None);
        assert_eq!(out, "## Decisions\n- first (chosen)\n- second (chosen)\n\n");
    }

    /// GW-R-169, GW-E-067 — every installed agent's name is refused as a
    /// whole word only, the first one of a line.
    #[test]
    fn ut_only_a_whole_agent_name_is_named() {
        assert_eq!(
            stage_ref("ask fe-prober, then fe-checker").as_deref(),
            Some("fe-prober")
        );
        assert_eq!(
            stage_ref("`fe-checker` and fe-prober").as_deref(),
            Some("fe-checker")
        );
        assert_eq!(
            stage_ref("the coffee-author and fe-checker's note").as_deref(),
            Some("fe-checker")
        );
        // A hyphen ends a word.
        assert_eq!(
            stage_ref("see fe-author-late here").as_deref(),
            Some("fe-author")
        );
        assert_eq!(
            stage_ref("an orchestrator-only step").as_deref(),
            Some("orchestrator")
        );
        for longer in [
            "coffee-author",
            "fe-authoring",
            "orchestrators",
            "fe-checker_2",
        ] {
            assert_eq!(stage_ref(&format!("a {longer} here")), None, "{longer}");
            assert_eq!(stage_ref(&format!("a `{longer}` here")), None, "{longer}");
        }
    }

    /// GW-R-080, GW-R-081, GW-E-024 — code is skipped unless its whole content
    /// is a bare stage id or agent name.
    #[test]
    fn ut_stage_refs() {
        assert_eq!(stage_ref("Today s3 restarts it.").as_deref(), Some("s3"));
        assert_eq!(stage_ref("Today `s3` restarts it.").as_deref(), Some("s3"));
        assert_eq!(stage_ref("Today `docs/s3.md` restarts it."), None);
        assert_eq!(stage_ref("x <!-- s1 --> y"), None);
        assert_eq!(stage_ref("```\ns1\n```\n").as_deref(), Some("s1"));
        assert_eq!(stage_ref("Run `--tiers s2=batched,s3=skipped` now."), None);
        assert_eq!(
            stage_ref("the `fe-architect` said").as_deref(),
            Some("fe-architect")
        );
        assert_eq!(stage_ref("```\nferrule stage stop demo s2\n```\n"), None);
        assert_eq!(stage_ref("```sh\n  s4\n```\n").as_deref(), Some("s4"));
        assert_eq!(stage_ref("uses2 and s2x"), None);
        assert_eq!(
            stage_ref("the Fe-Architect said").as_deref(),
            Some("fe-architect")
        );
    }

    /// GW-R-162 — the scan skips the request past its nested blocks and reads
    /// what follows its closing tag.
    #[test]
    fn ut_stage_refs_skip_the_whole_request() {
        let block = |inner: &str| {
            format!("<details><summary>Original request</summary>\n\n{inner}\n</details>\n")
        };
        for inner in [
            "<details>\nx\n</details>\nship s3 now",
            "```\n</details>\n```\nship s3 now",
            "```\nlog",
        ] {
            assert_eq!(stage_ref(&block(inner)), None, "{inner}");
            let after = format!("{}\nthen s4\n", block(inner));
            assert_eq!(stage_ref(&after).as_deref(), Some("s4"), "{inner}");
        }
    }

    #[test]
    fn ut_delta_lines() {
        let e = board::Event::parsed(
            "spec-delta MB-R-1 changed quote=\"a b\" origin=user popup on Esc",
        );
        assert_eq!(
            delta(&e),
            Some(Delta {
                id: "MB-R-1".into(),
                kind: "changed".into(),
                origin: "user".into(),
                quote: "a b".into(),
                text: "popup on Esc".into()
            })
        );
    }

    /// A stage card with the own tier writes no tier word in its line.
    #[test]
    fn ut_body_stage_line_leaves_out_the_own_tier() {
        let mut store = crate::store::Board::memory().unwrap();
        let card = board::NewCard {
            id: "demo.s1".into(),
            state: State::InReview,
            fields: vec![("tier".into(), "own".into())],
            log: Vec::new(),
        };
        crate::card::board::testing::create_all(&mut store, &[card], "2026-10-05T09:00").unwrap();
        let mut out = String::new();
        store
            .read(|r| {
                let layout = Layout::new(PathBuf::new());
                let c = Ctx {
                    r,
                    run: r.run(&layout, "demo"),
                    slug: "demo",
                };
                stages(&c, "| s1 | Read |\n", &mut out).unwrap();
                Ok::<_, rusqlite::Error>(())
            })
            .unwrap();
        assert_eq!(out, "## Stages\n- [ ] Read — in review <!-- s1 -->\n\n");
    }

    /// GA-R-203, GA-R-204 — every stage with a card is listed in number order;
    /// one without a summary row of its own goes by its card's title.
    #[test]
    fn ut_body_lists_every_stage_with_a_card() {
        let mut store = crate::store::Board::memory().unwrap();
        let cards: Vec<board::NewCard> = (0..31)
            .map(|n| board::NewCard {
                id: format!("demo.s{n}"),
                state: if n == 3 { State::Done } else { State::Open },
                fields: if n == 30 {
                    Vec::new()
                } else {
                    vec![("title".into(), format!("Part {n}"))]
                },
                log: Vec::new(),
            })
            .collect();
        crate::card::board::testing::create_all(&mut store, &cards, "2026-10-05T09:00").unwrap();
        let summary = "| s0 | Land the spec |\n| s1–s29 | The rest | — | — | — |\n";
        let mut out = String::new();
        store
            .read(|r| {
                let layout = Layout::new(PathBuf::new());
                let c = Ctx {
                    r,
                    run: r.run(&layout, "demo"),
                    slug: "demo",
                };
                stages(&c, summary, &mut out).unwrap();
                review_here(&c, summary, &mut out).unwrap();
                Ok::<_, rusqlite::Error>(())
            })
            .unwrap();
        let listed: Vec<&str> = out.lines().filter(|l| l.contains("<!-- s")).collect();
        assert_eq!(listed.len(), 31, "{out}");
        for (n, line) in listed.iter().enumerate() {
            let title = match n {
                0 => "Land the spec".to_owned(),
                30 => "untitled".to_owned(),
                _ => format!("Part {n}"),
            };
            assert!(line.contains(&format!("] {title} ")), "{line}");
            assert!(line.ends_with(&format!("<!-- s{n} -->")), "{line}");
        }
        assert!(out.contains("- on the branch: Part 3 — "), "{out}");
    }

    #[test]
    fn ut_verification_accepts_tight_and_spaced_lists() {
        let tight = "Verification beyond unit tests:\n- s1,s3 — demo\n  - see it\n";
        let spaced = tight.replace("s1,s3", "s1, s3");
        // The item lines below a stage's line.
        let verification = |summary: &str, sid: &str| -> Vec<String> {
            let verification = artifacts::verifications(summary, sid)
                .into_iter()
                .map(|(what, subs)| {
                    let subs = subs.into_iter().map(str::to_owned).collect();
                    (what.to_owned(), subs)
                })
                .collect();
            let stage = StageLine {
                sid: sid.to_owned(),
                title: String::new(),
                status: Status::Open(None),
                blocked_by: Vec::new(),
                tier: None,
                stop: false,
                verification,
            };
            let out = stage_list::render(&[stage]);
            out.lines().skip(1).map(str::to_owned).collect()
        };
        for sid in ["s1", "s3"] {
            assert_eq!(verification(tight, sid), verification(&spaced, sid));
            assert_eq!(verification(tight, sid).len(), 2);
            assert_eq!(
                artifacts::verification(tight, sid),
                artifacts::verification(&spaced, sid)
            );
            assert!(artifacts::verification(tight, sid).is_some());
        }
        assert!(verification(tight, "s2").is_empty());
    }

    /// GW-R-081, GW-E-024 — a fence of either kind hides its content unless
    /// that is a bare stage id.
    #[test]
    fn ut_fences_of_either_kind_hide_refs_and_headings() {
        assert_eq!(stage_ref("~~~\nrun s1 now\n~~~\n"), None);
        assert_eq!(stage_ref("~~~\ns1\n~~~\n").as_deref(), Some("s1"));
        assert_eq!(
            stage_ref("~~~\n```\ns1\n```\n~~~\ns2\n").as_deref(),
            Some("s2")
        );
        let text = "## A\none\n~~~\n## B\n~~~\ntwo\n## C\nx\n";
        assert_eq!(md_section(text, "A"), ["one", "~~~", "## B", "~~~", "two"]);
    }

    #[test]
    fn ut_nth() {
        assert_eq!(nth(Some("[71, 72]"), 2).as_deref(), Some("#72"));
        assert_eq!(nth(Some("[71, KEY-2]"), 2).as_deref(), Some("KEY-2"));
        assert_eq!(nth(Some("[71]"), 2), None);
        assert_eq!(nth(None, 1), None);
        assert_eq!(nth(Some("[-, 72]"), 1), None);
        assert_eq!(nth(Some("[-, 72]"), 2).as_deref(), Some("#72"));
        assert_eq!(nth(Some("[71]"), 0), None);
    }

    const ISSUE: &str = "# Epic title\n\n## Goal\nDo it.\n";
    const SLICES: &str = "## Slice 1: Core\nGoal: build core\nDepends on: none\n\n## Slice 2: Edge\nGoal: build edge\nDepends on: 1\n\n## Slice 3: Both\nGoal: build both\nDepends on: 1, 2\n";

    /// The issue of a run with `kind`, rendered for `slice`.
    fn rendered(kind: &str, slice: Option<u32>, metadata: Metadata) -> String {
        rendered_with(kind, "[11, 12]", slice, metadata)
    }

    fn rendered_with(kind: &str, slices: &str, slice: Option<u32>, metadata: Metadata) -> String {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let run = layout.run_dir("ns");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("issue.md"), ISSUE).unwrap();
        std::fs::write(run.join("slices.md"), SLICES).unwrap();
        std::fs::write(run.join("slice-line.md"), "**Part of epic** #5\n").unwrap();
        let mut board = crate::store::Board::memory().unwrap();
        board
            .write(|w| {
                w.create(
                    "ns",
                    State::Open,
                    &[
                        ("kind".to_owned(), kind.to_owned()),
                        ("issue".to_owned(), "5".to_owned()),
                        ("slices".to_owned(), slices.to_owned()),
                    ],
                    "t",
                )
            })
            .unwrap();
        board
            .read(|r| issue(r, &layout, "ns", slice, metadata))
            .unwrap()
    }

    /// Pins that a body stops at the file it cannot do without and names its
    /// path: issue.md, slices.md for a slice, pr.md for the full PR body.
    #[test]
    fn ut_a_body_names_the_file_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let run = layout.run_dir("ns");
        std::fs::create_dir_all(&run).unwrap();
        let mut board = crate::store::Board::memory().unwrap();
        board
            .write(|w| w.create("ns", State::Open, &[], "t"))
            .unwrap();
        let missing = |got: Result<String, Error>, file: &str| {
            let path = run.join(file);
            assert!(
                matches!(&got, Err(Error::Missing(p)) if *p == path),
                "{got:?}"
            );
        };
        let issue_of = |slice| board.read(|r| issue(r, &layout, "ns", slice, Metadata::Prose));
        let full = || {
            board
                .read(|r| pr(r, &layout, "ns", Form::Full, "main"))
                .map(|b| b.complete())
        };
        missing(issue_of(None), "issue.md");
        missing(full(), "issue.md");
        std::fs::write(run.join("issue.md"), ISSUE).unwrap();
        missing(issue_of(Some(1)), "slices.md");
        missing(full(), "pr.md");
    }

    const PR_MD: &str = "# Title\n\nProse.\n\n## Merge risk\n- roll back: easy\n";

    /// Pins that an empty `issue` field prints `?` in a slice's epic line
    /// and closes no issue.
    #[test]
    fn ut_an_empty_issue_field_is_no_issue() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let run = layout.run_dir("ns");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("issue.md"), ISSUE).unwrap();
        std::fs::write(run.join("slices.md"), SLICES).unwrap();
        std::fs::write(run.join("pr.md"), PR_MD).unwrap();
        let mut board = crate::store::Board::memory().unwrap();
        let fields = [("issue".to_owned(), String::new())];
        board
            .write(|w| w.create("ns", State::Open, &fields, "t"))
            .unwrap();
        let slice = board
            .read(|r| issue(r, &layout, "ns", Some(2), Metadata::Prose))
            .unwrap();
        assert!(slice.contains("**Part of epic** #? "), "{slice}");
        let body = board
            .read(|r| pr(r, &layout, "ns", Form::Full, "main"))
            .unwrap()
            .complete();
        assert!(!body.contains("Closes"), "{body}");
    }

    /// GW-R-161 — the closing line cites a Jira issue by its bare key.
    #[test]
    fn ut_pr_body_closes_a_jira_issue_by_its_key() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let run = layout.run_dir("ns");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("issue.md"), ISSUE).unwrap();
        std::fs::write(run.join("pr.md"), PR_MD).unwrap();
        for (issue, line) in [("KEY-1", "Closes KEY-1"), ("12", "Closes #12")] {
            let mut board = crate::store::Board::memory().unwrap();
            let fields = [("issue".to_owned(), issue.to_owned())];
            board
                .write(|w| w.create("ns", State::Open, &fields, "t"))
                .unwrap();
            let body = board
                .read(|r| pr(r, &layout, "ns", Form::Full, "main"))
                .unwrap()
                .complete();
            assert_eq!(body.trim_end().lines().last(), Some(line), "{body}");
        }
    }

    /// GW-R-168 — the full body is refused without a merge risk. The draft
    /// body is not.
    #[test]
    fn ut_full_body_refuses_a_missing_or_empty_merge_risk() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let run = layout.run_dir("ns");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("issue.md"), ISSUE).unwrap();
        let mut board = crate::store::Board::memory().unwrap();
        board
            .write(|w| w.create("ns", State::Open, &[], "t"))
            .unwrap();
        for text in [
            "# Title\n\nProse.\n",
            "# Title\n\n## Merge risk\n\n   \n\n## Why\nx\n",
            "# Title\n\n```\n## Merge risk\n- roll back: easy\n```\n",
        ] {
            std::fs::write(run.join("pr.md"), text).unwrap();
            let got = board.read(|r| pr(r, &layout, "ns", Form::Full, "main"));
            assert!(matches!(got, Err(Error::NoMergeRisk)), "{text}: {got:?}");
            let draft = board.read(|r| pr(r, &layout, "ns", Form::Draft, "main"));
            assert!(draft.is_ok(), "{text}: {draft:?}");
        }
    }

    /// RU-R-022 — a native slice issue has no title prefix and no marker line.
    #[test]
    fn ut_native_slice_has_no_marker_or_prefix() {
        let out = rendered("epic", Some(2), Metadata::Native);
        assert!(out.starts_with("# Edge\n\n## Goal\nbuild edge\n"), "{out}");
        assert!(!out.contains("Part of epic"), "{out}");
        let run = rendered("slice", None, Metadata::Native);
        assert!(!run.contains("Part of epic"), "{run}");
    }

    /// The prose slice issue keeps its prefix and marker line.
    #[test]
    fn ut_prose_slice_keeps_the_marker() {
        let out = rendered("epic", Some(2), Metadata::Prose);
        assert!(out.starts_with("# Epic title: Edge\n\n**Part of epic** #5 · **Slice** 2 of 3 · **Depends on** #11\n\n"), "{out}");
        let run = rendered("slice", None, Metadata::Prose);
        assert!(run.contains("**Part of epic** #5\n"), "{run}");
    }

    /// RU-R-015 — a native epic body carries no slice list.
    #[test]
    fn ut_native_epic_lists_no_slices() {
        let out = rendered("epic", None, Metadata::Native);
        assert!(!out.contains("## Slices"), "{out}");
        assert!(!out.contains("Slice 1"), "{out}");
    }

    /// The prose epic body lists its slices with their links.
    #[test]
    fn ut_prose_epic_lists_slices() {
        let out = rendered("epic", None, Metadata::Prose);
        assert!(
            out.contains("## Slices\n- [ ] **Slice 1: Core** — #11\n"),
            "{out}"
        );
    }

    /// The prose marker joins several dependencies with commas.
    #[test]
    fn ut_prose_two_dependencies_are_joined_by_commas() {
        let out = rendered("epic", Some(3), Metadata::Prose);
        assert!(out.contains("**Depends on** #11, #12\n"), "{out}");
    }

    /// A prose body names an unfiled slice "not filed yet" and cites it as "slice <n>".
    #[test]
    fn ut_prose_unfiled_slots_keep_their_texts() {
        let epic = rendered_with("epic", "[-, 12]", None, Metadata::Prose);
        assert!(
            epic.contains("**Slice 1: Core** — not filed yet\n"),
            "{epic}"
        );
        assert!(epic.contains("**Slice 2: Edge** — #12\n"), "{epic}");
        let two = rendered_with("epic", "[-, 12]", Some(2), Metadata::Prose);
        assert!(two.contains("**Depends on** slice 1\n"), "{two}");
    }
}
