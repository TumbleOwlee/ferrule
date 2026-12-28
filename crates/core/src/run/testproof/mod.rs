//! Test proof: which tests a commit adds, removes or rewrites, and which
//! tests a test run reports failed, per configured test command.

mod detect;
mod syntax;
mod template;

use crate::card::entry::Entry;
use detect::Detector;

use std::path::Path;
use std::time::Duration;

use crate::card::board::{State, WriteError};
use crate::card::typed::{Name, Typed};
use crate::config::Step;
use crate::config::{RawTest, TestCommandConfig};
use crate::run::commit::CommitRefused;
use crate::run::gauntlet;
use crate::store::{Board, Reader};
use template::{Escape, Template};

/// The tests a diff adds, removes or rewrites, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestChanges {
    /// New tests.
    pub added: Vec<String>,
    /// Tests that are gone.
    pub removed: Vec<String>,
    /// Tests that keep their name with a changed body.
    pub rewritten: Vec<String>,
}

/// What the commit checks need: the configured test commands and the
/// replacements named.
#[derive(Debug, Clone, Copy)]
pub struct TestCheck<'a> {
    /// The project's test commands.
    pub commands: &'a TestCommands,
    /// `--replaced <old>=<new>`.
    pub replaced: &'a [(String, String)],
}

/// Why a stage commit applied a test check to no test of some command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skipped {
    /// No test command is configured.
    NoCommand,
    /// Commands declaring no test files and pattern; their prefixes, empty
    /// when unprefixed.
    NoDetection(Vec<String>),
}

/// Refuses unproven new tests and unreplaced removals or rewrites; proofs
/// are read from `card` only.
///
/// # Errors
///
/// The state database failed.
pub fn check(
    r: &Reader<'_>,
    card: &str,
    changes: &TestChanges,
    replaced: &[(String, String)],
) -> rusqlite::Result<Result<(), CommitRefused>> {
    let events = r.events(card, &[Name::TestRed, Name::TestPins])?;
    let proven: Vec<&str> = events
        .iter()
        .filter_map(|e| match e.typed() {
            Typed::TestRed { test: Some(t), .. } | Typed::TestPins { test: Some(t) } => Some(t),
            _ => None,
        })
        .collect();
    let own = |t: &String| replaced.iter().any(|(old, new)| old == t && new == t);
    let unproven: Vec<String> = changes
        .added
        .iter()
        .chain(changes.rewritten.iter().filter(|t| own(t)))
        .filter(|t| !proven.contains(&t.as_str()))
        .cloned()
        .collect();
    if !unproven.is_empty() {
        return Ok(Err(CommitRefused::TestUnproven { tests: unproven }));
    }
    let unreplaced: Vec<String> = changes
        .removed
        .iter()
        .chain(&changes.rewritten)
        .filter(|t| !replaced.iter().any(|(old, _)| old == *t))
        .cloned()
        .collect();
    if !unreplaced.is_empty() {
        return Ok(Err(CommitRefused::TestUnreplaced { tests: unreplaced }));
    }
    Ok(Ok(()))
}

/// Why `red` or `pins` records nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofRefused {
    /// There is no such card.
    Card,
    /// The card's state takes no proof.
    State(State),
    /// No test command is configured.
    NoCommand,
    /// The name starts with none of the configured prefixes.
    Prefix(Vec<String>),
    /// The run reported no failed test.
    NoFailure,
    /// The test command could not be started or timed out.
    Run,
}

/// The states a card takes proofs in.
fn takes_proofs(state: State) -> bool {
    matches!(state, State::InProgress | State::InReview)
}

/// The card's state check shared by `red` and `pins`.
fn gate(db: &Board, card: &str) -> rusqlite::Result<Result<(), ProofRefused>> {
    Ok(match db.read(|r| r.state(card))? {
        None => Err(ProofRefused::Card),
        Some(s) if !takes_proofs(s) => Err(ProofRefused::State(s)),
        Some(_) => Ok(()),
    })
}

