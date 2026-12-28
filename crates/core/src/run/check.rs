//! The design checks of the architecture and epic stops: their result files
//! and the loop of check runs before the stop. Every file error names its
//! path.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::artifacts::{self, Artifact, RunDir};
use crate::project::Layout;

/// One of the two design checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Whether a reader understands the brief and the architecture.
    Comprehension,
    /// Whether the architecture fits the system around it.
    ZoomOut,
}

impl Check {
    /// Both checks, in the order the stop lists them.
    pub const ALL: [Check; 2] = [Check::Comprehension, Check::ZoomOut];

    /// The word the stop and the guide use for the check.
    #[must_use]
    pub fn scope(self) -> &'static str {
        match self {
            Check::Comprehension => "comprehension",
            Check::ZoomOut => "zoom-out",
        }
    }

    /// The letter numbering the check's findings.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Check::Comprehension => 'C',
            Check::ZoomOut => 'Z',
        }
    }

    /// The result file's name in the run directory.
    #[must_use]
    pub fn file(self) -> &'static str {
        match self {
            Check::Comprehension => "check-comprehension.md",
            Check::ZoomOut => "check-zoom-out.md",
        }
    }

    /// The check a scope word names.
    #[must_use]
    pub fn parse(scope: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|c| c.scope() == scope)
    }
}

/// A check's result file read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    check: Check,
    path: PathBuf,
    /// `Some(vec![])`: a current result without findings.
    findings: Option<Vec<String>>,
}

/// The current `(rev n)` of a run document, `-` when absent or unstamped.
fn current_rev(run: &RunDir, a: Artifact) -> String {
    run.rev(a).map_or_else(|| "-".to_owned(), |n| n.to_string())
}

/// The check's result file read. `findings` is `None` when the file is
/// absent, has no `Findings:` list, or its `Checked:` line names other
/// revisions than the current documents (`spec-diff.md` absent reads as
/// `rev -`).
fn outcome(layout: &Layout, slug: &str, check: Check) -> Outcome {
    let run = layout.run(slug);
    let path = run.path(Artifact::Check(check));
    let want = format!(
        "Checked: spec-diff.md rev {}, architecture.md rev {}",
        current_rev(&run, Artifact::SpecDiff),
        current_rev(&run, Artifact::Architecture)
    );
    let findings = run
        .text(Artifact::Check(check))
        .and_then(|text| findings(&text, &want));
    Outcome {
        check,
        path,
        findings,
    }
}

/// The findings of a result text stamped `want`, `None` without the stamp
/// or the `Findings:` line.
fn findings(text: &str, want: &str) -> Option<Vec<String>> {
    if !text.lines().any(|l| l.trim_end() == want) {
        return None;
    }
    let mut rest = text.lines().skip_while(|l| l.trim_end() != "Findings:");
    rest.next()?;
    let mut out = Vec::new();
    for line in rest {
        if line.trim().is_empty() {
            continue;
        }
        match line.strip_prefix("- ") {
            Some(f) => out.push(f.trim().to_owned()),
            None => break,
        }
    }
    Some(out)
}

/// The stop's `Design checks:` block: per check `- <scope>: <n> finding(s) ·
/// <path>`, `- <scope>: none found · <path>` or `- <scope>: did not run`, each
/// followed by ` · runs <k>, fixed <n>` from `lp` and ` · cap reached` when
/// the loop hit its cap with a finding. Then per check the result's findings
/// as `- C<n> <text>` or `- Z<n> <text>`, then the loop's marked findings as
/// `- C<n> (needs user) <text>` numbered on after them. Paths relative to
/// `root`.
fn lines(outcomes: &[Outcome], lp: &State, root: &Path) -> Vec<String> {
    let mut out = vec!["Design checks:".to_owned()];
    let cap = if lp.cap_reached(outcomes) {
        " · cap reached"
    } else {
        ""
    };
    for o in outcomes {
        let scope = o.check.scope();
        let (runs, fixed) = (lp.run, lp.fixed[slot(o.check)]);
        let tail = format!(" · runs {runs}, fixed {fixed}{cap}");
        match &o.findings {
            None => out.push(format!("- {scope}: did not run{tail}")),
            Some(f) => {
                let path = o.path.strip_prefix(root).unwrap_or(&o.path);
                let path = path.display();
                out.push(match f.len() {
                    0 => format!("- {scope}: none found · {path}{tail}"),
                    1 => format!("- {scope}: 1 finding · {path}{tail}"),
                    n => format!("- {scope}: {n} findings · {path}{tail}"),
                });
            }
        }
    }
    for o in outcomes {
        let letter = o.check.letter();
        let shown = o.findings.iter().flatten().count();
        for (i, f) in o.findings.iter().flatten().enumerate() {
            out.push(format!("- {letter}{} {f}", i + 1));
        }
        for (i, f) in lp.marked(o.check).enumerate() {
            out.push(format!("- {letter}{} (needs user) {f}", shown + i + 1));
        }
    }
    out
}

/// One `design-check` event to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// The check.
    pub check: Check,
    /// The number of findings shown.
    pub findings: usize,
    /// Findings the user's `change` answer names, in a stop event.
    pub changed: u64,
    /// Findings the architect fixed, in a round event.
    pub fixed: u64,
    /// The check run a round event reports. `None` for a stop event.
    pub round: Option<u32>,
}

/// The distinct finding IDs of `answer` for `check`: words (split on every
/// non-ASCII-alphanumeric char) of `check.letter()` in either case followed by
/// decimal digits without a leading zero, with `1 <= n <= shown`.
#[must_use]
pub fn named(answer: &str, check: Check, shown: usize) -> u64 {
    let ids: BTreeSet<usize> = answer
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|word| finding_id(word, check).filter(|n| (1..=shown).contains(n)))
        .collect();
    ids.len() as u64
}

