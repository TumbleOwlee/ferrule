//! A run's lost board recreated from its issue, its draft PR and git, so the
//! run resumes through the usual reconcile. plan.md is never rebuilt.
//!
//! The stages come from the draft PR's `## Stages` lines ([`stage_list`]).

use crate::artifacts::Artifact;
use crate::artifacts::at;
use crate::card::board::{self, Cause, NewCard, State, WriteError};
use crate::card::entry::Entry;
use crate::card::typed::PrState;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;

use crate::git;
use crate::issue::request;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::remote::{self, Hosts, Item, ItemRef};
use crate::run::gate::{self, PlanStage};
use crate::run::tier::Tier;
use crate::stage_list::{self, StageLine, Status};
use crate::store::Board;

/// Why nothing was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The host has no such pull request.
    NoPr,
    /// The PR body has no `## Stages` list.
    NoStages,
    /// The PR's branch cannot be found.
    NoBranch,
    /// The board already has the run.
    BoardExists,
    /// The tracker has no such issue.
    NoIssue,
    /// A ticked stage's commit is not in the repository.
    Sha(String),
    /// A ticked stage names no commit.
    NoSha(String),
    /// The branch is not `<prefix>/<slug>` with a valid slug.
    BadBranch(String),
    /// A `## Stages` line names a stage that is not `s<n>`, one named
    /// twice, or blocks on one that is not `s<n>`.
    BadStage(String),
    /// The worktree could not be added.
    Worktree(git::GitError),
    /// The host or tracker failed for another reason than a missing item
    /// (auth, network): its error.
    Host(String),
}

impl Refused {
    /// The `rebuild=refused` line.
    #[must_use]
    pub fn refusal(&self) -> Refusal {
        let reason = match self {
            Refused::NoPr => "no-pr",
            Refused::NoStages => "no-stages",
            Refused::NoBranch => "no-branch",
            Refused::BoardExists => "board-exists",
            Refused::NoIssue => "no-issue",
            Refused::Sha(_) => "sha",
            Refused::NoSha(_) => "no-sha",
            Refused::BadBranch(_) => "bad-branch",
            Refused::BadStage(_) => "bad-stage",
            Refused::Worktree(_) => "worktree",
            Refused::Host(_) => "host",
        };
        let hint = match self {
            Refused::NoPr => "check the PR number and your host access",
            Refused::NoStages => {
                "the draft PR body needs a `## Stages` list of `- [ ] <title> <!-- s1 -->` lines"
            }
            Refused::NoBranch => "push the PR's branch to origin, then retry",
            Refused::BoardExists => "resume it with `ferrule run reconcile <slug>` instead",
            Refused::NoIssue => "check the tracking issue number",
            Refused::Sha(_) => "fetch the branch so the ticked stage's commit exists",
            Refused::NoSha(_) => {
                "tick the stage as `- [x] <title> (<sha>) <!-- s<n> -->` with its commit, or untick it"
            }
            Refused::BadBranch(_) => {
                "name the branch `<prefix>/<slug>`, the slug letters, digits, -, _ and single dots, e.g. feat/<slug>"
            }
            Refused::BadStage(_) => {
                "mark each `## Stages` line once with `<!-- s<n> -->`, blocking only on `s<n>` stages, with a tier of own, batched or skipped"
            }
            Refused::Worktree(_) => "git could not add the worktree; check `git worktree list`",
            Refused::Host(_) => "the host did not answer; check your login and network, then retry",
        };
        let mut r = Refusal::new("rebuild", reason);
        if let Refused::Sha(sha) = self {
            r = r.field("sha", sha);
        }
        if let Refused::NoSha(stage) | Refused::BadStage(stage) = self {
            r = r.field("stage", stage);
        }
        if let Refused::BadBranch(branch) = self {
            r = r.field("branch", branch);
        }
        if let Refused::Worktree(e) = self {
            r = r.detail(&e.stderr);
        }
        if let Refused::Host(e) = self {
            r = r.detail(e);
        }
        r.hint(hint)
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.refusal())
    }
}