/// Runs the tests matching `test` in `wt` with the test command its prefix
/// picks; logs one `test-red` for the named test when the run failed it.
///
/// # Errors
///
/// The state database failed.
pub fn red(
    db: &mut Board,
    wt: &Path,
    card: &str,
    commands: &TestCommands,
    test: &str,
    mutation: Option<&str>,
    now: &str,
) -> Result<Result<Vec<String>, ProofRefused>, WriteError> {
    if let Err(refused) = gate(db, card)? {
        return Ok(Err(refused));
    }
    let (command, bare) = match commands.pick(test) {
        Pick::Found { command, bare } => (command, bare),
        Pick::NoCommand => return Ok(Err(ProofRefused::NoCommand)),
        Pick::Prefix(p) => return Ok(Err(ProofRefused::Prefix(p))),
    };
    let Some((result, output)) = run_tests(wt, command, bare) else {
        return Ok(Err(ProofRefused::Run));
    };
    if !command.judge(bare, result, &output) {
        return Ok(Err(ProofRefused::NoFailure));
    }
    db.write(|w| {
        let entry = Entry::TestRed {
            test: test.to_owned(),
            mutation: mutation.map(str::to_owned),
        };
        w.record(card, &entry, now)
    })?;
    Ok(Ok(vec![test.to_owned()]))
}

/// The result and output of `command` for `test` in `wt`, `None` when it
/// could not start or timed out.
fn run_tests(
    wt: &Path,
    command: &TestCommand,
    test: &str,
) -> Option<(gauntlet::StepResult, String)> {
    let log = std::env::temp_dir().join(format!(
        "ferrule-red-{}-{}.log",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let step = Step {
        name: "red".to_owned(),
        cmd: command.argv(&[test]),
        timeout: command.timeout,
        coverage: None,
        at: vec![crate::config::Level::Full],
    };
    let result = gauntlet::run_step(wt, &step, &log);
    let output = std::fs::read_to_string(&log).ok();
    let _ = std::fs::remove_file(&log);
    match result {
        // A failing test run is the point; only an unstartable or timed-out one is not.
        Ok(r @ (gauntlet::StepResult::Ok | gauntlet::StepResult::Failed)) => {
            let out = output?;
            // The step runner writes this line right after its header line.
            let spawn_failed = out
                .lines()
                .nth(1)
                .is_some_and(|l| l.starts_with("ferrule: could not start "));
            (!spawn_failed).then_some((r, out))
        }
        _ => None,
    }
}

/// Logs `test-pins test=<test> -- <why>`.
///
/// # Errors
///
/// The state database failed.
pub fn pins(
    db: &mut Board,
    card: &str,
    commands: &TestCommands,
    test: &str,
    why: &str,
    now: &str,
) -> Result<Result<(), ProofRefused>, WriteError> {
    if let Err(refused) = gate(db, card)? {
        return Ok(Err(refused));
    }
    match commands.pick(test) {
        Pick::Found { .. } => {}
        Pick::NoCommand => return Ok(Err(ProofRefused::NoCommand)),
        Pick::Prefix(p) => return Ok(Err(ProofRefused::Prefix(p))),
    }
    let entry = Entry::TestPins {
        test: test.to_owned(),
        why: why.to_owned(),
    };
    db.write(|w| w.record(card, &entry, now))?;
    Ok(Ok(()))
}

/// The command tests run with: a template whose `{test}` stands for a test's
/// name, a repeat group or join for every name of a call, how a failure shows
/// in its output, how its tests are found in a diff, and the time it may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommand {
    prefix: Option<String>,
    template: Template,
    /// Source of the failure pattern, `{test}` still in it.
    failed: Option<String>,
    escape: Escape,
    /// How its tests are found in a diff; `None` when the settings do not say.
    pub detect: Option<Detector>,
    /// How long one call may take.
    pub timeout: Duration,
}

impl TestCommand {
    /// The prefix a test name carries for this command.
    #[must_use]
    pub fn prefix(&self) -> Option<&str> {
        self.prefix.as_deref()
    }

    /// The template expanded with the test names `bare`: `{test}` takes the
    /// first, a repeat group repeats per name, a join joins them all. With
    /// regex escaping each name is escaped first; the template's own text never.
    #[must_use]
    pub fn argv(&self, bare: &[&str]) -> Vec<String> {
        let names: Vec<_> = bare.iter().map(|n| self.escape.apply(n)).collect();
        let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
        self.template.argv(&names)
    }

    /// Whether one call takes many tests: `run` holds a repeat group or a join.
    #[must_use]
    pub fn batches(&self) -> bool {
        self.template.batches()
    }

    /// The indices of `bare` a call failed: none when it passed; else those
    /// the failure pattern names, every index when it names none.
    #[must_use]
    pub(crate) fn failures(
        &self,
        bare: &[&str],
        result: gauntlet::StepResult,
        output: &str,
    ) -> Vec<usize> {
        if matches!(result, gauntlet::StepResult::Ok) {
            return Vec::new();
        }
        let named: Vec<usize> = (0..bare.len())
            .filter(|&i| self.judge(bare[i], result, output))
            .collect();
        if named.is_empty() {
            (0..bare.len()).collect()
        } else {
            named
        }
    }

    /// Whether the run failed the test `bare`: with a failure pattern, any
    /// output line matches it; without, the command exited non-zero.
    #[must_use]
    pub(crate) fn judge(&self, bare: &str, result: gauntlet::StepResult, output: &str) -> bool {
        match &self.failed {
            Some(source) => regex::Regex::new(&source.replace("{test}", &regex::escape(bare)))
                .is_ok_and(|re| output.lines().any(|l| re.is_match(l))),
            None => matches!(result, gauntlet::StepResult::Failed),
        }
    }
}

/// `[test]`: the commands `stage red` and the stage checks run one test with,
/// checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "RawTest")]
pub struct TestCommands {
    /// The tables as configured; only the config tests read them.
    pub(crate) command: Vec<TestCommandConfig>,
    /// Shared by every command; only the config tests read it here, each
    /// command holds its own copy.
    pub(crate) timeout: Duration,
    commands: Vec<TestCommand>,
}

impl Default for TestCommands {
    fn default() -> Self {
        TestCommands {
            command: Vec::new(),
            timeout: RawTest::default().timeout,
            commands: Vec::new(),
        }
    }
}

impl TryFrom<RawTest> for TestCommands {
    type Error = String;

    fn try_from(raw: RawTest) -> Result<Self, String> {
        TestCommands::from_config(&raw)
    }
}

/// The command a test name picks.
#[derive(Debug)]
pub enum Pick<'a> {
    /// A command takes the name.
    Found {
        /// The command.
        command: &'a TestCommand,
        /// The name without the command's prefix.
        bare: &'a str,
    },
    /// No test command is configured.
    NoCommand,
    /// The name starts with none of these prefixes.
    Prefix(Vec<String>),
}

