//! What ferrule reads from a run's agent-written artifacts, one reader per
//! shape, so every command reads a file the same way: the labelled lists
//! (`Needs user`, `Public surface:`, `Verification beyond unit tests:`),
//! plan.summary.md's stage rows, decisions.md's lines, the numbered
//! `follow-up-<k>.md` files and the `(rev <n>)` headings. Fenced blocks are
//! never read as structure. [`Artifact`] names each file of a run directory
//! and [`RunDir`] reads and writes them.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use crate::markdown;
use crate::run::check::Check;
use crate::run::gate::{self, PlanStage};
use crate::spec::diff::SpecDiff;

/// A file of a run directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Artifact {
    /// `spec-diff.md`: the brief's scenarios and spec entries.
    SpecDiff,
    /// `architecture.md`: the approved structure of the change.
    Architecture,
    /// `architecture.summary.md`: the capped summary the user approves.
    ArchitectureSummary,
    /// `plan.md`: the stages and their order.
    Plan,
    /// The plan as the last plan review saw it.
    PlanPrev,
    /// `plan.summary.md`: the capped plan summary the user approves at gate 2.
    PlanSummary,
    /// `review.verdict.md`: the last review's verdict.
    ReviewVerdict,
    /// `decisions.md`: one line per decision, with who settled it.
    Decisions,
    /// `question.md`: an agent's open decisions for the user.
    Question,
    /// `issue.md`: the tracking issue's draft.
    Issue,
    /// The brief found in the issue the run was started on.
    IssueSpec,
    /// The comment `issue post --comment` posts.
    IssueComment,
    /// The text of the issue the run was started on.
    Request,
    /// The line that names a slice's epic, copied into the issue text.
    SliceLine,
    /// `slices.md`: an epic's cut into slices.
    Slices,
    /// `epic.md`: the epic's text.
    Epic,
    /// `pr.md`: the PR text an agent wrote.
    PrBody,
    /// `pr-feedback.md`: the PR's review threads and their replies.
    PrFeedback,
    /// `split-issue.md`: a change split off into its own issue.
    SplitIssue,
    /// `follow-up-<k>.md`: the draft of follow-up issue `k`.
    FollowUp(u32),
    /// A kept change of a slice run: a decision, a summary and the old and
    /// new texts of the epic.
    MilestoneChange,
    /// The result file of one design check.
    Check(Check),
    /// The state of the design checks before the architecture stop.
    CheckLoop,
    /// `gauntlet.log`: the output of the last gauntlet.
    GauntletLog,
    /// `ci.log`: the output of the PR's checks.
    CiLog,
    /// `diagnosis.md`: the cause of a bug and its reproduction.
    Diagnosis,
}

impl Artifact {
    /// Every variant, with one value of each that carries data.
    pub const ALL: &[Artifact] = &[
        Artifact::SpecDiff,
        Artifact::Architecture,
        Artifact::ArchitectureSummary,
        Artifact::Plan,
        Artifact::PlanPrev,
        Artifact::PlanSummary,
        Artifact::ReviewVerdict,
        Artifact::Decisions,
        Artifact::Question,
        Artifact::Issue,
        Artifact::IssueSpec,
        Artifact::IssueComment,
        Artifact::Request,
        Artifact::SliceLine,
        Artifact::Slices,
        Artifact::Epic,
        Artifact::PrBody,
        Artifact::PrFeedback,
        Artifact::SplitIssue,
        Artifact::FollowUp(1),
        Artifact::MilestoneChange,
        Artifact::Check(Check::Comprehension),
        Artifact::Check(Check::ZoomOut),
        Artifact::CheckLoop,
        Artifact::GauntletLog,
        Artifact::CiLog,
        Artifact::Diagnosis,
    ];

    /// The file's name in the run directory.
    #[must_use]
    pub fn file_name(self) -> Cow<'static, str> {
        match self {
            Artifact::SpecDiff => "spec-diff.md",
            Artifact::Architecture => "architecture.md",
            Artifact::ArchitectureSummary => "architecture.summary.md",
            Artifact::Plan => "plan.md",
            Artifact::PlanPrev => "plan.prev.md",
            Artifact::PlanSummary => "plan.summary.md",
            Artifact::ReviewVerdict => "review.verdict.md",
            Artifact::Decisions => "decisions.md",
            Artifact::Question => "question.md",
            Artifact::Issue => "issue.md",
            Artifact::IssueSpec => "issue-spec.md",
            Artifact::IssueComment => "issue-comment.md",
            Artifact::Request => "request.md",
            Artifact::SliceLine => "slice-line.md",
            Artifact::Slices => "slices.md",
            Artifact::Epic => "epic.md",
            Artifact::PrBody => "pr.md",
            Artifact::PrFeedback => "pr-feedback.md",
            Artifact::SplitIssue => "split-issue.md",
            Artifact::FollowUp(k) => return format!("follow-up-{k}.md").into(),
            Artifact::MilestoneChange => "milestone-change.md",
            Artifact::Check(c) => c.file(),
            Artifact::CheckLoop => "check-loop.md",
            Artifact::GauntletLog => "gauntlet.log",
            Artifact::CiLog => "ci.log",
            Artifact::Diagnosis => "diagnosis.md",
        }
        .into()
    }
}