/// The number in a finding ID of `check`: its letter in either case followed
/// by decimal digits without a leading zero.
fn finding_id(word: &str, check: Check) -> Option<usize> {
    let mut chars = word.chars();
    let first = chars.next()?;
    let digits = chars.as_str();
    if !first.eq_ignore_ascii_case(&check.letter())
        || digits.is_empty()
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    digits.parse::<usize>().ok()
}

/// The last line of a result file whose event a `change` answer logged.
const MARK: &str = "Logged: change";

/// Whether the check's result file carries the `MARK` line. An absent or
/// unreadable file is not marked.
fn is_marked(layout: &Layout, slug: &str, check: Check) -> bool {
    layout
        .run(slug)
        .text(Artifact::Check(check))
        .is_some_and(|t| t.lines().any(|l| l.trim_end() == MARK))
}

/// Appends the `MARK` line to the check's result file, after a newline when
/// the file lacks one at its end. An absent file is no error.
fn mark(layout: &Layout, slug: &str, check: Check) -> std::io::Result<()> {
    use std::io::Write;
    let path = layout.run(slug).path(Artifact::Check(check));
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(artifacts::at(&path, e)),
    };
    let newline = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .and_then(|mut file| writeln!(file, "{newline}{MARK}"))
        .map_err(|e| artifacts::at(&path, e))
}

/// Removes both result files and returns how many existed. An absent file is
/// no error.
fn clear(layout: &Layout, slug: &str) -> std::io::Result<usize> {
    let mut removed = 0;
    for check in Check::ALL {
        if remove(&layout.run(slug).path(Artifact::Check(check)))? {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Removes `path` and says whether it existed.
fn remove(path: &Path) -> std::io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(artifacts::at(path, e)),
    }
}

/// The most check runs between a `ready` and the architecture stop.
const CAP: u32 = 3;

/// A finding of one check, kept in the loop file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Marked {
    check: Check,
    text: String,
}

/// What the loop file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    /// Check runs started in this loop, 1-based.
    run: u32,
    /// The run whose findings were passed back and await the architect's `ready`.
    passed_back: Option<u32>,
    /// Per check in `Check::ALL` order, the passed-back run's finding count.
    /// `None` for a check without a result.
    results: [Option<usize>; 2],
    /// The passed-back findings, per check in `Findings:` order.
    passed: Vec<Marked>,
    /// Findings the architect fixed, per check, in `Check::ALL` order.
    fixed: [u64; 2],
    /// Findings marked for the user.
    needs_user: Vec<Marked>,
}

fn slot(check: Check) -> usize {
    match check {
        Check::Comprehension => 0,
        Check::ZoomOut => 1,
    }
}

fn count_word<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "-".to_owned(), |n| n.to_string())
}

/// The value after `prefix` on the first line that starts with it.
fn field<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|l| l.strip_prefix(prefix))
        .map(str::trim)
}

/// The `- ` items under the `head` line, ending at the first other line.
fn list<'a>(text: &'a str, head: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = text.lines().skip_while(|l| l.trim_end() != head);
    rest.next();
    for line in rest {
        if line.trim().is_empty() {
            continue;
        }
        match line.strip_prefix("- ") {
            Some(f) => out.push(f.trim()),
            None => break,
        }
    }
    out
}

/// The `<scope> <value>` pairs of a comma-separated line value.
fn pairs(value: Option<&str>) -> Vec<(Check, &str)> {
    value
        .into_iter()
        .flat_map(|v| v.split(','))
        .filter_map(|part| {
            let mut words = part.split_whitespace();
            Some((Check::parse(words.next()?)?, words.next()?))
        })
        .collect()
}

fn check_of(letter: &str) -> Option<Check> {
    Check::ALL.into_iter().find(|c| {
        letter.len() == 1 && letter.starts_with(|l: char| l.eq_ignore_ascii_case(&c.letter()))
    })
}

impl State {
    /// The loop of a first check run.
    fn fresh() -> State {
        State {
            run: 1,
            passed_back: None,
            results: [None, None],
            passed: Vec::new(),
            fixed: [0, 0],
            needs_user: Vec::new(),
        }
    }

    /// The run's loop file. Absent or unreadable gives `State::fresh()`, and a
    /// line that is missing or unreadable keeps its fresh value.
    fn load(layout: &Layout, slug: &str) -> State {
        let mut lp = State::fresh();
        let Some(text) = layout.run(slug).text(Artifact::CheckLoop) else {
            return lp;
        };
        if let Some(n) = field(&text, "Run:").and_then(|v| v.parse().ok()) {
            lp.run = n;
        }
        if let Some(v) = field(&text, "Passed back:") {
            lp.passed_back = v.parse().ok();
        }
        for (c, n) in pairs(field(&text, "Results:")) {
            lp.results[slot(c)] = n.parse().ok();
        }
        for (c, n) in pairs(field(&text, "Fixed:")) {
            if let Ok(n) = n.parse() {
                lp.fixed[slot(c)] = n;
            }
        }
        for item in list(&text, "Passed:") {
            if let Some((id, body)) = item.split_once(' ')
                && let Some(check) = id.get(..1).and_then(check_of)
                && finding_id(id, check).is_some()
            {
                lp.passed.push(Marked {
                    check,
                    text: body.trim().to_owned(),
                });
            }
        }
        for item in list(&text, "Needs user:") {
            if let Some((id, body)) = item.split_once(' ')
                && let Some(check) = check_of(id)
            {
                lp.needs_user.push(Marked {
                    check,
                    text: body.trim().to_owned(),
                });
            }
        }
        lp
    }

