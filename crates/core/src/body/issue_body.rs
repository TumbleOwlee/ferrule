//! Assembles the tracking issue's body, and a slice's own issue.

use super::{Ctx, Error, decide, finish, first_line, md_section, render, surface};
use crate::artifacts::Artifact;
use crate::issue::request;
use crate::project::Layout;
use crate::remote;
use crate::run::record::RunKind;
use crate::spec::diff::Part;
use crate::store::Reader;
use std::fmt::Write as _;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::tests::{ISSUE, SLICES};
    use crate::card::board::State;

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