/// A run's directory, read and written by [`Artifact`]. A missing file
/// reads as `None`, empty or `false`, except where `Err` names its path.
pub struct RunDir {
    dir: PathBuf,
}

impl RunDir {
    pub(crate) fn new(dir: PathBuf) -> Self {
        RunDir { dir }
    }

    /// Where `a` lives in the run directory, whether or not it exists.
    #[must_use]
    pub fn path(&self, a: Artifact) -> PathBuf {
        self.dir.join(a.file_name().as_ref())
    }

    /// The file's text. `None` when it cannot be read.
    #[must_use]
    pub fn text(&self, a: Artifact) -> Option<String> {
        std::fs::read_to_string(self.path(a)).ok()
    }

    /// The file's text.
    ///
    /// # Errors
    /// The path of the missing file, for the caller's own error.
    pub fn need(&self, a: Artifact) -> Result<String, PathBuf> {
        self.text(a).ok_or_else(|| self.path(a))
    }

    /// Writes the whole file.
    ///
    /// # Errors
    /// Any write failure.
    pub fn write(&self, a: Artifact, text: &str) -> std::io::Result<()> {
        let path = self.path(a);
        std::fs::write(&path, text).map_err(|e| at(&path, e))
    }

    /// spec-diff.md parsed.
    #[must_use]
    pub fn brief(&self) -> Option<SpecDiff> {
        self.text(Artifact::SpecDiff).map(|t| SpecDiff::parse(&t))
    }

    /// The areas of spec-diff.md's `Area:` line.
    #[must_use]
    pub fn brief_areas(&self) -> Vec<String> {
        brief_areas(&self.text(Artifact::SpecDiff).unwrap_or_default())
    }

    /// The `(rev <n>)` of the file.
    #[must_use]
    pub fn rev(&self, a: Artifact) -> Option<u32> {
        self.text(a).and_then(|t| rev(&t))
    }

    /// The slices of slices.md.
    ///
    /// # Errors
    /// The path of the missing file.
    pub fn slices(&self) -> Result<Vec<Slice>, PathBuf> {
        self.need(Artifact::Slices).map(|t| slices(&t))
    }

    /// The stage table of plan.md.
    ///
    /// # Errors
    /// The path of the missing file.
    pub fn plan(&self) -> Result<Vec<PlanStage>, PathBuf> {
        self.need(Artifact::Plan).map(|t| gate::plan_stages(&t))
    }

    /// The stages plan.summary.md marks to stop.
    #[must_use]
    pub fn plan_stops(&self) -> Vec<u32> {
        gate::summary_stops(&self.text(Artifact::PlanSummary).unwrap_or_default())
    }

    /// Whether review.verdict.md has a `Needs user` item.
    #[must_use]
    pub fn needs_user(&self) -> bool {
        self.text(Artifact::ReviewVerdict)
            .is_some_and(|v| needs_user(&v))
    }

    /// The `follow-up-<k>.md` files, by `k`.
    #[must_use]
    pub fn follow_ups(&self) -> Vec<(u32, PathBuf)> {
        follow_ups(&self.dir)
    }
}

/// One `- ` item of a labelled list and its `  - ` sub-items, prefixes
/// dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item<'a> {
    /// The item's text, without its `- `.
    pub text: &'a str,
    /// The sub-items' texts, without their `  - `.
    pub nested: Vec<&'a str>,
}

/// The items of every list under a line starting `label`, outside fenced
/// blocks: `- ` lines with their `  - ` sub-items, up to the first other
/// line. `- none` is no item.
#[must_use]
pub fn list<'a>(text: &'a str, label: &str) -> Vec<Item<'a>> {
    let mut out: Vec<Item> = Vec::new();
    let mut on = false;
    let mut last_kept = false;
    for l in markdown::classified(text) {
        let line = l.text;
        if l.fenced || l.delimiter {
            on = false;
        } else if line.starts_with(label) {
            on = true;
            last_kept = false;
        } else if on && let Some(item) = line.strip_prefix("- ") {
            last_kept = item != "none";
            if last_kept {
                out.push(Item {
                    text: item,
                    nested: Vec::new(),
                });
            }
        } else if on && let Some(sub) = line.strip_prefix("  - ") {
            if last_kept && let Some(it) = out.last_mut() {
                it.nested.push(sub);
            }
        } else {
            on = false;
        }
    }
    out
}

