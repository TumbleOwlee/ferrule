//! The tracking issue's and the pull request's bodies, assembled from a
//! run's artifacts and cards. The issue holds what the user gets. The PR
//! holds how it is built. Line 1 of either is `# <title>`.
//!
//! Neither body may name a stage (`s3`) or an agent in its visible text:
//! that is workflow vocabulary a reader of the issue never sees.

mod issue_body;
mod names;
mod pr_body;
mod shorten;

pub use issue_body::{Metadata, issue};
pub use names::stage_ref;
pub use pr_body::{Form, pr};
pub use shorten::PrBody;

use crate::artifacts::{self, Artifact};
use crate::markdown;
use crate::refusal::{Exit, Refusal};
use crate::run::record::RunRecord;
use crate::spec::{
    self,
    diff::{Part, Render, SpecDiff},
};
use crate::store::Reader;
use std::path::PathBuf;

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
    /// The body is over the limit after every allowed cut. Both in bytes.
    TooLarge {
        /// The size of the body after every cut.
        size: usize,
        /// The host's limit.
        limit: usize,
    },
    /// Nothing to print.
    Empty,
    /// The state database failed.
    Sql(rusqlite::Error),
}

impl Error {
    /// The `<verb>=refused` line: `stage-ref` (exit 3) for a body that
    /// names a stage or an agent, `no-merge-risk` (exit 3) for a `pr.md`
    /// without its merge risk, `missing` or `no-slice` for an input it
    /// lacks, `too-large` (exit 1) for a body over the host's limit. `None`
    /// for an empty body and the state database.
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
            Error::TooLarge { size, limit } => Some(
                Refusal::new(verb, "too-large")
                    .field("size", size)
                    .field("limit", limit)
                    .hint("shorten what ferrule never cuts: the goal in issue.md, the stages' verification in plan.summary.md, or `## Why`, the merge risk and the test output in pr.md"),
            ),
            Error::Empty | Error::Sql(_) => None,
        }
    }

    /// The refusal of a body whose text the rules reject. `None` for every
    /// other failure.
    pub(crate) fn text_refusal(&self, verb: &'static str) -> Option<Refusal> {
        match self {
            Error::StageRef(_) | Error::NoMergeRisk => self.refusal(verb),
            Error::Missing(_)
            | Error::NoSlice(_)
            | Error::TooLarge { .. }
            | Error::Empty
            | Error::Sql(_) => None,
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
            Error::TooLarge { size, limit } => {
                write!(f, "the PR body is {size} bytes, over the limit of {limit}")
            }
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
            | Error::TooLarge { .. }
            | Error::Empty => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;
    use crate::project::Layout;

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

    pub(super) const ISSUE: &str = "# Epic title\n\n## Goal\nDo it.\n";

    pub(super) const SLICES: &str = "## Slice 1: Core\nGoal: build core\nDepends on: none\n\n## Slice 2: Edge\nGoal: build edge\nDepends on: 1\n\n## Slice 3: Both\nGoal: build both\nDepends on: 1, 2\n";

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

    pub(super) const PR_MD: &str = "# Title\n\nProse.\n\n## Merge risk\n- roll back: easy\n";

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
}