    /// Replaces the loop file in one step: a failure leaves the old one.
    fn save(&self, layout: &Layout, slug: &str) -> std::io::Result<()> {
        let mut out = vec![
            format!("Run: {}", self.run),
            format!("Passed back: {}", count_word(self.passed_back)),
            format!(
                "Results: comprehension {}, zoom-out {}",
                count_word(self.results[0]),
                count_word(self.results[1])
            ),
            "Passed:".to_owned(),
        ];
        for check in Check::ALL {
            for (i, text) in self.passed(check).enumerate() {
                out.push(format!("- {}{} {text}", check.letter(), i + 1));
            }
        }
        out.push(format!(
            "Fixed: comprehension {}, zoom-out {}",
            self.fixed[0], self.fixed[1]
        ));
        out.push("Needs user:".to_owned());
        for m in &self.needs_user {
            out.push(format!("- {} {}", m.check.letter(), m.text));
        }
        out.push(String::new());
        let out = out.join("\n");
        let path = layout.run(slug).path(Artifact::CheckLoop);
        let tmp = path.with_extension("md.tmp");
        let written = std::fs::write(&tmp, out)
            .map_err(|e| artifacts::at(&tmp, e))
            .and_then(|()| std::fs::rename(&tmp, &path).map_err(|e| artifacts::at(&path, e)));
        if written.is_err() {
            // The write's error is the one to report.
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }

    /// The texts of `check`'s findings marked for the user, in stored order.
    fn marked(&self, check: Check) -> impl Iterator<Item = &str> {
        self.needs_user
            .iter()
            .filter(move |m| m.check == check)
            .map(|m| m.text.as_str())
    }

    /// The passed-back findings of `check`, in ID order.
    fn passed(&self, check: Check) -> impl Iterator<Item = &str> {
        self.passed
            .iter()
            .filter(move |m| m.check == check)
            .map(|m| m.text.as_str())
    }

    /// Copies the outcomes into `results` and `passed` and sets `passed_back`
    /// to the current run.
    fn pass_back(&mut self, outcomes: &[Outcome]) {
        self.results = [None, None];
        self.passed.clear();
        for check in Check::ALL {
            let Some(o) = outcomes.iter().find(|o| o.check == check) else {
                continue;
            };
            self.results[slot(check)] = o.findings.as_ref().map(Vec::len);
            for text in o.findings.iter().flatten() {
                self.passed.push(Marked {
                    check,
                    text: text.clone(),
                });
            }
        }
        self.passed_back = Some(self.run);
    }

    /// Whether the run is the last allowed and an outcome holds a finding.
    fn cap_reached(&self, outcomes: &[Outcome]) -> bool {
        self.run >= CAP
            && outcomes
                .iter()
                .any(|o| o.findings.as_ref().is_some_and(|f| !f.is_empty()))
    }
}

/// What follows a check run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterChecks {
    /// The findings of check run `check_run` go back to the architect, with
    /// the result files that hold them.
    PassBack {
        /// The number of the check run, from 1.
        check_run: u32,
        /// The result files with the findings.
        results: Vec<PathBuf>,
    },
    /// The architecture or epic stop is next.
    Stop,
}

/// What a step does to the run's files.
#[derive(Debug)]
enum Update {
    /// Removes both result files, then writes the loop file.
    Replace(State),
    /// Removes both result files, then the loop file.
    Remove,
    /// Marks the check's result file as logged.
    Mark(Check),
}

/// The events to log and the file change that goes with them. A caller logs
/// the events and calls [`Step::apply`] in one transaction, so a file failure
/// logs nothing.
#[derive(Debug)]
pub struct Step<'a> {
    layout: &'a Layout,
    slug: &'a str,
    events: Vec<Logged>,
    update: Update,
}

impl Step<'_> {
    /// The events to log with this step.
    #[must_use]
    pub fn events(&self) -> &[Logged] {
        &self.events
    }

    /// Updates the files and answers how many result files it removed.
    ///
    /// # Errors
    /// Any read, write or removal failure other than a missing file.
    pub fn apply(&self) -> std::io::Result<usize> {
        match &self.update {
            Update::Replace(state) => {
                let removed = clear(self.layout, self.slug)?;
                state.save(self.layout, self.slug)?;
                Ok(removed)
            }
            Update::Remove => {
                let removed = clear(self.layout, self.slug)?;
                remove(&self.layout.run(self.slug).path(Artifact::CheckLoop))?;
                Ok(removed)
            }
            Update::Mark(check) => mark(self.layout, self.slug, *check).map(|()| 0),
        }
    }
}

/// The design-check loop of one run: the check runs before an architecture or
/// epic stop.
#[derive(Debug)]
pub struct Loop<'a> {
    layout: &'a Layout,
    slug: &'a str,
    state: State,
}

impl<'a> Loop<'a> {
    /// The loop of run `slug`, read from its files.
    #[must_use]
    pub fn load(layout: &'a Layout, slug: &'a str) -> Self {
        Loop {
            layout,
            slug,
            state: State::load(layout, slug),
        }
    }

    fn outcomes(&self) -> [Outcome; 2] {
        Check::ALL.map(|c| outcome(self.layout, self.slug, c))
    }

    /// Whether a pass-back awaits the architect's `ready`.
    fn pass_back_pending(&self) -> bool {
        self.state.passed_back == Some(self.state.run)
    }