/// One cause of `diagnosis.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause<'a> {
    /// What the cause predicts.
    pub predicts: Option<&'a str>,
    /// `untested`, `confirmed` or `refuted: …`.
    pub result: &'a str,
}

/// The items under `## Causes tested` of diagnosis.md.
#[must_use]
pub fn causes(diagnosis: &str) -> Vec<Cause<'_>> {
    list(diagnosis, "## Causes tested")
        .into_iter()
        .map(|item| {
            let (predicts, result) = match item.text.split_once(" — predicts ") {
                Some((_, rest)) => {
                    let (predicts, result) = rest.split_once(" — ").unwrap_or((rest, ""));
                    (Some(predicts), result)
                }
                None => (
                    None,
                    item.text.rsplit_once(" — ").map_or(item.text, |(_, r)| r),
                ),
            };
            Cause {
                predicts,
                result: result.trim(),
            }
        })
        .collect()
}

/// A verdict's `Needs user` list holds an item other than `- none`.
#[must_use]
pub fn needs_user(verdict: &str) -> bool {
    !list(verdict, "Needs user").is_empty()
}

/// The stage ids of a verification item's head (`s1, s3` or `s1,s3`), when
/// every one is an `s<n>`.
#[must_use]
pub fn verification_ids(ids: &str) -> Option<Vec<&str>> {
    let ids: Vec<&str> = ids.split(',').map(str::trim).collect();
    ids.iter()
        .all(|id| {
            id.strip_prefix('s')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .then_some(ids)
}

/// The `Verification beyond unit tests:` items naming stage `sid`
/// (`- s1, s3 — demo TUI`): what each asks, everything after the ids, and
/// its sub-items.
#[must_use]
pub fn verifications<'a>(summary: &'a str, sid: &str) -> Vec<(&'a str, Vec<&'a str>)> {
    list(summary, "Verification beyond unit tests:")
        .into_iter()
        .filter_map(|it| {
            let (ids, what) = it.text.split_once(" — ").unwrap_or((it.text, ""));
            verification_ids(ids)
                .is_some_and(|ids| ids.contains(&sid))
                .then_some((what, it.nested))
        })
        .collect()
}

/// What the first verification item naming `sid` asks, if one does.
#[must_use]
pub fn verification(summary: &str, sid: &str) -> Option<String> {
    verifications(summary, sid)
        .first()
        .map(|(what, _)| (*what).to_owned())
}

/// A row of plan.summary.md's stage table:
/// `| s<n> | What | Pins | Files | Stop |`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    /// The stage number, `3` for `s3`.
    pub n: u32,
    cells: Vec<&'a str>,
}

impl<'a> Row<'a> {
    /// `s<n>`.
    #[must_use]
    pub fn sid(&self) -> String {
        format!("s{}", self.n)
    }

    /// Cell `i`, trimmed. The stage id is cell 1.
    #[must_use]
    pub fn cell(&self, i: usize) -> &'a str {
        self.cells.get(i).map_or("", |c| c.trim())
    }

    /// The Stop cell when it says `yes…`.
    #[must_use]
    pub fn stop(&self) -> Option<&'a str> {
        Some(self.cell(5)).filter(|c| c.starts_with("yes"))
    }
}

/// The stage rows of a plan summary, s0 included, outside fenced blocks.
#[must_use]
pub fn rows(summary: &str) -> Vec<Row<'_>> {
    markdown::classified(summary)
        .filter(|l| !l.fenced && !l.delimiter && l.text.starts_with("| s"))
        .filter_map(|l| {
            let cells: Vec<&str> = l.text.split('|').collect();
            let id = cells.get(1)?.trim().replace(' ', "");
            let digits = id.strip_prefix('s')?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(Row {
                n: digits.parse().ok()?,
                cells,
            })
        })
        .collect()
}