/// Why a rebuild failed.
#[derive(Debug)]
pub enum Error {
    /// Nothing was written.
    Refused(Refused),
    /// The state database failed.
    Sql(rusqlite::Error),
    /// A rejected log line and every other cause without a variant of its own.
    Board(WriteError),
    /// A file could not be read or written.
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused(r) => write!(f, "{r}"),
            Error::Sql(e) => write!(f, "state database: {e}"),
            Error::Board(e) => write!(f, "{e}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Refused(_) => None,
            Error::Sql(e) => Some(e),
            Error::Board(e) => Some(e),
            Error::Io(e) => Some(e),
        }
    }
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        Error::Refused(r)
    }
}

impl From<WriteError> for Error {
    fn from(e: WriteError) -> Self {
        match e.cause {
            Cause::Sql(s) => Error::Sql(s),
            cause @ (Cause::NoCard
            | Cause::Exists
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

/// A failed read: `missing` for an item the host does not have, else its error.
fn refused(missing: Refused) -> impl FnOnce(remote::Error) -> Refused {
    move |e| match e {
        remote::Error::NotFound(_) => missing,
        e => Refused::Host(e.to_string()),
    }
}

/// The lines under `## <name>` up to the next heading or closing line.
fn section<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let heading = format!("## {name}");
    body.lines()
        .skip_while(|l| *l != heading)
        .skip(1)
        .take_while(|l| !l.starts_with("## ") && !stage_list::closing_line(l))
        .collect()
}

fn trim_blank_end(mut v: Vec<&str>) -> Vec<&str> {
    while v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    v
}

/// `**ID** — text` or `| **ID** | a | b |`, as `(id, text)`.
fn entry(line: &str) -> Option<(String, String)> {
    let l = line.strip_prefix("- ").unwrap_or(line);
    if let Some(rest) = l.strip_prefix("**")
        && let Some((id, after)) = rest.split_once("** — ")
        && crate::spec::fixed_id_len(id.as_bytes()) == Some(id.len())
    {
        return Some((id.to_owned(), after.to_owned()));
    }
    let cells: Vec<&str> = l.split('|').collect();
    if l.starts_with("| **") && cells.len() > 2 {
        let id = cells[1].trim().trim_matches('*');
        if crate::spec::fixed_id_len(id.as_bytes()) == Some(id.len()) {
            let text: Vec<&str> = cells[2..cells.len() - 1].iter().map(|c| c.trim()).collect();
            return Some((id.to_owned(), text.join(" — ")));
        }
    }
    None
}

/// The spec entries the branch adds, changes or drops, file by file.
fn spec_entries(root: &Path, main: &str, branch: &str) -> Vec<String> {
    let range = format!("{main}...origin/{branch}");
    let files =
        git::out(root, &["diff", "--name-only", &range, "--", "docs/specs"]).unwrap_or_default();
    let mut out = Vec::new();
    for f in files.lines().filter(|f| !f.is_empty()) {
        let diff = git::out(root, &["diff", "-U0", &range, "--", f]).unwrap_or_default();
        let mut order: Vec<String> = Vec::new();
        let mut plus: Vec<(String, String)> = Vec::new();
        let mut minus: Vec<(String, String)> = Vec::new();
        for l in diff.lines() {
            if l.starts_with("+++") || l.starts_with("---") {
                continue;
            }
            let (list, rest) = match l.as_bytes().first() {
                Some(b'+') => (&mut plus, &l[1..]),
                Some(b'-') => (&mut minus, &l[1..]),
                _ => continue,
            };
            let Some((id, text)) = entry(rest) else {
                continue;
            };
            if !order.contains(&id) {
                order.push(id.clone());
            }
            list.retain(|(i, _)| *i != id);
            list.push((id, text));
        }
        let base = Path::new(f)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        for id in order {
            let p = plus.iter().find(|(i, _)| *i == id);
            let m = minus.iter().find(|(i, _)| *i == id);
            let (kind, text, rev) = match (p, m) {
                (Some(p), Some(_)) => ("changed", p.1.clone(), format!("origin/{branch}")),
                (Some(p), None) => ("new", p.1.clone(), format!("origin/{branch}")),
                (None, _) => (
                    "dropped",
                    "- removed on the branch".to_owned(),
                    main.to_owned(),
                ),
            };
            let file = git::out(root, &["show", &format!("{rev}:{f}")]).unwrap_or_default();
            let needle = format!("**{id}**");
            let mut heading = "";
            for l in file.lines() {
                if l.starts_with("## ") {
                    heading = l;
                }
                if l.contains(&needle) {
                    break;
                }
            }
            out.push(format!("\n## {id} — {kind} · {base} `{heading}`\n{text}"));
        }
    }
    out
}

/// The run's slug from its branch `<prefix>/<slug>`; one that is no
/// [`board::valid_slug`] is refused.
fn slug_of(branch: &str) -> Result<String, Refused> {
    let slug = branch.split_once('/').map_or(branch, |(_, s)| s);
    if !board::valid_slug(slug) {
        return Err(Refused::BadBranch(branch.to_owned()));
    }
    Ok(slug.to_owned())
}

/// Every stage is `s<n>` without a sign or leading zero, named once, and
/// blocks only on such stages. Checked before anything is written.
pub(crate) fn check_stages(st: &[StageLine]) -> Result<(), Refused> {
    let sid = |d: &str| {
        d.strip_prefix('s')
            .is_some_and(|n| n.parse::<u32>().is_ok_and(|v| v.to_string() == n))
    };
    let mut seen = HashSet::new();
    for s in st {
        if !sid(&s.sid) || !seen.insert(s.sid.as_str()) {
            return Err(Refused::BadStage(s.sid.clone()));
        }
        if s.tier.as_deref().is_some_and(|t| Tier::parse(t).is_none()) {
            return Err(Refused::BadStage(s.sid.clone()));
        }
        if let Some(d) = s.blocked_by.iter().find(|d| !sid(d)) {
            return Err(Refused::BadStage(d.clone()));
        }
    }
    Ok(())
}

/// Recreates the board of the run on `pr`'s branch, `issue` its tracking
/// issue. Each host item is read only when the rebuild needs it.
/// Returns the run's slug, the number of its stages, and the first stage
/// that is not done, as `s<n>`.
pub fn rebuild(
    db: &mut Board,
    layout: &Layout,
    main: &str,
    hosts: &Hosts,
    issue: &ItemRef,
    pr: &ItemRef,
    now: &str,
) -> Result<(String, usize, Option<String>), Error> {
    let pr_item = hosts.code.view(pr).map_err(refused(Refused::NoPr))?;
    let st = stage_list::parse(&pr_item.body);
    if !pr_item.body.lines().any(|l| l == "## Stages") {
        return Err(Refused::NoStages.into());
    }
    let branch = hosts.code.branch(pr).map_err(refused(Refused::NoBranch))?;
    let slug = slug_of(&branch)?;
    let exists = db.read(|r| {
        Ok::<_, rusqlite::Error>(r.state(&slug)?.is_some() || !r.stages(&slug)?.is_empty())
    })? || layout.run_dir(&slug).exists();
    if exists {
        return Err(Refused::BoardExists.into());
    }
    let root = &layout.root;
    if !git::ok(root, &["fetch", "-q", "origin", &branch]) {
        return Err(Refused::NoBranch.into());
    }
    let issue_item = hosts
        .tracker
        .view(issue)
        .map_err(refused(Refused::NoIssue))?;
    if st.is_empty() {
        return Err(Refused::NoStages.into());
    }
    check_stages(&st)?;
    for s in &st {
        let Status::Done { commit } = &s.status else {
            continue;
        };
        let sha = commit
            .clone()
            .ok_or_else(|| Refused::NoSha(s.sid.clone()))?;
        if !git::ok(root, &["cat-file", "-e", &format!("{sha}^{{commit}}")]) {
            return Err(Refused::Sha(sha).into());
        }
    }
    let today = now.get(..10).unwrap_or(now).to_owned();
    let mut fields = vec![("branch".to_owned(), branch.clone())];
    for (k, v) in [
        ("issue", issue.to_string().as_str()),
        ("pr", pr.to_string().as_str()),
        ("gate1", &today),
        ("arch", &today),
        ("gate2", &today),
    ] {
        fields.push((k.to_owned(), v.to_owned()));
    }
    let mut cards = vec![NewCard {
        id: slug.clone(),
        state: State::InProgress,
        fields,
        log: vec![Entry::Rebuild, Entry::Pr(PrState::Draft)],
    }];
    let (stage_cards, next) = rebuilt_stages(&slug, &branch, &st);
    cards.extend(stage_cards);
    // The cards, then the worktree and the run's files, committed only
    // when all are there: a refused card leaves no worktree, a failed
    // worktree or file leaves no card, and the rerun is not refused as one
    // that exists.
    db.write(|w| {
        w.create_all(&cards, now)?;
        super::ensure_worktree(
            layout,
            &layout.worktree(&slug),
            &branch,
            &format!("origin/{branch}"),
        )
        .map_err(Refused::Worktree)?;
        if let Err(e) = artifacts(layout, &slug, &issue_item, &pr_item, &st, main, &branch) {
            let _ = std::fs::remove_dir_all(layout.run_dir(&slug));
            return Err(e.into());
        }
        Ok::<_, Error>(())
    })?;
    Ok((slug, st.len(), next))
}

/// The stage cards of a rebuilt run, and the first not done.
fn rebuilt_stages(slug: &str, branch: &str, st: &[StageLine]) -> (Vec<NewCard>, Option<String>) {
    let mut plan = Vec::new();
    let mut stops = Vec::new();
    let mut tiers = Vec::new();
    // [`check_stages`] has checked that every stage is `s<n>`.
    let numbered = st
        .iter()
        .filter_map(|s| Some((s.sid.strip_prefix('s')?.parse::<u32>().ok()?, s)));
    for (n, s) in numbered.clone() {
        if s.stop {
            stops.push(n);
        }
        tiers.push((
            n,
            s.tier.as_deref().and_then(Tier::parse).unwrap_or(Tier::Own),
        ));
        plan.push(PlanStage {
            n,
            title: s.title.clone(),
            files: Vec::new(),
            blocked_by: s.blocked_by.clone(),
            tier: None,
            risk: Vec::new(),
            unknown_risk: Vec::new(),
        });
    }
    let mut cards = gate::stage_cards(slug, &plan, &stops, &tiers, branch);
    let mut next = None;
    for (card, (n, s)) in cards.iter_mut().zip(numbered) {
        if let Status::Done { commit } = &s.status {
            card.state = State::Done;
            card.log = vec![Entry::Commit {
                sha: commit.clone().unwrap_or_default(),
            }];
        } else if next.is_none() {
            next = Some(format!("s{n}"));
        }
    }
    (cards, next)
}

fn artifacts(
    layout: &Layout,
    slug: &str,
    issue: &Item,
    pr: &Item,
    st: &[StageLine],
    main: &str,
    branch: &str,
) -> std::io::Result<()> {
    let dir = layout.run_dir(slug);
    std::fs::create_dir_all(&dir).map_err(|e| at(&dir, e))?;
    let run = layout.run(slug);
    let body = request::before_request(&issue.body);
    let goal = trim_blank_end(section(body, "Goal"));
    let mut text = format!("# {}\n\n## Goal\n{}\n", issue.title(), goal.join("\n"));
    if body.lines().any(|l| l == "## Out of scope") {
        let oos = trim_blank_end(section(body, "Out of scope"));
        let _ = write!(text, "\n## Out of scope\n{}\n", oos.join("\n"));
    }
    run.write(Artifact::Issue, &text)?;

    let first_goal = goal.iter().find(|l| !l.is_empty()).copied().unwrap_or("");
    let mut text = format!("# {slug} — spec diff (rev 1)\n\n## Summary\nGoal: {first_goal}\n");
    // Jira drops an item's bold marks and the indent of its steps.
    let mut bare = false;
    for l in section(body, "Scenarios") {
        let marked = l.strip_prefix("- **").and_then(|r| r.split_once("** — "));
        let unmarked = l
            .strip_prefix("- ")
            .and_then(|r| r.split_once(" — "))
            .filter(|(id, _)| request::scenario_id(id));
        if let Some((id, title)) = marked.or(unmarked) {
            bare = marked.is_none();
            let _ = write!(text, "\n## {id} — {title}\n");
        } else if let Some(step) = l
            .strip_prefix("  - ")
            .or_else(|| l.strip_prefix("- ").filter(|_| bare))
        {
            let _ = writeln!(text, "{step}");
        }
    }
    for e in spec_entries(&layout.root, main, branch) {
        let _ = writeln!(text, "{e}");
    }
    run.write(Artifact::SpecDiff, &text)?;

    let arch = section(&pr.body, "Architecture");
    if arch.iter().any(|l| !l.is_empty()) {
        let decide = arch.iter().find(|l| !l.is_empty()).copied().unwrap_or("");
        let mut text = format!("# {slug} — architecture summary (rebuilt)\n\nDecide: {decide}\n");
        if let Some(i) = arch.iter().position(|l| l.starts_with("Public surface:")) {
            text.push('\n');
            text.push_str(arch[i]);
            text.push('\n');
            for l in arch[i + 1..].iter().take_while(|l| l.starts_with("- ")) {
                let _ = writeln!(text, "{l}");
            }
        }
        run.write(Artifact::ArchitectureSummary, &text)?;
        let table: Vec<&str> = arch
            .iter()
            .copied()
            .filter(|l| l.starts_with('|'))
            .collect();
        if !table.is_empty() {
            run.write(
                Artifact::Architecture,
                &format!(
                    "# {slug} — architecture (rebuilt)\n\n## Components\n\n{}\n",
                    table.join("\n")
                ),
            )?;
        }
    }

    let mut text = format!(
        "# {slug} — plan summary (rebuilt)\n\n| Stage | What | Pins | Files | Stop |\n|---|---|---|---|---|\n"
    );
    for s in st {
        let stop = if s.stop { "yes" } else { "—" };
        let _ = writeln!(text, "| {} | {} | — | — | {stop} |", s.sid, s.title);
    }
    if st.iter().any(|s| !s.verification.is_empty()) {
        text.push_str("\nVerification beyond unit tests:\n");
        for s in st {
            if let Some((what, subs)) = s.verification.last() {
                let _ = writeln!(text, "- {} — {what}", s.sid);
                for sub in subs {
                    let _ = writeln!(text, "  - {sub}");
                }
            }
        }
    }
    run.write(Artifact::PlanSummary, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closing line with a Jira key ends a section.
    #[test]
    fn ut_a_jira_closing_line_ends_a_section() {
        let body = "## Architecture\nOne module.\nCloses KEY-1\n";
        assert_eq!(section(body, "Architecture"), ["One module."]);
    }

    #[test]
    fn ut_entries() {
        assert_eq!(
            entry("**MB-R-1** — text"),
            Some(("MB-R-1".into(), "text".into()))
        );
        assert_eq!(
            entry("| **MB-E-1** | Slow | skipped |"),
            Some(("MB-E-1".into(), "Slow — skipped".into()))
        );
        assert_eq!(entry("plain"), None);
    }
}
