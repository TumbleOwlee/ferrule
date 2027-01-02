//! Assembles the pull request's body as typed sections.

use super::shorten::{Cut, PrBody, Section, add};
use super::{Ctx, Error, decide, finish, first_line, md_section, render, surface, trim_end};
use crate::artifacts::{self, Artifact};
use crate::card::board::{self, State};
use crate::card::typed::{Change, Name, Typed};
use crate::git;
use crate::markdown;
use crate::project::Layout;
use crate::remote;
use crate::run::tier::Tier;
use crate::spec::{
    self,
    diff::{Part, Render, SpecDiff},
};
use crate::stage_list::{self, StageLine, Status, Word};
use crate::store::Reader;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;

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
    use super::*;
    use crate::body::tests::{ISSUE, PR_MD};
    use std::path::PathBuf;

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
}