/// The run's `follow-up-<k>.md` files in `dir`, by `k`.
#[must_use]
pub fn follow_ups(dir: &Path) -> Vec<(u32, PathBuf)> {
    let mut out: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    let k = name.strip_prefix("follow-up-")?.strip_suffix(".md")?;
                    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    Some((k.parse().ok()?, e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Who settled a decision: an agent chose it, or the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// `(chosen)`: an agent settled it.
    Chosen,
    /// `(user)`: the user settled it.
    User,
}

/// One decisions.md line:
/// `- <choice> (chosen|user)[ [<kind>[ <ID>]]][ — <why>][ · <agent>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision<'a> {
    /// What was decided.
    pub choice: &'a str,
    /// Who settled it.
    pub by: By,
    /// The tag's kind (`design`, `process`, `scope`, `spec`) and target id.
    pub tag: Option<(&'a str, Option<&'a str>)>,
    /// The reason. Empty when the line gives none.
    pub why: &'a str,
    /// The agent that wrote the line, when it names one.
    pub agent: Option<&'a str>,
}

fn is_id(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

/// An agent name: lowercase words joined by `-` (`plan-reviewer`).
fn is_agent(a: &str) -> bool {
    !a.is_empty()
        && !a.starts_with('-')
        && !a.ends_with('-')
        && a.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

impl<'a> Decision<'a> {
    /// The line read as a decision. `None` for any other line.
    #[must_use]
    pub fn parse(line: &'a str) -> Option<Self> {
        let item = line.strip_prefix("- ")?;
        let (at, by, word) = [(" (chosen)", By::Chosen), (" (user)", By::User)]
            .into_iter()
            .filter_map(|(w, by)| item.find(w).map(|at| (at, by, w)))
            .min_by_key(|(at, _, _)| *at)?;
        let choice = &item[..at];
        let mut rest = &item[at + word.len()..];
        let mut tag = None;
        if let Some((inner, after)) = rest.strip_prefix(" [").and_then(|r| r.split_once(']')) {
            let mut words = inner.split(' ');
            let kind = words.next().unwrap_or("");
            let target = words.next();
            if !kind.is_empty()
                && kind.bytes().all(|b| b.is_ascii_lowercase())
                && words.next().is_none()
                && target.is_none_or(is_id)
            {
                tag = Some((kind, target));
                rest = after;
            }
        }
        let mut agent = None;
        if let Some((before, a)) = rest.rsplit_once(" · ")
            && is_agent(a)
        {
            agent = Some(a);
            rest = before;
        }
        Some(Decision {
            choice,
            by,
            tag,
            why: rest.strip_prefix(" — ").unwrap_or(rest),
            agent,
        })
    }
}

/// The decisions of decisions.md from line `from` on.
#[must_use]
pub fn decisions(text: &str, from: usize) -> Vec<Decision<'_>> {
    text.lines()
        .skip(from)
        .filter_map(Decision::parse)
        .collect()
}

/// The decisions from line `from` on that no later one supersedes: a later
/// decision with the same `[spec <ID>]` tag, or whose why starts
/// `supersedes "<choice>"`.
#[must_use]
pub fn current(text: &str, from: usize) -> Vec<Decision<'_>> {
    let all = decisions(text, from);
    let mut keep = Vec::new();
    for (i, d) in all.iter().enumerate() {
        let later = &all[i + 1..];
        let spec = match d.tag {
            Some(("spec", Some(id))) => Some(id),
            _ => None,
        };
        let replaced =
            spec.is_some_and(|id| later.iter().any(|j| j.tag == Some(("spec", Some(id)))));
        if !replaced && !named(d, later) {
            keep.push(d.clone());
        }
    }
    keep
}

/// The decisions of the whole decisions.md that no later one names with
/// `supersedes "<choice>"`. Unlike [`current`], an earlier decision stays
/// beside a later one with the same `[spec <ID>]` tag.
#[must_use]
pub fn unsuperseded(text: &str) -> Vec<Decision<'_>> {
    let all = decisions(text, 0);
    all.iter()
        .enumerate()
        .filter(|(i, d)| !named(d, &all[i + 1..]))
        .map(|(_, d)| d.clone())
        .collect()
}

/// The why of a later decision starts `supersedes "<choice of d>"`.
fn named(d: &Decision<'_>, later: &[Decision<'_>]) -> bool {
    let marker = format!("supersedes \"{}\"", d.choice);
    later.iter().any(|j| j.why.starts_with(&marker))
}

/// One slice of slices.md: `## Slice <n>: <title>` and its `key: value`
/// lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slice {
    /// The slice's number, from 1.
    pub n: u32,
    /// The heading's text after the number.
    pub title: String,
    /// The `key: value` lines in their order.
    pub fields: Vec<(String, String)>,
}

impl Slice {
    /// The value of `key`, empty when absent.
    #[must_use]
    pub fn get(&self, key: &str) -> &str {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, v)| v.as_str())
    }
}