impl TestCommands {
    /// Compiles and checks the configured commands.
    ///
    /// # Errors
    ///
    /// A command with neither `{test}` nor a join in `run`, a plain `{test}`
    /// beside a repeat group or join, one of several without a prefix,
    /// a prefix starting another, a pattern that is no regular expression, a
    /// declaration pattern without a `name` group, or `files` and `declare`
    /// not set together, or an `escape` other than `regex`; the message names
    /// the command.
    pub(crate) fn from_config(test: &RawTest) -> Result<TestCommands, String> {
        let several = test.command.len() > 1;
        let mut commands = Vec::new();
        for (n, c) in test.command.iter().enumerate() {
            let who = c.prefix.as_ref().map_or_else(
                || format!("test command {}", n + 1),
                |p| format!("test command `{p}`"),
            );
            let template = Template::parse(&c.run)?;
            if several && c.prefix.as_deref().is_none_or(str::is_empty) {
                return Err(format!(
                    "{who} needs a prefix: several test commands are configured"
                ));
            }
            let check = |source: &str| regex::Regex::new(&source.replace("{test}", "x"));
            if let Some(f) = &c.failed {
                check(f).map_err(|e| format!("{who}: failed is no regular expression: {e}"))?;
            }
            let escape = match c.escape.as_deref() {
                None => Escape::AsGiven,
                Some("regex") => Escape::Regex,
                Some(v) => return Err(format!("{who}: escape must be `regex`, got `{v}`")),
            };
            if c.files.is_empty() != c.declare.is_none() {
                return Err(format!("{who}: files and declare go together"));
            }
            let detect = match &c.declare {
                Some(d) => {
                    let declare = regex::RegexBuilder::new(d)
                        .multi_line(true)
                        .build()
                        .map_err(|e| format!("{who}: declare is no regular expression: {e}"))?;
                    if !declare.capture_names().flatten().any(|g| g == "name") {
                        return Err(format!("{who}: declare needs a group named `name`"));
                    }
                    Some(Detector {
                        files: c.files.clone(),
                        declare,
                    })
                }
                None => None,
            };
            commands.push(TestCommand {
                prefix: c.prefix.clone().filter(|p| !p.is_empty()),
                template,
                failed: c.failed.clone(),
                escape,
                detect,
                timeout: test.timeout,
            });
        }
        for a in &commands {
            for b in &commands {
                if let (Some(pa), Some(pb)) = (&a.prefix, &b.prefix)
                    && !std::ptr::eq(a, b)
                    && pb.starts_with(pa.as_str())
                {
                    return Err(format!("test prefix `{pa}` is the start of `{pb}`"));
                }
            }
        }
        Ok(TestCommands {
            command: test.command.clone(),
            timeout: test.timeout,
            commands,
        })
    }