    fn step(&self, events: Vec<Logged>, update: Update) -> Step<'a> {
        Step {
            layout: self.layout,
            slug: self.slug,
            events,
            update,
        }
    }

    /// A check run ended. Stores a new pass-back, repeats a pending one.
    ///
    /// # Errors
    /// The loop file could not be written.
    pub fn checks_done(mut self) -> std::io::Result<AfterChecks> {
        let results = if self.pass_back_pending() {
            let run = self.layout.run(self.slug);
            Check::ALL
                .into_iter()
                .filter(|&c| self.state.results[slot(c)].is_some())
                .map(|c| run.path(Artifact::Check(c)))
                .collect()
        } else {
            let outcomes = self.outcomes();
            let found = outcomes
                .iter()
                .any(|o| o.findings.as_ref().is_some_and(|f| !f.is_empty()));
            if self.state.run >= CAP || !found {
                return Ok(AfterChecks::Stop);
            }
            self.state.pass_back(&outcomes);
            self.state.save(self.layout, self.slug)?;
            outcomes
                .into_iter()
                .filter(|o| o.findings.is_some())
                .map(|o| o.path)
                .collect()
        };
        Ok(AfterChecks::PassBack {
            check_run: self.state.run,
            results,
        })
    }

    /// The architect is ready: the check run that starts now, and its step.
    /// With a pending pass-back the loop goes on with the next check run.
    /// Without one, at the first `ready` or after the user's answer, it starts
    /// again at check run 1.
    #[must_use]
    pub fn ready(self, verdict: &Verdict) -> (u32, Step<'a>) {
        let mut events = Vec::new();
        let state = if self.pass_back_pending() {
            let mut state = self.state.clone();
            for check in Check::ALL {
                if let Some(n) = state.results[slot(check)] {
                    let fixed = verdict.fixed_count(check, n);
                    state.fixed[slot(check)] += fixed;
                    events.push(Logged {
                        check,
                        findings: n,
                        changed: 0,
                        fixed,
                        round: Some(state.run),
                    });
                }
            }
            let mut seen = BTreeSet::new();
            for &(check, id) in &verdict.needs_user {
                if !seen.insert((check.letter(), id)) {
                    continue;
                }
                let text = state
                    .passed(check)
                    .nth(id.wrapping_sub(1))
                    .map(str::to_owned);
                if let Some(text) = text {
                    state.needs_user.push(Marked { check, text });
                }
            }
            state.run += 1;
            state.passed_back = None;
            state.results = [None, None];
            state.passed.clear();
            state
        } else {
            State::fresh()
        };
        (state.run, self.step(events, Update::Replace(state)))
    }

    /// One event per check with a result that no `change` answer logged.
    /// `changed` gets the check and the number of findings shown.
    fn stop_events(&self, changed: impl Fn(Check, usize) -> u64) -> Vec<Logged> {
        Check::ALL
            .into_iter()
            .filter(|&check| !is_marked(self.layout, self.slug, check))
            .filter_map(|check| {
                let found = outcome(self.layout, self.slug, check).findings?;
                let shown = found.len() + self.state.marked(check).count();
                Some(Logged {
                    check,
                    findings: shown,
                    changed: changed(check, shown),
                    fixed: 0,
                    round: None,
                })
            })
            .collect()
    }

    /// The user approved the stop.
    #[must_use]
    pub fn approved(&self) -> Step<'a> {
        self.step(self.stop_events(|_, _| 0), Update::Remove)
    }

    /// The user asked for a change: one step per check to log. Each event counts
    /// the findings that `answer` names by ID, such as `C2`, as its `changed`
    /// value.
    #[must_use]
    pub fn changed(&self, answer: &str) -> Vec<Step<'a>> {
        self.stop_events(|check, shown| named(answer, check, shown))
            .into_iter()
            .map(|event| {
                let check = event.check;
                self.step(vec![event], Update::Mark(check))
            })
            .collect()
    }

    /// The events of a run abandoned at the stop. `archive::seal` logs them.
    #[must_use]
    pub fn abandoned(&self) -> Vec<Logged> {
        if !self.pass_back_pending() {
            return self.stop_events(|_, _| 0);
        }
        Check::ALL
            .into_iter()
            .filter(|&check| !is_marked(self.layout, self.slug, check))
            .filter_map(|check| {
                Some(Logged {
                    check,
                    findings: self.state.results[slot(check)]?,
                    changed: 0,
                    fixed: 0,
                    round: None,
                })
            })
            .collect()
    }

    /// The checks whose result an earlier `change` answer logged.
    #[must_use]
    pub fn already_logged(&self) -> Vec<Check> {
        Check::ALL
            .into_iter()
            .filter(|&c| is_marked(self.layout, self.slug, c))
            .collect()
    }

    /// The stop's `Design checks:` block.
    #[must_use]
    pub fn stop_lines(&self) -> Vec<String> {
        lines(&self.outcomes(), &self.state, &self.layout.root)
    }
}

/// The architect's answer to a pass-back: finding IDs fixed and marked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Verdict {
    /// The findings fixed, each a check and its number.
    pub fixed: Vec<(Check, usize)>,
    /// The findings left for the user, each a check and its number.
    pub needs_user: Vec<(Check, usize)>,
}

fn parse_ids(list: Option<&str>) -> Result<Vec<(Check, usize)>, String> {
    let mut out = Vec::new();
    for item in list.into_iter().flat_map(|l| l.split(',')) {
        let item = item.trim();
        if item == "-" {
            continue;
        }
        let id = Check::ALL
            .into_iter()
            .find_map(|c| finding_id(item, c).map(|n| (c, n)))
            .ok_or_else(|| format!("'{item}' is no finding ID; give them as C1,Z2 or -"))?;
        out.push(id);
    }
    Ok(out)
}

impl Verdict {
    /// Reads the comma-separated ID lists (`C1,z2` or `-`).
    ///
    /// # Errors
    /// An item that is neither `-` nor a finding ID.
    pub fn parse(fixed: Option<&str>, needs_user: Option<&str>) -> Result<Verdict, String> {
        Ok(Verdict {
            fixed: parse_ids(fixed)?,
            needs_user: parse_ids(needs_user)?,
        })
    }