/// The slices of slices.md, outside fenced blocks.
#[must_use]
pub fn slices(text: &str) -> Vec<Slice> {
    let mut out: Vec<Slice> = Vec::new();
    for l in markdown::classified(text).filter(|l| !l.fenced && !l.delimiter) {
        let line = l.text;
        if let Some(rest) = line.strip_prefix("## Slice ")
            && let Some((n, title)) = rest.split_once(": ")
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = n.parse()
        {
            out.push(Slice {
                n,
                title: title.to_owned(),
                fields: Vec::new(),
            });
        } else if let Some(s) = out.last_mut()
            && let Some((k, v)) = line.split_once(": ")
            && !k.is_empty()
            && !k.starts_with(['#', '-', ' '])
        {
            s.fields.push((k.to_owned(), v.to_owned()));
        }
    }
    out
}

/// The numbered questions of question.md: `## <n>. <question>` headings.
#[must_use]
pub fn questions(text: &str) -> usize {
    markdown::classified(text)
        .filter(|l| !l.fenced && !l.delimiter)
        .filter(|l| {
            l.text.strip_prefix("## ").is_some_and(|r| {
                let d = r.bytes().take_while(u8::is_ascii_digit).count();
                d > 0 && r[d..].starts_with(". ")
            })
        })
        .count()
}

/// The lines of decisions.md, the count `decisions-seen=` records and
/// reads back: `str::lines`, so a last line without a newline counts.
#[must_use]
pub fn line_count(text: &str) -> usize {
    text.lines().count()
}