    /// The command whose prefix `name` starts with, and the name without it;
    /// a lone unprefixed command takes the name as given.
    #[must_use]
    pub fn pick<'a>(&'a self, name: &'a str) -> Pick<'a> {
        if self.commands.is_empty() {
            return Pick::NoCommand;
        }
        for command in &self.commands {
            if let Some(p) = command.prefix()
                && let Some(bare) = name.strip_prefix(p)
            {
                return Pick::Found { command, bare };
            }
        }
        match self.commands.as_slice() {
            [command] if command.prefix.is_none() => Pick::Found {
                command,
                bare: name,
            },
            _ => Pick::Prefix(self.prefixes()),
        }
    }

    /// The commands in the settings' order.
    pub fn iter(&self) -> impl Iterator<Item = &TestCommand> {
        self.commands.iter()
    }

    /// Whether no test command is configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// The configured prefixes, in order.
    #[must_use]
    pub fn prefixes(&self) -> Vec<String> {
        self.commands
            .iter()
            .filter_map(|c| c.prefix.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;
    use crate::config::{RawTest, TestCommandConfig};

    const NOW: &str = "2026-11-10T12:00";

    fn strings(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    fn cfg(prefix: Option<&str>, run: &[&str], failed: Option<&str>) -> TestCommandConfig {
        TestCommandConfig {
            prefix: prefix.map(str::to_owned),
            run: strings(run),
            failed: failed.map(str::to_owned),
            escape: None,
            files: Vec::new(),
            declare: None,
        }
    }

    fn cmds(list: Vec<TestCommandConfig>) -> TestCommands {
        let t = RawTest {
            command: list,
            timeout: Duration::from_secs(30),
        };
        TestCommands::from_config(&t).unwrap()
    }

    /// One command that runs the shell script, with `{test}` available to it.
    fn sh(prefix: Option<&str>, script: &str, failed: Option<&str>) -> TestCommands {
        cmds(vec![cfg(prefix, &["sh", "-c", script], failed)])
    }

    fn board(state: State) -> Board {
        let mut db = Board::memory().unwrap();
        db.write(|w| w.create("demo", State::Open, &[], NOW))
            .unwrap();
        db.write(|w| w.create("demo.s1", state, &[], NOW)).unwrap();
        db
    }

    fn lines(db: &Board, event: &str) -> Vec<String> {
        db.read(|r| r.log_lines("demo.s1", Some(event)))
            .unwrap()
            .into_iter()
            .map(|(_, body)| body)
            .collect()
    }

    fn red_in(
        db: &mut Board,
        commands: &TestCommands,
        name: &str,
    ) -> Result<Vec<String>, ProofRefused> {
        red(db, Path::new("."), "demo.s1", commands, name, None, NOW).unwrap()
    }

    /// GW-R-096 — the prefix picks the command and is stripped before substitution.
    #[test]
    fn ut_pick_strips_the_matching_prefix() {
        let c = cmds(vec![
            cfg(Some("cargo:"), &["cargo", "{test}"], None),
            cfg(Some("vitest:"), &["vt", "{test}"], None),
        ]);
        let Pick::Found { command, bare } = c.pick("vitest:adds two") else {
            panic!("no command");
        };
        assert_eq!(bare, "adds two");
        assert_eq!(command.argv(&[bare]), strings(&["vt", "adds two"]));
    }

    /// GW-R-104 — a lone unprefixed command takes the name as given.
    #[test]
    fn ut_pick_lone_command_takes_the_name_as_given() {
        let c = cmds(vec![cfg(None, &["go", "{test}"], None)]);
        assert!(matches!(c.pick("a::b"), Pick::Found { bare: "a::b", .. }));
    }

    /// GW-R-106 — a name with no configured prefix is refused, naming the prefixes.
    #[test]
    fn ut_pick_unmatched_name_names_the_prefixes() {
        let c = cmds(vec![
            cfg(Some("a:"), &["x", "{test}"], None),
            cfg(Some("b:"), &["y", "{test}"], None),
        ]);
        let Pick::Prefix(p) = c.pick("t") else {
            panic!("picked");
        };
        assert_eq!(p, strings(&["a:", "b:"]));
    }

    /// GW-R-106 — a lone prefixed command refuses a bare name.
    #[test]
    fn ut_pick_lone_prefixed_command_refuses_a_bare_name() {
        let c = cmds(vec![cfg(Some("a:"), &["x", "{test}"], None)]);
        assert!(matches!(c.pick("t"), Pick::Prefix(p) if p == ["a:"]));
        assert!(matches!(c.pick("a:t"), Pick::Found { bare: "t", .. }));
    }

    /// GW-E-029 — no configured command picks nothing, for `red` and `pins` alike.
    #[test]
    fn ut_pick_no_command() {
        let c = cmds(Vec::new());
        assert!(matches!(c.pick("t"), Pick::NoCommand));
        let mut db = board(State::InProgress);
        assert_eq!(red_in(&mut db, &c, "t"), Err(ProofRefused::NoCommand));
        let got = pins(&mut db, "demo.s1", &c, "t", "why", NOW).unwrap();
        assert_eq!(got, Err(ProofRefused::NoCommand));
        assert!(lines(&db, "test-pins").is_empty());
    }

    /// GW-R-110 — `pins` refuses an unprefixed name while prefixes exist and records nothing.
    #[test]
    fn ut_pins_refuses_an_unprefixed_name_while_prefixes_exist() {
        let c = cmds(vec![cfg(Some("a:"), &["x", "{test}"], None)]);
        let mut db = board(State::InProgress);
        let got = pins(&mut db, "demo.s1", &c, "t", "why", NOW).unwrap();
        assert_eq!(got, Err(ProofRefused::Prefix(strings(&["a:"]))));
        assert!(lines(&db, "test-pins").is_empty());
        let got = pins(&mut db, "demo.s1", &c, "a:t", "why", NOW).unwrap();
        assert_eq!(got, Ok(()));
        assert_eq!(lines(&db, "test-pins"), ["test-pins test=a:t why"]);
    }

    fn judged(command: &TestCommands, bare: &str, result: gauntlet::StepResult, out: &str) -> bool {
        let Pick::Found { command, .. } = command.pick(bare) else {
            panic!("no command");
        };
        command.judge(bare, result, out)
    }

    /// GA-R-186 — a failed call fails the tests whose pattern matches a line of its output.
    #[test]
    fn ut_failures_names_the_matching_tests() {
        let c = sh(None, "true {test,}", Some("^FAIL {test}$"));
        let command = c.iter().next().unwrap();
        let got = command.failures(
            &["a", "b", "c"],
            gauntlet::StepResult::Failed,
            "FAIL c\nok\nFAIL a\n",
        );
        assert_eq!(got, vec![0, 2]);
    }

    /// GA-R-185, GA-R-187 — a passed call fails none; a failed call naming none fails all.
    #[test]
    fn ut_failures_falls_back_to_every_test() {
        let c = sh(None, "true {test,}", Some("^FAIL {test}$"));
        let command = c.iter().next().unwrap();
        let names = ["a", "b"];
        let ok = gauntlet::StepResult::Ok;
        let failed = || gauntlet::StepResult::Failed;
        assert!(command.failures(&names, ok, "FAIL a\n").is_empty());
        assert_eq!(command.failures(&names, failed(), "nothing\n"), vec![0, 1]);
        let plain = sh(None, "true {test,}", None);
        let command = plain.iter().next().unwrap();
        assert_eq!(command.failures(&names, failed(), "FAIL a\n"), vec![0, 1]);
    }

    /// GW-R-107 — a failure pattern matches the output line by line.
    #[test]
    fn ut_judge_matches_the_pattern_line_by_line() {
        let c = sh(None, "true {test}", Some("^FAIL {test}$"));
        let ok = || gauntlet::StepResult::Ok;
        assert!(judged(&c, "t_x", ok(), "a\nFAIL t_x\nb"));
        assert!(!judged(&c, "t_x", ok(), "FAIL t_x extra\nFAIL t_y"));
    }

    /// GW-R-107 — the name is escaped inside the failure pattern.
    #[test]
    fn ut_judge_escapes_the_name() {
        let c = sh(None, "true {test}", Some("^FAIL {test}$"));
        let ok = || gauntlet::StepResult::Ok;
        assert!(judged(&c, "a.b", ok(), "FAIL a.b"));
        assert!(!judged(&c, "a.b", ok(), "FAIL aXb"));
    }

    /// GW-E-039 — with a failure pattern the exit code does not decide.
    #[test]
    fn ut_judge_pattern_ignores_exit_code() {
        let c = sh(None, "true {test}", Some("^FAIL {test}$"));
        assert!(!judged(&c, "t", gauntlet::StepResult::Failed, "boom"));
        assert!(judged(&c, "t", gauntlet::StepResult::Ok, "FAIL t"));
    }

    /// GW-R-098, GW-E-034, GW-E-030 — without a pattern the exit decides, whatever the output.
    #[test]
    fn ut_judge_without_pattern_reads_the_exit() {
        let c = sh(None, "true {test}", None);
        assert!(judged(&c, "t", gauntlet::StepResult::Failed, ""));
        assert!(!judged(&c, "t", gauntlet::StepResult::Ok, "FAIL t"));
    }

    /// GW-R-073, GW-R-096 — `red` runs the picked command with the bare name and logs the given name.
    #[test]
    fn ut_red_logs_the_named_test_with_its_prefix() {
        let c = cmds(vec![
            cfg(Some("a:"), &["sh", "-c", "exit 0 # {test}"], None),
            cfg(
                Some("b:"),
                &["sh", "-c", "echo 'not ok {test}'"],
                Some("^not ok {test}$"),
            ),
        ]);
        let mut db = board(State::InProgress);
        let got = red_in(&mut db, &c, "b:t_x");
        assert_eq!(got, Ok(vec!["b:t_x".to_owned()]));
        assert_eq!(lines(&db, "test-red"), ["test-red test=b:t_x"]);
        assert_eq!(red_in(&mut db, &c, "a:t_x"), Err(ProofRefused::NoFailure));
        assert_eq!(lines(&db, "test-red").len(), 1);
    }

    /// GW-R-073 — a mutation proof names the mutation on the one failure.
    #[test]
    fn ut_red_logs_a_mutation() {
        let c = sh(None, "exit 1 # {test}", None);
        let mut db = board(State::InProgress);
        let got = red(
            &mut db,
            Path::new("."),
            "demo.s1",
            &c,
            "t_x",
            Some("broke it"),
            NOW,
        )
        .unwrap();
        assert_eq!(got, Ok(vec!["t_x".to_owned()]));
        assert_eq!(
            lines(&db, "test-red"),
            ["test-red test=t_x mutation=\"broke it\""]
        );
    }

    /// GW-R-099 — a run past the command's timeout is refused with `Run`.
    #[test]
    fn ut_red_refuses_a_run_past_its_timeout() {
        let t = RawTest {
            command: vec![cfg(None, &["sh", "-c", "sleep 5 # {test}"], None)],
            timeout: Duration::from_secs(1),
        };
        let c = TestCommands::from_config(&t).unwrap();
        let mut db = board(State::InProgress);
        assert_eq!(red_in(&mut db, &c, "t"), Err(ProofRefused::Run));
        assert!(lines(&db, "test-red").is_empty());
    }

    /// A command that cannot start is `Run`, never a recorded failure.
    #[test]
    fn ut_red_refuses_an_unstartable_command() {
        let c = cmds(vec![cfg(None, &["ferrule-no-such-program-{test}"], None)]);
        let mut db = board(State::InProgress);
        assert_eq!(red_in(&mut db, &c, "t"), Err(ProofRefused::Run));
    }

    #[test]
    fn ut_red_refuses_a_missing_card_and_a_state() {
        let c = sh(None, "exit 1 # {test}", None);
        let mut db = board(State::Open);
        let got = red(&mut db, Path::new("."), "demo.s9", &c, "t", None, NOW).unwrap();
        assert_eq!(got, Err(ProofRefused::Card));
        assert_eq!(
            red_in(&mut db, &c, "t"),
            Err(ProofRefused::State(State::Open))
        );
        let got = pins(&mut db, "demo.s9", &c, "t", "why", NOW).unwrap();
        assert_eq!(got, Err(ProofRefused::Card));
        assert!(lines(&db, "test-red").is_empty());
    }

    fn log(db: &mut Board, card: &str, event: &str, args: &[&str]) {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        crate::card::board::testing::log(db, card, event, &args, NOW).unwrap();
    }

    fn checked(
        db: &Board,
        card: &str,
        changes: &TestChanges,
        replaced: &[(String, String)],
    ) -> Result<(), CommitRefused> {
        db.read(|r| check(r, card, changes, replaced)).unwrap()
    }

    fn added(names: &[&str]) -> TestChanges {
        TestChanges {
            added: strings(names),
            ..TestChanges::default()
        }
    }

    /// GW-R-075 — a `test-red` on another card leaves this card's test unproven.
    #[test]
    fn ut_check_reads_proofs_of_its_own_card_only() {
        let mut db = board(State::InReview);
        db.write(|w| w.create("demo.s2", State::InProgress, &[], NOW))
            .unwrap();
        log(&mut db, "demo.s2", "test-red", &["test=t_new"]);
        let got = checked(&db, "demo.s1", &added(&["t_new"]), &[]);
        assert_eq!(
            got,
            Err(CommitRefused::TestUnproven {
                tests: vec!["t_new".to_owned()]
            })
        );
        assert_eq!(checked(&db, "demo.s2", &added(&["t_new"]), &[]), Ok(()));
    }

    /// GW-R-069 — a proof counts only under the exact prefixed name.
    #[test]
    fn ut_check_matches_exact_prefixed_names() {
        let mut db = board(State::InReview);
        log(&mut db, "demo.s1", "test-red", &["test=a:t_one"]);
        log(
            &mut db,
            "demo.s1",
            "test-pins",
            &["test=a:t_two", "--", "why"],
        );
        let got = checked(
            &db,
            "demo.s1",
            &added(&["a:t_one", "a:t_two", "t_one", "b:t_one"]),
            &[],
        );
        assert_eq!(
            got,
            Err(CommitRefused::TestUnproven {
                tests: strings(&["t_one", "b:t_one"])
            })
        );
    }

    /// A `test-red` line without `test=` proves nothing.
    #[test]
    fn ut_check_ignores_a_test_red_without_test() {
        let mut db = board(State::InReview);
        log(&mut db, "demo.s1", "test-red", &["--", "t_new"]);
        let got = checked(&db, "demo.s1", &added(&["t_new"]), &[]);
        assert!(matches!(got, Err(CommitRefused::TestUnproven { .. })));
    }

    /// GW-E-033 — the argument vector has the template's length: ferrule adds no argument.
    #[test]
    fn ut_argv_adds_no_argument() {
        let c = cmds(vec![cfg(
            None,
            &["run", "--filter={test}", "x{test}y"],
            None,
        )]);
        let Pick::Found { command, bare } = c.pick("a::b") else {
            panic!("no command");
        };
        let argv = command.argv(&[bare]);
        assert_eq!(argv, strings(&["run", "--filter=a::b", "xa::by"]));
    }

    fn escaping(run: &[&str]) -> TestCommand {
        let c = TestCommandConfig {
            escape: Some("regex".into()),
            ..cfg(None, run, None)
        };
        cmds(vec![c]).commands.remove(0)
    }

    /// GW-R-132 — a plain `{test}`, a repeat group and a join all take escaped names.
    #[test]
    fn ut_argv_escapes_names_in_every_expansion() {
        let names = ["a.b", "c*"];
        assert_eq!(
            escaping(&["x", "{test}"]).argv(&names),
            strings(&["x", r"a\.b"])
        );
        assert_eq!(
            escaping(&["x", "{-t {test}}"]).argv(&names),
            strings(&["x", "-t", r"a\.b", "-t", r"c\*"])
        );
        assert_eq!(
            escaping(&["x", "{test|}"]).argv(&names),
            strings(&["x", r"a\.b|c\*"])
        );
    }

    /// GW-E-053 — a join's separator and the argument's own text pass as written.
    #[test]
    fn ut_argv_escapes_only_the_names() {
        assert_eq!(
            escaping(&["x", "--t=^a.{test|}$"]).argv(&["b.c", "d"]),
            strings(&["x", r"--t=^a.b\.c|d$"])
        );
    }

    /// GW-E-048 — without escaping, names pass as given in all three forms.
    #[test]
    fn ut_argv_without_escape_passes_names_as_given() {
        let names = ["a.b", "c*"];
        let plain = cmds(vec![cfg(None, &["x", "{test}"], None)]);
        assert_eq!(plain.commands[0].argv(&names), strings(&["x", "a.b"]));
        let group = cmds(vec![cfg(None, &["x", "{-t {test}}"], None)]);
        assert_eq!(
            group.commands[0].argv(&names),
            strings(&["x", "-t", "a.b", "-t", "c*"])
        );
        let join = cmds(vec![cfg(None, &["x", "{test|}"], None)]);
        assert_eq!(join.commands[0].argv(&names), strings(&["x", "a.b|c*"]));
    }

    /// GW-E-054 — an escape other than `regex` is refused, naming the command.
    #[test]
    fn ut_test_escape_must_be_regex() {
        let bad = |prefix: Option<&str>| {
            let t = RawTest {
                command: vec![TestCommandConfig {
                    escape: Some("glob".into()),
                    ..cfg(prefix, &["x", "{test}"], None)
                }],
                timeout: Duration::from_secs(30),
            };
            TestCommands::from_config(&t).unwrap_err()
        };
        assert_eq!(
            bad(None),
            "test command 1: escape must be `regex`, got `glob`"
        );
        assert_eq!(
            bad(Some("vt:")),
            "test command `vt:`: escape must be `regex`, got `glob`"
        );
    }

    /// Both escaping settings, the failure pattern `^FAIL {test}$` over a joined `run`.
    fn pattern_commands() -> [TestCommands; 2] {
        let run = ["sh", "-c", "true", "sh", "{test,}"];
        let plain = cfg(None, &run, Some("^FAIL {test}$"));
        let escaped = TestCommandConfig {
            escape: Some("regex".into()),
            ..plain.clone()
        };
        [cmds(vec![plain]), cmds(vec![escaped])]
    }

    /// GW-R-107 — a bracketed name in the failure pattern matches itself, not a character class.
    #[test]
    fn ut_judge_matches_a_bracketed_name_literally() {
        for c in pattern_commands() {
            let ok = gauntlet::StepResult::Ok;
            assert!(judged(&c, "test_x[a-b]", ok, "FAIL test_x[a-b]"));
            assert!(!judged(&c, "test_x[a-b]", ok, "FAIL test_xa"));
        }
    }

    /// GA-R-186 — a failed call names the bracketed test its output holds, not both.
    #[test]
    fn ut_failures_name_a_bracketed_name_alone() {
        for c in pattern_commands() {
            let command = c.iter().next().unwrap();
            let got = command.failures(
                &["test_x[a-b]", "test_xa"],
                gauntlet::StepResult::Failed,
                "FAIL test_x[a-b]\n",
            );
            assert_eq!(got, vec![0]);
        }
    }
}