    /// The distinct fixed IDs of `check` within `1..=shown`, minus those also
    /// marked for the user.
    #[must_use]
    pub fn fixed_count(&self, check: Check, shown: usize) -> u64 {
        let ids: BTreeSet<usize> = self
            .fixed
            .iter()
            .filter(|(c, n)| *c == check && (1..=shown).contains(n))
            .filter(|id| !self.needs_user.contains(id))
            .map(|(_, n)| *n)
            .collect();
        ids.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(spec_diff: bool) -> (tempfile::TempDir, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let rd = layout.run_dir("demo");
        std::fs::create_dir_all(&rd).unwrap();
        if spec_diff {
            std::fs::write(rd.join("spec-diff.md"), "# demo — spec diff (rev 2)\n").unwrap();
        }
        std::fs::write(
            rd.join("architecture.md"),
            "# demo — architecture (rev 3)\n",
        )
        .unwrap();
        (dir, layout)
    }

    fn write(layout: &Layout, file: &str, stamp: &str, findings: &str) {
        let text = format!("# demo — check\n{stamp}\n## Paraphrase\nx\n{findings}");
        std::fs::write(layout.run_dir("demo").join(file), text).unwrap();
    }

    const CURRENT: &str = "Checked: spec-diff.md rev 2, architecture.md rev 3";

    /// A result stamped with the current revisions is read.
    #[test]
    fn ut_outcome_reads_a_current_result() {
        let (_d, l) = run(true);
        write(
            &l,
            "check-comprehension.md",
            CURRENT,
            "Findings:\n- a\n- b\n",
        );
        let o = outcome(&l, "demo", Check::Comprehension);
        assert_eq!(o.findings, Some(vec!["a".to_owned(), "b".to_owned()]));
    }

    /// GA-R-159 — a current result with an empty `Findings:` list is a result
    /// without findings.
    #[test]
    fn ut_outcome_without_findings_is_empty() {
        let (_d, l) = run(true);
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n\n");
        assert_eq!(outcome(&l, "demo", Check::ZoomOut).findings, Some(vec![]));
    }

    /// GA-E-029 — a result stamped for other revisions counts as no result.
    #[test]
    fn ut_outcome_of_a_stale_result_is_none() {
        let (_d, l) = run(true);
        for stamp in [
            "Checked: spec-diff.md rev 1, architecture.md rev 3",
            "Checked: spec-diff.md rev 2, architecture.md rev 2",
        ] {
            write(&l, "check-zoom-out.md", stamp, "Findings:\n- a\n");
            assert_eq!(
                outcome(&l, "demo", Check::ZoomOut).findings,
                None,
                "{stamp}"
            );
        }
    }

    /// GA-R-157 — a check without a result file, or a file without `Findings:`,
    /// did not run.
    #[test]
    fn ut_outcome_without_a_file_is_none() {
        let (_d, l) = run(true);
        assert_eq!(outcome(&l, "demo", Check::Comprehension).findings, None);
        write(&l, "check-comprehension.md", CURRENT, "");
        assert_eq!(outcome(&l, "demo", Check::Comprehension).findings, None);
    }

    /// GA-E-029 — without `spec-diff.md` the stamp reads `rev -`.
    #[test]
    fn ut_outcome_without_spec_diff_reads_rev_dash() {
        let (_d, l) = run(false);
        write(
            &l,
            "check-comprehension.md",
            "Checked: spec-diff.md rev -, architecture.md rev 3",
            "Findings:\n- a\n",
        );
        assert_eq!(
            outcome(&l, "demo", Check::Comprehension).findings,
            Some(vec!["a".to_owned()])
        );
    }

    const A: &str = ".ferrule/runs/demo/check-comprehension.md";
    const B: &str = ".ferrule/runs/demo/check-zoom-out.md";

    /// The stop's block over the two result files and the loop file.
    fn block(
        loop_file: &str,
        comprehension: Option<&[&str]>,
        zoom_out: Option<&[&str]>,
    ) -> Vec<String> {
        let (_d, l) = run(true);
        for (check, findings) in [
            (Check::Comprehension, comprehension),
            (Check::ZoomOut, zoom_out),
        ] {
            if let Some(f) = findings {
                let items = f.iter().fold(String::new(), |s, f| s + "- " + f + "\n");
                write(&l, check.file(), CURRENT, &format!("Findings:\n{items}"));
            }
        }
        std::fs::write(l.run("demo").path(Artifact::CheckLoop), loop_file).unwrap();
        Loop::load(&l, "demo").stop_lines()
    }

    /// GA-R-152, GA-R-153, GA-R-157, GA-R-159 — the block counts per check,
    /// numbers findings per check and names relative paths.
    #[test]
    fn ut_lines_number_findings_per_check() {
        assert_eq!(
            block("", Some(&["a", "b"]), Some(&[])),
            [
                "Design checks:".to_owned(),
                format!("- comprehension: 2 findings · {A} · runs 1, fixed 0"),
                format!("- zoom-out: none found · {B} · runs 1, fixed 0"),
                "- C1 a".to_owned(),
                "- C2 b".to_owned(),
            ]
        );
        assert_eq!(
            block("", None, Some(&["z"])),
            [
                "Design checks:".to_owned(),
                "- comprehension: did not run · runs 1, fixed 0".to_owned(),
                format!("- zoom-out: 1 finding · {B} · runs 1, fixed 0"),
                "- Z1 z".to_owned(),
            ]
        );
    }

    /// GA-R-182 — each check line ends with the runs and the fixed count.
    #[test]
    fn ut_lines_end_each_check_with_runs_and_fixed() {
        let got = block(
            "Run: 2\nFixed: comprehension 1, zoom-out 0\n",
            Some(&[]),
            Some(&[]),
        );
        assert_eq!(
            got,
            [
                "Design checks:".to_owned(),
                format!("- comprehension: none found · {A} · runs 2, fixed 1"),
                format!("- zoom-out: none found · {B} · runs 2, fixed 0"),
            ]
        );
    }

    /// GA-R-182 — a loop at its cap with a finding says so on each check line.
    #[test]
    fn ut_lines_mark_the_cap() {
        let got = block(&format!("Run: {CAP}\n"), Some(&["a"]), None);
        assert!(
            got[1].ends_with(&format!(" · runs {CAP}, fixed 0 · cap reached")),
            "{got:?}"
        );
        assert!(
            got[2].ends_with(&format!("did not run · runs {CAP}, fixed 0 · cap reached")),
            "{got:?}"
        );
    }

    /// GA-R-157 — a check without a result in the last run says `did not run`.
    #[test]
    fn ut_lines_say_did_not_run_only_for_the_last_run() {
        let got = block("", None, Some(&[]));
        assert_eq!(got[1], "- comprehension: did not run · runs 1, fixed 0");
        let got = block("", Some(&[]), Some(&[]));
        assert!(!got.iter().any(|l| l.contains("did not run")), "{got:?}");
    }

    /// GA-R-152 — marked findings number on after the last run's, all C before Z.
    #[test]
    fn ut_lines_number_marked_findings_after_the_last_runs() {
        let got = block("Needs user:\n- Z zm\n- C cm\n", Some(&["a", "b"]), None);
        assert_eq!(
            got[3..],
            [
                "- C1 a",
                "- C2 b",
                "- C3 (needs user) cm",
                "- Z1 (needs user) zm"
            ]
        );
    }

    /// The events of every step, in order.
    fn events(steps: &[Step<'_>]) -> Vec<Logged> {
        steps.iter().flat_map(|s| s.events().to_vec()).collect()
    }

    /// GA-R-166 — marked findings count in `findings` and can be named.
    #[test]
    fn ut_pending_counts_marked_findings() {
        let (_d, l) = run(true);
        write(
            &l,
            "check-comprehension.md",
            CURRENT,
            "Findings:\n- a\n- b\n",
        );
        std::fs::write(
            l.run("demo").path(Artifact::CheckLoop),
            "Needs user:\n- C m\n",
        )
        .unwrap();
        let lp = Loop::load(&l, "demo");
        assert_eq!(lp.approved().events()[0].findings, 3);
        let got = events(&lp.changed("fix C3"));
        assert_eq!((got[0].findings, got[0].changed), (3, 1));
    }

    /// GA-E-036 — a finding named more than once counts once.
    #[test]
    fn ut_named_counts_distinct_ids() {
        assert_eq!(named("C2 C2 c2", Check::Comprehension, 3), 1);
    }

    /// GA-E-034 — the letter's case does not matter.
    #[test]
    fn ut_named_ignores_case() {
        assert_eq!(named("c2", Check::Comprehension, 3), 1);
    }

    /// GA-E-035 — an ID counts only as a whole word.
    #[test]
    fn ut_named_whole_words_only() {
        assert_eq!(named("C2,", Check::Comprehension, 30), 1);
        assert_eq!(named("(C2)", Check::Comprehension, 30), 1);
        for w in ["C2a", "C02", "C0"] {
            assert_eq!(named(w, Check::Comprehension, 30), 0, "{w}");
        }
        assert_eq!(named("C20", Check::Comprehension, 3), 0);
    }

    /// GA-E-033 — an ID the stop did not show does not count.
    #[test]
    fn ut_named_ignores_ids_not_shown() {
        assert_eq!(named("C4", Check::Comprehension, 3), 0);
    }

    #[test]
    fn ut_named_ignores_the_other_letter() {
        assert_eq!(named("Z1", Check::Comprehension, 3), 0);
    }

    /// GA-R-167 — a check without a result logs nothing.
    #[test]
    fn ut_pending_skips_a_check_without_result() {
        let (_d, l) = run(true);
        write(&l, "check-comprehension.md", CURRENT, "Findings:\n- a\n");
        let step = Loop::load(&l, "demo").approved();
        assert_eq!(step.events().len(), 1);
        assert_eq!(step.events()[0].check, Check::Comprehension);
    }

    #[test]
    fn ut_pending_change_counts_named() {
        let (_d, l) = run(true);
        write(
            &l,
            "check-comprehension.md",
            CURRENT,
            "Findings:\n- a\n- b\n",
        );
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- z\n");
        let got = events(&Loop::load(&l, "demo").changed("fix C1, C2 and Z1"));
        assert_eq!(
            got,
            [
                Logged {
                    check: Check::Comprehension,
                    findings: 2,
                    changed: 2,
                    fixed: 0,
                    round: None
                },
                Logged {
                    check: Check::ZoomOut,
                    findings: 1,
                    changed: 1,
                    fixed: 0,
                    round: None
                },
            ]
        );
    }

    #[test]
    fn ut_pending_approve_logs_zero() {
        let (_d, l) = run(true);
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- z\n");
        let lp = Loop::load(&l, "demo");
        assert_eq!(lp.approved().events()[0].changed, 0);
        assert_eq!(lp.abandoned()[0].changed, 0);
    }

    #[test]
    fn ut_clear_removes_both_and_tolerates_absent() {
        let (_d, l) = run(true);
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n");
        clear(&l, "demo").unwrap();
        for c in Check::ALL {
            assert!(!l.run_dir("demo").join(c.file()).exists());
        }
        clear(&l, "demo").unwrap();
    }

    #[test]
    fn ut_logged_args() {
        let l = Logged {
            check: Check::ZoomOut,
            findings: 3,
            changed: 1,
            fixed: 0,
            round: None,
        };
        assert_eq!(l.args(), ["scope=zoom-out", "findings=3", "changed=1"]);
    }

    /// GA-R-183 — a round event carries `fixed` and `round` in place of `changed`.
    #[test]
    fn ut_logged_round_args() {
        let l = Logged {
            check: Check::Comprehension,
            findings: 2,
            changed: 0,
            fixed: 1,
            round: Some(2),
        };
        assert_eq!(
            l.args(),
            ["scope=comprehension", "findings=2", "fixed=1", "round=2"]
        );
    }

    #[test]
    fn ut_mark_puts_the_line_on_its_own_line() {
        let (_d, l) = run(true);
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- a");
        assert!(!is_marked(&l, "demo", Check::ZoomOut));
        mark(&l, "demo", Check::ZoomOut).unwrap();
        assert!(is_marked(&l, "demo", Check::ZoomOut));
        let text = std::fs::read_to_string(l.run_dir("demo").join("check-zoom-out.md")).unwrap();
        assert!(text.ends_with("- a\nLogged: change\n"), "{text}");
        mark(&l, "demo", Check::Comprehension).unwrap();
    }

    #[test]
    fn ut_marked_result_still_reads_and_is_not_pending() {
        let (_d, l) = run(true);
        write(&l, "check-comprehension.md", CURRENT, "Findings:\n- a\n");
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- z\n");
        mark(&l, "demo", Check::Comprehension).unwrap();
        let o = outcome(&l, "demo", Check::Comprehension);
        assert_eq!(o.findings, Some(vec!["a".to_owned()]));
        let step = Loop::load(&l, "demo").approved();
        assert_eq!(step.events().len(), 1);
        assert_eq!(step.events()[0].check, Check::ZoomOut);
    }

    #[test]
    fn ut_clear_counts_removed_files() {
        let (_d, l) = run(true);
        write(&l, "check-comprehension.md", CURRENT, "Findings:\n");
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n");
        assert_eq!(clear(&l, "demo").unwrap(), 2);
        assert_eq!(clear(&l, "demo").unwrap(), 0);
    }

    fn full_loop() -> State {
        let mark = |check: Check, text: &str| Marked {
            check,
            text: text.to_owned(),
        };
        State {
            run: 2,
            passed_back: Some(2),
            results: [Some(2), None],
            passed: vec![
                mark(Check::Comprehension, "a b"),
                mark(Check::Comprehension, "c"),
                mark(Check::ZoomOut, "z"),
            ],
            fixed: [1, 4],
            needs_user: vec![
                mark(Check::Comprehension, "m one"),
                mark(Check::ZoomOut, "m two"),
            ],
        }
    }

    /// An absent loop file reads as the first run of a fresh loop.
    #[test]
    fn ut_loop_absent_file_is_fresh() {
        let (_d, l) = run(true);
        assert_eq!(Loop::load(&l, "demo").state, State::fresh());
    }

    /// A saved loop reads back whole, both lists with two items.
    #[test]
    fn ut_loop_round_trips_through_its_file() {
        let (_d, l) = run(true);
        let state = full_loop();
        state.save(&l, "demo").unwrap();
        assert_eq!(Loop::load(&l, "demo").state, state);
    }

    /// An unreadable line keeps the fresh value of its field.
    #[test]
    fn ut_loop_unreadable_line_keeps_the_fresh_value() {
        let (_d, l) = run(true);
        let text = "Run: x\nPassed back: 2\nResults: comprehension q, zoom-out 3\nFixed: comprehension 5\n";
        std::fs::write(l.run("demo").path(Artifact::CheckLoop), text).unwrap();
        let lp = Loop::load(&l, "demo").state;
        assert_eq!(lp.run, 1);
        assert_eq!(lp.passed_back, Some(2));
        assert_eq!(lp.results, [None, Some(3)]);
        assert_eq!(lp.fixed, [5, 0]);
    }

    /// Removing an absent loop file is no error.
    #[test]
    fn ut_loop_remove_of_an_absent_file_is_ok() {
        let (_d, l) = run(true);
        Loop::load(&l, "demo").approved().apply().unwrap();
        full_loop().save(&l, "demo").unwrap();
        Loop::load(&l, "demo").approved().apply().unwrap();
        assert!(!l.run("demo").path(Artifact::CheckLoop).exists());
    }

    /// Passing back copies counts and findings by check.
    #[test]
    fn ut_pass_back_copies_results_and_findings() {
        let (_d, l) = run(true);
        write(
            &l,
            "check-comprehension.md",
            CURRENT,
            "Findings:\n- a\n- b\n",
        );
        let got = Loop::load(&l, "demo").checks_done().unwrap();
        assert_eq!(
            got,
            AfterChecks::PassBack {
                check_run: 1,
                results: vec![l.run("demo").path(Artifact::Check(Check::Comprehension))],
            }
        );
        let lp = Loop::load(&l, "demo").state;
        assert_eq!(lp.results, [Some(2), None]);
        assert_eq!(lp.passed_back, Some(1));
        assert_eq!(
            lp.passed(Check::Comprehension).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(lp.passed(Check::ZoomOut).count(), 0);
        assert_eq!(lp.marked(Check::ZoomOut).count(), 0);

        let (_d, l) = run(true);
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- z\n");
        Loop::load(&l, "demo").checks_done().unwrap();
        let lp = Loop::load(&l, "demo").state;
        assert_eq!(lp.results, [None, Some(1)]);
        assert_eq!(lp.passed(Check::Comprehension).count(), 0);
        assert_eq!(lp.passed(Check::ZoomOut).collect::<Vec<_>>(), ["z"]);

        // The order of the outcomes does not matter either.
        let mut lp = State::fresh();
        let outcome = |check, findings| Outcome {
            check,
            path: PathBuf::new(),
            findings,
        };
        lp.pass_back(&[
            outcome(Check::ZoomOut, None),
            outcome(Check::Comprehension, Some(vec!["a".to_owned()])),
        ]);
        assert_eq!(lp.results, [Some(1), None]);
        assert_eq!(lp.passed(Check::Comprehension).collect::<Vec<_>>(), ["a"]);
    }

    /// The cap is reached on the third run with a finding only.
    #[test]
    fn ut_cap_reached_needs_the_third_run_and_a_finding() {
        let done = |number: u32, findings: &str| {
            let (_d, l) = run(true);
            write(&l, "check-comprehension.md", CURRENT, findings);
            let file = l.run("demo").path(Artifact::CheckLoop);
            std::fs::write(file, format!("Run: {number}\n")).unwrap();
            let lines = Loop::load(&l, "demo").stop_lines();
            let after = Loop::load(&l, "demo").checks_done().unwrap();
            (
                lines[1].ends_with("cap reached"),
                after == AfterChecks::Stop,
            )
        };
        assert_eq!(done(2, "Findings:\n- a\n"), (false, false));
        assert_eq!(done(CAP, "Findings:\n- a\n"), (true, true));
        assert_eq!(done(CAP, "Findings:\n"), (false, true));
    }

    /// A pending pass-back is relayed again from the loop file, which stays.
    #[test]
    fn ut_loop_checks_done_repeats_a_pending_pass_back() {
        let (_d, l) = run(true);
        full_loop().save(&l, "demo").unwrap();
        let got = Loop::load(&l, "demo").checks_done().unwrap();
        assert_eq!(
            got,
            AfterChecks::PassBack {
                check_run: 2,
                results: vec![l.run("demo").path(Artifact::Check(Check::Comprehension))],
            }
        );
        assert_eq!(Loop::load(&l, "demo").state, full_loop());
    }

    /// GA-R-183 — `ready` after a pass-back logs a round event per result,
    /// keeps the marked findings once each and starts the next run.
    #[test]
    fn ut_loop_ready_goes_on_after_a_pass_back() {
        let (_d, l) = run(true);
        full_loop().save(&l, "demo").unwrap();
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n");
        let verdict = Verdict::parse(Some("C1"), Some("C2,c2")).unwrap();
        let (number, step) = Loop::load(&l, "demo").ready(&verdict);
        assert_eq!(number, 3);
        assert_eq!(
            step.events(),
            [Logged {
                check: Check::Comprehension,
                findings: 2,
                changed: 0,
                fixed: 1,
                round: Some(2),
            }]
        );
        assert_eq!(Loop::load(&l, "demo").state, full_loop());
        assert_eq!(step.apply().unwrap(), 1);
        let lp = Loop::load(&l, "demo").state;
        assert_eq!((lp.run, lp.passed_back, lp.fixed), (3, None, [2, 4]));
        assert_eq!(
            lp.marked(Check::Comprehension).collect::<Vec<_>>(),
            ["m one", "c"]
        );
    }

    /// `ready` without a pending pass-back logs nothing and starts again at
    /// check run 1.
    #[test]
    fn ut_loop_ready_starts_again_without_a_pass_back() {
        let (_d, l) = run(true);
        let mut state = full_loop();
        state.passed_back = None;
        state.save(&l, "demo").unwrap();
        let (number, step) = Loop::load(&l, "demo").ready(&Verdict::default());
        assert_eq!(number, 1);
        assert!(step.events().is_empty());
        step.apply().unwrap();
        assert_eq!(Loop::load(&l, "demo").state, State::fresh());
    }

    /// GA-E-039 — a step of a `change` answer marks its own check only, and a
    /// marked check is logged no more.
    #[test]
    fn ut_loop_changed_marks_one_check_per_step() {
        let (_d, l) = run(true);
        write(&l, "check-comprehension.md", CURRENT, "Findings:\n- a\n");
        write(&l, "check-zoom-out.md", CURRENT, "Findings:\n- z\n");
        let lp = Loop::load(&l, "demo");
        assert!(lp.already_logged().is_empty());
        assert_eq!(lp.changed("C1")[0].apply().unwrap(), 0);
        assert_eq!(lp.already_logged(), [Check::Comprehension]);
        let rest = events(&lp.changed("C1"));
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].check, Check::ZoomOut);
    }

    /// GA-E-042 — a run abandoned during a pass-back counts the passed-back
    /// run, with no round event.
    #[test]
    fn ut_loop_abandoned_counts_the_passed_back_run() {
        let (_d, l) = run(true);
        full_loop().save(&l, "demo").unwrap();
        let got = Loop::load(&l, "demo").abandoned();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].check, got[0].findings), (Check::Comprehension, 2));
        assert_eq!((got[0].changed, got[0].round), (0, None));
    }

    /// A loop file that cannot be replaced stays, and the error names the
    /// temporary file.
    #[test]
    fn ut_loop_file_is_replaced_or_kept() {
        let (_d, l) = run(true);
        full_loop().save(&l, "demo").unwrap();
        let tmp = l.run_dir("demo").join("check-loop.md.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let (_, step) = Loop::load(&l, "demo").ready(&Verdict::default());
        let error = step.apply().unwrap_err().to_string();
        assert!(error.contains("check-loop.md.tmp"), "{error}");
        assert_eq!(Loop::load(&l, "demo").state, full_loop());
    }

    /// Verdict lists take IDs in either case and `-`.
    #[test]
    fn ut_verdict_parse_takes_ids_and_dash() {
        let v = Verdict::parse(Some("C1, z2"), Some("-")).unwrap();
        assert_eq!(v.fixed, [(Check::Comprehension, 1), (Check::ZoomOut, 2)]);
        assert!(v.needs_user.is_empty());
        assert_eq!(Verdict::parse(None, None).unwrap(), Verdict::default());
    }

    /// A malformed item is refused with its text.
    #[test]
    fn ut_verdict_parse_refuses_a_malformed_item() {
        for bad in ["C01", "X1", "C"] {
            let e = Verdict::parse(Some(bad), None).unwrap_err();
            assert!(e.contains(&format!("'{bad}' is no finding ID")), "{e}");
        }
    }

    /// GA-E-043 — an ID the passed-back run did not report counts as neither fixed nor marked.
    #[test]
    fn ut_fixed_count_skips_ids_the_run_did_not_report() {
        let v = Verdict::parse(Some("C1,C1,C3,Z1"), None).unwrap();
        assert_eq!(v.fixed_count(Check::Comprehension, 2), 1);
        assert_eq!(v.fixed_count(Check::ZoomOut, 0), 0);
    }

    /// GA-E-044 — an ID named both fixed and `Needs user` counts as marked only.
    #[test]
    fn ut_fixed_count_skips_ids_also_marked() {
        let v = Verdict::parse(Some("C1,C2"), Some("c2")).unwrap();
        assert_eq!(v.fixed_count(Check::Comprehension, 2), 1);
    }
}