/// `e` with the path it happened on in front.
#[expect(
    clippy::needless_pass_by_value,
    reason = "`map_err` hands the error over"
)]
pub(crate) fn at(path: &Path, e: std::io::Error) -> std::io::Error {
    std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

/// The `(rev <n>)` on an artifact's first line.
#[must_use]
pub fn rev(text: &str) -> Option<u32> {
    let first = text.lines().next()?;
    let (_, after) = first.split_once("(rev ")?;
    let (n, _) = after.split_once(')')?;
    n.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Layout;

    /// Pins that a cause reads its prediction and result, and that one
    /// without a prediction takes its last part as the result.
    #[test]
    fn ut_causes_reads_prediction_and_result() {
        let text = "## Causes tested\n\
            - a — predicts b — untested\n\
            - c — predicts d — e — refuted: f — g\n\
            - h — i — confirmed\n\
            - j\n\
            ## Regression test\n- k — predicts l — m\n";
        let got: Vec<_> = causes(text)
            .iter()
            .map(|c| (c.predicts, c.result))
            .collect();
        assert_eq!(
            got,
            [
                (Some("b"), "untested"),
                (Some("d"), "e — refuted: f — g"),
                (None, "confirmed"),
                (None, "j"),
            ]
        );
    }

    /// GA-R-111 — a later same-spec-tag line or a `supersedes` line drops the earlier one.
    #[test]
    fn ut_current_drops_superseded_lines() {
        let c = |t: &str| {
            current(t, 0)
                .iter()
                .map(|d| d.choice.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            c("- a (chosen) [spec MB-R-1] — w · author\n- b (user) [spec MB-R-1]\n"),
            ["b"]
        );
        assert_eq!(
            c(
                "- a (chosen) [design] — w · planner\n- b (chosen) [design] — supersedes \"a\" · planner\n"
            ),
            ["b"]
        );
        assert_eq!(
            c("- a (chosen) [design] — w\n- z (chosen) [design] — w\n"),
            ["a", "z"]
        );
        assert_eq!(
            c(
                "- a (chosen) [spec] — w\n- b (chosen) [spec] — w\n- c (chosen) [spec MB-R-1] — w\n- d (chosen) [spec MB-R-2] — w\n"
            ),
            ["a", "b", "c", "d"]
        );
    }

    fn run_dir() -> (tempfile::TempDir, RunDir) {
        let dir = tempfile::tempdir().unwrap();
        let run = Layout::new(dir.path().to_path_buf()).run("demo");
        (dir, run)
    }

    /// Pins the file name of every artifact of a run directory.
    #[test]
    fn ut_every_artifact_names_its_file() {
        for (artifact, name) in [
            (Artifact::SpecDiff, "spec-diff.md"),
            (Artifact::Architecture, "architecture.md"),
            (Artifact::ArchitectureSummary, "architecture.summary.md"),
            (Artifact::Plan, "plan.md"),
            (Artifact::PlanPrev, "plan.prev.md"),
            (Artifact::PlanSummary, "plan.summary.md"),
            (Artifact::ReviewVerdict, "review.verdict.md"),
            (Artifact::Decisions, "decisions.md"),
            (Artifact::Question, "question.md"),
            (Artifact::Issue, "issue.md"),
            (Artifact::IssueSpec, "issue-spec.md"),
            (Artifact::IssueComment, "issue-comment.md"),
            (Artifact::Request, "request.md"),
            (Artifact::SliceLine, "slice-line.md"),
            (Artifact::Slices, "slices.md"),
            (Artifact::Epic, "epic.md"),
            (Artifact::PrBody, "pr.md"),
            (Artifact::PrFeedback, "pr-feedback.md"),
            (Artifact::SplitIssue, "split-issue.md"),
            (Artifact::FollowUp(3), "follow-up-3.md"),
            (Artifact::MilestoneChange, "milestone-change.md"),
            (
                Artifact::Check(Check::Comprehension),
                "check-comprehension.md",
            ),
            (Artifact::Check(Check::ZoomOut), "check-zoom-out.md"),
            (Artifact::CheckLoop, "check-loop.md"),
            (Artifact::GauntletLog, "gauntlet.log"),
            (Artifact::CiLog, "ci.log"),
            (Artifact::Diagnosis, "diagnosis.md"),
        ] {
            assert_eq!(artifact.file_name(), name);
        }
    }

    /// Pins that a missing file reads as nothing, and that the reads a
    /// caller cannot do without name its path.
    #[test]
    fn ut_a_missing_run_file_is_named() {
        let (dir, run) = run_dir();
        let at = |name: &str| dir.path().join(".ferrule/runs/demo").join(name);
        assert_eq!(run.path(Artifact::Plan), at("plan.md"));
        assert_eq!(run.text(Artifact::Plan), None);
        assert_eq!(run.need(Artifact::Issue), Err(at("issue.md")));
        assert_eq!(run.slices(), Err(at("slices.md")));
        assert_eq!(run.plan(), Err(at("plan.md")));
        assert_eq!(run.rev(Artifact::SpecDiff), None);
        assert!(run.brief().is_none());
        assert!(run.brief_areas().is_empty());
        assert!(run.plan_stops().is_empty());
        assert!(!run.needs_user());
        assert!(run.follow_ups().is_empty());
    }

    /// Pins that each typed read answers what the function it wraps answers.
    #[test]
    fn ut_run_dir_reads_each_shape() {
        let (dir, run) = run_dir();
        std::fs::create_dir_all(dir.path().join(".ferrule/runs/demo")).unwrap();
        let brief = "# demo — spec diff (rev 4)
Area: runs — why
\n## S1 — A step\n";
        let plan = "## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | t | a.rs | — | own | — |\n";
        let summary = "| Stage | What | Pins | Files | Stop |\n| s2 | b | p | f | yes — new |\n";
        let slices = "## Slice 2: Core\nDepends on: 1\n";
        for (artifact, text) in [
            (Artifact::SpecDiff, brief),
            (Artifact::Plan, plan),
            (Artifact::PlanSummary, summary),
            (Artifact::Slices, slices),
            (Artifact::ReviewVerdict, "Needs user\n- 1. keep?\n"),
            (Artifact::FollowUp(2), "# Later\n"),
        ] {
            run.write(artifact, text).unwrap();
        }
        assert_eq!(run.text(Artifact::SpecDiff).as_deref(), Some(brief));
        assert_eq!(run.need(Artifact::SpecDiff).as_deref(), Ok(brief));
        assert_eq!(run.rev(Artifact::SpecDiff), Some(4));
        let parsed = run.brief().unwrap();
        assert_eq!(
            parsed.scenarios.len(),
            SpecDiff::parse(brief).scenarios.len()
        );
        assert_eq!(run.brief_areas(), ["runs"]);
        assert_eq!(run.plan(), Ok(gate::plan_stages(plan)));
        assert_eq!(run.plan().unwrap().len(), 1);
        assert_eq!(run.plan_stops(), [2]);
        assert_eq!(run.slices(), Ok(super::slices(slices)));
        assert_eq!(run.slices().unwrap()[0].title, "Core");
        assert!(run.needs_user());
        assert_eq!(run.follow_ups(), [(2, run.path(Artifact::FollowUp(2)))]);
    }

    #[test]
    fn ut_needs_user() {
        assert!(needs_user(
            "Verdict: x\n\nNeeds user\n- 1. keep?\n  - a) yes\n"
        ));
        assert!(!needs_user("Needs user\n- none\n"));
        assert!(!needs_user("Verdict: clean\n\nSpec — 2 of 2 pinned\n"));
    }

    #[test]
    fn ut_verification_names_stages() {
        let s = "Decide: x\n\nVerification beyond unit tests:\n- s1, s3 — demo TUI\n  - see it\n- s4 — log\n";
        assert_eq!(verification(s, "s3").as_deref(), Some("demo TUI"));
        assert_eq!(verification(s, "s4").as_deref(), Some("log"));
        assert_eq!(verification(s, "s2"), None);
        let tight = "Verification beyond unit tests:\n- s1,s3 — demo\n";
        assert_eq!(verification(tight, "s3").as_deref(), Some("demo"));
        assert_eq!(verification(tight, "s1").as_deref(), Some("demo"));
    }

    #[test]
    fn ut_list_keeps_sub_items_and_skips_fences() {
        let t = "Needs user\n- 1. keep?\n  - a) yes\n- none\n  - dropped\n\n```\nNeeds user\n- fenced\n```\n";
        assert_eq!(
            list(t, "Needs user"),
            [Item {
                text: "1. keep?",
                nested: vec!["a) yes"]
            }]
        );
    }

    #[test]
    fn ut_verification_keeps_the_whole_ask() {
        let s = "Verification beyond unit tests:\n- s1 — demo — check the log\n";
        assert_eq!(
            verification(s, "s1").as_deref(),
            Some("demo — check the log")
        );
    }

    #[test]
    fn ut_rows_read_the_table_only() {
        let s = "| Stage | What |\n| s0 | a | b | c | — |\n| s1 | b | p | f | yes — new |\n```\n| s9 | x |\n```\n| sx | no |\n";
        let r = rows(s);
        assert_eq!(r.iter().map(|r| r.n).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(r[1].stop(), Some("yes — new"));
        assert_eq!(r[1].cell(2), "b");
        assert_eq!(r[0].stop(), None);
    }

    #[test]
    fn ut_follow_ups_sort_by_number() {
        let dir = tempfile::tempdir().unwrap();
        for k in ["10", "2", "x"] {
            std::fs::write(dir.path().join(format!("follow-up-{k}.md")), "").unwrap();
        }
        let ks: Vec<u32> = follow_ups(dir.path()).into_iter().map(|(k, _)| k).collect();
        assert_eq!(ks, [2, 10]);
    }

    #[test]
    fn ut_decision_lines() {
        let d =
            Decision::parse("- keep retries (chosen) [spec MB-R-1] — fewer calls · plan-reviewer")
                .unwrap();
        assert_eq!(d.choice, "keep retries");
        assert_eq!(d.by, By::Chosen);
        assert_eq!(d.tag, Some(("spec", Some("MB-R-1"))));
        assert_eq!(d.why, "fewer calls");
        assert_eq!(d.agent, Some("plan-reviewer"));
        let u = Decision::parse("- drop it (user) [design]").unwrap();
        assert_eq!(
            (u.by, u.tag, u.why, u.agent),
            (By::User, Some(("design", None)), "", None)
        );
        assert_eq!(Decision::parse("- no marker here"), None);
        assert_eq!(Decision::parse("text"), None);
    }

    #[test]
    fn ut_slices_and_questions_need_a_number() {
        let s = "## Slice : no\n## Slice 2: Core\nDepends on: 1\n## Slice x: no\n";
        let got = slices(s);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].n, got[0].get("Depends on")), (2, "1"));
        assert_eq!(questions("# Q\n## 1. a?\n## . b?\n## 2. c?\n"), 2);
    }

    #[test]
    fn ut_line_count_counts_an_unterminated_last_line() {
        assert_eq!(line_count("- a\n- b"), 2);
        assert_eq!(line_count("- a\n- b\n"), 2);
    }

    #[test]
    fn ut_rev() {
        assert_eq!(rev("# ns — plan summary (rev 3)\n"), Some(3));
        assert_eq!(rev("# ns\n"), None);
    }
}

/// A filed text split into its title, body and the metadata lines at the
/// top of the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The first line, without its `# `.
    pub title: String,
    /// The text below the title and the metadata lines.
    pub body: String,
    /// From an `Areas:` line under the title; `None` without one.
    pub areas: Option<Vec<String>>,
    /// From a `Milestone:` line; `None` without one or for `none`.
    pub milestone: Option<String>,
}

/// Splits a filed text into title, metadata lines and body.
#[must_use]
pub fn draft(text: &str) -> Draft {
    let (title, rest) = crate::pr::publish::split_title(text);
    let mut areas = None;
    let mut milestone = None;
    let mut body = rest.as_str();
    loop {
        let (line, after) = body.split_once('\n').unwrap_or((body, ""));
        if let Some(list) = line.strip_prefix("Areas: ") {
            areas = Some(
                list.split(',')
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .map(str::to_owned)
                    .collect(),
            );
        } else if line.trim_end() == "Areas:" {
            areas = Some(Vec::new());
        } else if let Some(m) = line.strip_prefix("Milestone: ") {
            milestone = Some(m.trim().to_owned()).filter(|m| m != "none" && !m.is_empty());
        } else {
            break;
        }
        body = after;
    }
    Draft {
        title,
        body: body.trim_start_matches('\n').to_owned(),
        areas,
        milestone,
    }
}

/// The areas named by a brief's `Area:` line.
#[must_use]
pub fn brief_areas(spec_diff: &str) -> Vec<String> {
    let line = markdown::classified(spec_diff)
        .filter(|l| !l.fenced && !l.delimiter)
        .find_map(|l| l.text.strip_prefix("Area: "));
    let mut out: Vec<String> = Vec::new();
    for part in line.unwrap_or("").split("; ") {
        let area = part.split(" — ").next().unwrap_or("").trim();
        if !area.is_empty() && !out.iter().any(|a| a == area) {
            out.push(area.to_owned());
        }
    }
    out
}

/// `area:<area>` for each area that is a directory of `specs_dir`.
#[must_use]
pub fn area_labels(specs_dir: &Path, areas: &[String]) -> Vec<String> {
    areas
        .iter()
        .filter_map(|a| {
            let mut parts = Path::new(a).components();
            let (Some(std::path::Component::Normal(name)), None) = (parts.next(), parts.next())
            else {
                return None;
            };
            let name = name.to_str()?;
            specs_dir
                .join(name)
                .is_dir()
                .then(|| format!("area:{name}"))
        })
        .collect()
}

#[cfg(test)]
mod milestone_tests {
    use super::*;

    /// The metadata lines leave the body, the title stays.
    #[test]
    fn ut_draft_reads_areas_and_milestone() {
        let d = draft("# T\n\nAreas: runs, git-writes\nMilestone: Epic one\n\n\nBody\nmore\n");
        assert_eq!(d.title, "T");
        assert_eq!(
            d.areas.as_deref(),
            Some(&["runs".to_owned(), "git-writes".to_owned()][..])
        );
        assert_eq!(d.milestone.as_deref(), Some("Epic one"));
        assert_eq!(d.body, "Body\nmore\n");
        let bare = draft("# T\n\nBody\n");
        assert_eq!(
            (bare.areas, bare.milestone, bare.body.as_str()),
            (None, None, "Body\n")
        );
    }

    /// `Milestone: none` names no milestone.
    #[test]
    fn ut_draft_milestone_none_is_none() {
        assert_eq!(draft("# T\n\nMilestone: none\nBody\n").milestone, None);
    }

    /// Empty names in `Areas:` are dropped.
    #[test]
    fn ut_draft_drops_empty_areas() {
        let d = draft("# T\n\nAreas: runs, , ,git\nBody\n");
        assert_eq!(d.areas, Some(vec!["runs".to_owned(), "git".to_owned()]));
        assert_eq!(draft("# T\n\nAreas: \nBody\n").areas, Some(vec![]));
        let bare = draft("# T\n\nAreas:\nBody\n");
        assert_eq!((bare.areas, bare.body.as_str()), (Some(vec![]), "Body\n"));
    }

    /// The first `Area:` line gives each area's name, repeats once, fences skipped.
    #[test]
    fn ut_brief_areas_reads_several() {
        let t = "```\nArea: fenced — x\n```\nArea: runs — why; git-writes — why; runs — again; \nArea: later — no\n";
        assert_eq!(brief_areas(t), ["runs", "git-writes"]);
        assert!(brief_areas("nothing\n").is_empty());
    }

    /// RU-E-014 — an area with no directory in the specs gets no label.
    #[test]
    fn ut_area_labels_drops_an_area_outside_the_specs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("runs")).unwrap();
        std::fs::write(dir.path().join("file"), "").unwrap();
        let areas: Vec<String> = ["runs", "ghost", "file"].map(String::from).to_vec();
        assert_eq!(area_labels(dir.path(), &areas), ["area:runs"]);
    }

    /// RU-E-014 — an empty, parent or nested name gets no label.
    #[test]
    fn ut_area_labels_refuses_empty_and_parent_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("runs/sub")).unwrap();
        let areas: Vec<String> = ["", "..", ".", "runs/sub", "runs"]
            .map(String::from)
            .to_vec();
        assert_eq!(area_labels(dir.path(), &areas), ["area:runs"]);
    }

    /// A trailing separator names the same area, labelled by its name.
    #[test]
    fn ut_area_labels_use_the_component_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("runs")).unwrap();
        let areas = vec!["runs/".to_owned()];
        assert_eq!(area_labels(dir.path(), &areas), ["area:runs"]);
    }

    /// RU-R-093 — the error of a failed write names the file.
    #[test]
    fn ut_a_failed_write_names_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let run = RunDir::new(dir.path().to_owned());
        let path = run.path(Artifact::CiLog);
        std::fs::create_dir(&path).unwrap();
        let e = run.write(Artifact::CiLog, "x").unwrap_err();
        assert!(e.to_string().contains(&path.display().to_string()), "{e}");
    }
}
