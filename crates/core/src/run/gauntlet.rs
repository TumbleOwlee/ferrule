//! The gauntlet: the project's build, lint and test steps from
//! `ferrule.toml`, run in a run's worktree. Everything they print goes to
//! the run's `gauntlet.log`. The caller reads one status line. A pass is
//! cached under the worktree's tree and the configured steps, so the same
//! tree passes again without running anything. A worktree with changes
//! beyond `HEAD` is dirty: its pass is never cached.

use crate::artifacts::Artifact;
use crate::artifacts::at;
use crate::card::entry::Entry;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rusqlite::{OptionalExtension, params};

use crate::config::{Config, Coverage, Level, Step};
use crate::git;
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::testproof::{TestCommand, TestCommands};
use crate::store::{Board, Reader, Writer};

/// What a gauntlet run came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Every step passed.
    Pass {
        /// The line coverage. `?` when no step measures it.
        cov: String,
        /// The commit the worktree is on.
        sha: String,
        /// The result comes from an earlier run on the same tree.
        cached: bool,
        /// The worktree differs from `HEAD`: the pass is not of the commit.
        dirty: bool,
        /// The level selected no configured step.
        no_step: bool,
    },
    /// A step failed. The ones after it did not run.
    Fail {
        /// The step's name.
        step: String,
        /// The commit the worktree is on.
        sha: String,
        /// The step ran out of time.
        timeout: bool,
        /// The file with the step's output.
        log: PathBuf,
    },
    /// The worktree is missing.
    NoWorktree,
    /// `ferrule.toml` names no steps.
    NoSteps,
}

impl Outcome {
    /// The `<verb>=refused` line when nothing could run: no worktree or no
    /// steps. `None` for a pass or a failed step.
    #[must_use]
    pub fn refusal(&self, verb: &'static str) -> Option<Refusal> {
        match self {
            Outcome::NoWorktree => Some(
                Refusal::new(verb, "no-worktree")
                    .hint("create it with: ferrule gate approve <slug> gate2"),
            ),
            Outcome::NoSteps => Some(
                Refusal::new(verb, "no-steps").hint("add [[gauntlet.step]] tables to ferrule.toml"),
            ),
            Outcome::Pass { .. } | Outcome::Fail { .. } => None,
        }
    }
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Outcome::Pass {
                cov,
                sha,
                cached,
                dirty,
                no_step,
            } => {
                write!(f, "gauntlet=pass cov={cov} sha={sha}")?;
                if *no_step {
                    write!(f, " steps=none")?;
                }
                if *cached {
                    write!(f, " cached")?;
                }
                if *dirty {
                    write!(f, " dirty")?;
                }
                Ok(())
            }
            Outcome::Fail {
                step,
                sha,
                timeout,
                log,
            } => {
                write!(f, "gauntlet=fail step={step} sha={sha}")?;
                if *timeout {
                    write!(f, " reason=timeout")?;
                }
                write!(f, " log={}", log.display())
            }
            Outcome::NoWorktree | Outcome::NoSteps => match self.refusal("gauntlet") {
                Some(r) => write!(f, "{r}"),
                None => Ok(()),
            },
        }
    }
}

/// The tree `git add -A` would stage in `wt`, through a copy of its index
/// so the worktree's own index stays untouched.
#[must_use]
pub fn tree(wt: &Path) -> Option<String> {
    let index = git::out(
        wt,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?;
    let tmp = tempfile_path(wt)?;
    if Path::new(&index).exists() {
        std::fs::copy(&index, &tmp).ok()?;
    }
    let with_index = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(wt)
            .args(args)
            .env("GIT_INDEX_FILE", &tmp)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    let tree = with_index(&["add", "-A", "."])
        .and_then(|_| with_index(&["write-tree"]))
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let _ = std::fs::remove_file(&tmp);
    tree.filter(|t| !t.is_empty())
}

/// Whether the worktree holds anything `HEAD` does not: its [`tree`]
/// differs from `HEAD^{tree}`, or either cannot be read.
#[must_use]
pub fn dirty(wt: &Path) -> bool {
    differs_from_head(wt, tree(wt).as_deref())
}

fn differs_from_head(wt: &Path, tree: Option<&str>) -> bool {
    let head = git::out(wt, &["rev-parse", "HEAD^{tree}"]);
    head.is_none() || head.as_deref() != tree
}

/// The cache key: the tree and the steps, so changing `ferrule.toml`'s
/// steps misses. The hash is ferrule's own, stable across Rust releases,
/// so a rebuilt binary still finds its cache.
fn cache_key(tree: &str, steps: &[Step]) -> String {
    format!("{tree}:{}", crate::install::hash(&format!("{steps:?}")))
}

/// A fresh path in the repository's git directory for a scratch index.
fn tempfile_path(wt: &Path) -> Option<PathBuf> {
    let dir = git::out(wt, &["rev-parse", "--path-format=absolute", "--git-dir"])?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    Some(Path::new(&dir).join(format!("ferrule-index-{}-{nanos}", std::process::id())))
}

/// Line coverage from a `cargo llvm-cov` summary: the third percentage on
/// its last `TOTAL` line.
#[must_use]
pub fn coverage(output: &str) -> Option<String> {
    let total = output.lines().rev().find(|l| l.starts_with("TOTAL"))?;
    total
        .split_whitespace()
        .filter(|w| w.ends_with('%'))
        .nth(2)
        .map(str::to_owned)
}

#[derive(Clone, Copy)]
pub(crate) enum StepResult {
    Ok,
    Failed,
    TimedOut,
}

/// Kills the step's whole process group. The child leads its own.
#[cfg(unix)]
pub(crate) fn kill_group(child: &std::process::Child) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Kills the step's process tree.
#[cfg(windows)]
pub(crate) fn kill_group(child: &std::process::Child) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn kill_group(_: &std::process::Child) {}

/// Runs one step with its output appended to `log`, killed after its
/// timeout.
pub(crate) fn run_step(wt: &Path, step: &Step, log: &Path) -> std::io::Result<StepResult> {
    let mut file = File::options()
        .append(true)
        .create(true)
        .open(log)
        .map_err(|e| at(log, e))?;
    writeln!(file, "### {}: {}", step.name, step.cmd.join(" ")).map_err(|e| at(log, e))?;
    let Some((program, args)) = step.cmd.split_first() else {
        return Ok(StepResult::Failed);
    };
    let mut note = file.try_clone()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(wt)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file);
    // Its own process group, so a timeout reaches what the step spawned.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            // The log is all the user is pointed at: it says why.
            writeln!(note, "ferrule: could not start {program}: {e}").map_err(|e| at(log, e))?;
            return Ok(StepResult::Failed);
        }
    };
    let deadline = Instant::now() + step.timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(if status.success() {
                StepResult::Ok
            } else {
                StepResult::Failed
            });
        }
        if Instant::now() >= deadline {
            kill_group(&child);
            let _ = child.kill();
            let _ = child.wait();
            return Ok(StepResult::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Which gauntlet run: its level, with what decides its base and checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Before a push. With `stage`, that stage's checks.
    Push {
        /// The stage whose checks also run.
        stage: Option<u32>,
    },
    /// `stage_tests`: also run the tests the diff since the review base adds.
    Review {
        /// Also run the tests the diff adds.
        stage_tests: bool,
    },
    /// Every step.
    Full,
}

/// What a gauntlet run covers.
#[derive(Debug, Clone, Copy)]
struct Steps<'a> {
    pub all: &'a [Step],
    pub level: Level,
    /// Also run the tests the diff since `base` adds or rewrites.
    pub stage_tests: bool,
    /// The commit the stage's diff, and a review point's `{crates}`, start from.
    pub base: Option<&'a str>,
    pub stack: Option<&'a str>,
    /// The stage commits before any review (batched or skipped):
    /// at push with `stage_tests`, the review-level steps run too, `{crates}` as
    /// the crates the stage's diff since `base` touches. None when it
    /// touches no crate or the stack is not Rust.
    pub unreviewed: bool,
    /// The `[test]` table the stage's new tests run with.
    pub test: &'a TestCommands,
}

/// Package names of the crates whose files differ between `base` and the
/// worktree, untracked included.
#[must_use]
pub fn crates(wt: &Path, base: &str) -> Vec<String> {
    let mut paths: Vec<String> = git::out(wt, &["diff", "--name-only", "-z", base])
        .unwrap_or_default()
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    paths.extend(untracked(wt, &[]));
    let mut names: Vec<String> = paths
        .iter()
        .filter_map(|p| package_of(wt, Path::new(p)))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Untracked, not ignored paths of `wt` matching `specs` (all when empty).
fn untracked(wt: &Path, specs: &[&str]) -> Vec<String> {
    let mut args = vec!["ls-files", "-z", "--others", "--exclude-standard"];
    if !specs.is_empty() {
        args.push("--");
        args.extend(specs);
    }
    // `-z`: git quotes non-ASCII paths otherwise.
    git::out(wt, &args)
        .unwrap_or_default()
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The `[package] name` of the nearest `Cargo.toml` above `path`, up to `wt`.
fn package_of(wt: &Path, path: &Path) -> Option<String> {
    let mut dir = wt.join(path);
    while dir.pop() && dir.starts_with(wt) {
        if let Ok(text) = std::fs::read_to_string(dir.join("Cargo.toml"))
            && let Ok(manifest) = text.parse::<toml::Table>()
            && let Some(name) = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
        {
            return Some(name.to_owned());
        }
    }
    None
}

/// The steps that run at `steps.level`, `{crates}` expanded.
fn selected(wt: &Path, steps: Steps<'_>) -> Vec<Step> {
    let rust = steps.stack == Some("rust");
    let crates = match (steps.level, steps.base) {
        (Level::Review, Some(base)) => crates(wt, base),
        (Level::Push, Some(base)) if steps.stage_tests => crates(wt, base),
        _ => Vec::new(),
    };
    let widen = steps.level == Level::Push
        && steps.stage_tests
        && steps.unreviewed
        && rust
        && !crates.is_empty();
    steps
        .all
        .iter()
        .filter(|s| {
            steps.level == Level::Full
                || s.at.contains(&steps.level)
                || (widen && s.at.contains(&Level::Review))
        })
        .map(|s| {
            let mut step = s.clone();
            step.cmd = s
                .cmd
                .iter()
                .flat_map(|a| {
                    if a != "{crates}" {
                        vec![a.clone()]
                    } else if !rust {
                        Vec::new()
                    } else if crates.is_empty() {
                        vec!["--workspace".to_owned()]
                    } else {
                        crates
                            .iter()
                            .flat_map(|c| ["-p".to_owned(), c.clone()])
                            .collect()
                    }
                })
                .collect();
            step
        })
        .collect()
}

/// One stage-check call of one test command.
#[derive(Debug, Clone)]
pub(crate) struct TestCall {
    /// `name` = `test:<name>` entries comma-joined. `cmd` = all names expanded.
    pub step: Step,
    /// Full names, prefix included, in call order.
    pub names: Vec<String>,
    pub command: TestCommand,
}

/// The tests a call failed and whether it timed out.
pub(crate) struct CallFailed {
    pub names: Vec<String>,
    pub timeout: bool,
}

impl TestCall {
    /// The call of `command` over `names`, prefix included.
    pub(crate) fn new(command: &TestCommand, names: Vec<String>) -> TestCall {
        let cut = command.prefix().map_or(0, str::len);
        let bare: Vec<&str> = names.iter().map(|n| &n[cut..]).collect();
        let step = Step {
            name: names
                .iter()
                .map(|n| format!("test:{n}"))
                .collect::<Vec<_>>()
                .join(","),
            cmd: command.argv(&bare),
            timeout: command.timeout,
            coverage: None,
            at: Vec::new(),
        };
        TestCall {
            step,
            names,
            command: command.clone(),
        }
    }

    /// Runs the call once, never split. A start the system refuses (length
    /// included) is `Failed` from `run_step`, so every test is named. A
    /// timeout names every test of the call.
    pub(crate) fn run(&self, wt: &Path, log: &Path) -> std::io::Result<Option<CallFailed>> {
        let before = std::fs::metadata(log)?.len();
        let all = || self.names.clone();
        match run_step(wt, &self.step, log)? {
            StepResult::Ok => Ok(None),
            StepResult::TimedOut => Ok(Some(CallFailed {
                names: all(),
                timeout: true,
            })),
            StepResult::Failed => {
                // The header lists every name; its bytes are not output.
                let header = format!("### {}: {}\n", self.step.name, self.step.cmd.join(" ")).len();
                let bytes = std::fs::read(log)?;
                let start = usize::try_from(before)
                    .unwrap_or(0)
                    .saturating_add(header)
                    .min(bytes.len());
                let rest = String::from_utf8_lossy(&bytes[start..]);
                let cut = self.command.prefix().map_or(0, str::len);
                let bare: Vec<&str> = self.names.iter().map(|n| &n[cut..]).collect();
                let names = self
                    .command
                    .failures(&bare, StepResult::Failed, &rest)
                    .into_iter()
                    .map(|i| self.names[i].clone())
                    .collect();
                Ok(Some(CallFailed {
                    names,
                    timeout: false,
                }))
            }
        }
    }
}

/// The calls that run the tests the stage's diff since `base` adds or
/// rewrites: commands in `ferrule.toml` order, names sorted within a command.
/// A command that batches takes all its tests in one call, any other one call
/// per test. Commands without test detection add none. A call's step has
/// `coverage: None`, `at: []` and its command's timeout.
fn stage_tests(wt: &Path, steps: Steps<'_>) -> Vec<TestCall> {
    let (true, Some(base)) = (steps.stage_tests, steps.base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for command in steps.test.iter() {
        let Some(detect) = &command.detect else {
            continue;
        };
        let specs = detect.pathspecs();
        let specs: Vec<&str> = specs.iter().map(String::as_str).collect();
        let mut args = vec!["diff", "--no-renames", "-U1000000", base, "--"];
        args.extend(&specs);
        let mut text = git::out(wt, &args).unwrap_or_default();
        for path in untracked(wt, &specs) {
            let added = git::bytes(
                wt,
                &[
                    "diff",
                    "--no-index",
                    "--no-renames",
                    "-U1000000",
                    "--",
                    "/dev/null",
                    &path,
                ],
                &[1],
            )
            .unwrap_or_default();
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(&added));
        }
        let changes = detect.changes(&text, command.prefix());
        let mut names = changes.added;
        names.extend(changes.rewritten);
        names.sort();
        names.dedup();
        if names.is_empty() {
            continue;
        }
        if command.batches() {
            out.push(TestCall::new(command, names));
        } else {
            out.extend(
                names
                    .into_iter()
                    .map(|name| TestCall::new(command, vec![name])),
            );
        }
    }
    out
}

/// The commit a run at `level` measures from: at push the base of `stage`,
/// at review the base of the first stage of the review point of the run's first
/// stage not yet done, none at full.
///
/// # Errors
///
/// The state database failed.
fn base(
    db: &Board,
    wt: &Path,
    run: &str,
    level: Level,
    stage: Option<u32>,
    main: &str,
) -> Result<Option<String>, crate::store::Error> {
    db.read(|r| {
        let me = match level {
            Level::Push => stage,
            Level::Review => {
                let first = r
                    .stages(run)?
                    .into_iter()
                    .filter(|card| card.state != crate::card::board::State::Done)
                    .map(|card| card.n)
                    .min();
                match first {
                    Some(n) => Some(match crate::run::tier::review_point(r, wt, run, n, main)? {
                        crate::run::tier::ReviewPoint::Batch(v) => v[0],
                        crate::run::tier::ReviewPoint::Stage(_)
                        | crate::run::tier::ReviewPoint::None => n,
                    }),
                    None => None,
                }
            }
            Level::Full => None,
        };
        match me {
            Some(n) => Ok(crate::run::stage_base(r, wt, run, n, main)?),
            None => Ok(None),
        }
    })
}

/// Whether `stage` commits before any review: its effective tier is batched
/// or skipped. The tier is read now. A later
/// promotion does not rerun the checks.
///
/// # Errors
///
/// The state database failed.
fn unreviewed(db: &Board, slug: &str, stage: u32) -> Result<bool, crate::store::Error> {
    db.read(|r| {
        Ok(crate::run::tier::effective(r, slug, stage)?.effective != crate::run::tier::Tier::Own)
    })
}

/// What a scope's run is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Derived {
    level: Level,
    base: Option<String>,
    stage_tests: bool,
    unreviewed: bool,
}

/// The level, base and checks of `scope` for `run`, its worktree at `wt`.
fn derive(
    db: &Board,
    wt: &Path,
    run: &str,
    scope: Scope,
    main: &str,
) -> Result<Derived, crate::store::Error> {
    let (level, stage, stage_tests) = match scope {
        Scope::Push { stage } => (Level::Push, stage, stage.is_some()),
        Scope::Review { stage_tests } => (Level::Review, None, stage_tests),
        Scope::Full => (Level::Full, None, false),
    };
    Ok(Derived {
        level,
        base: base(db, wt, run, level, stage, main)?,
        stage_tests,
        unreviewed: match stage {
            Some(n) => unreviewed(db, run, n)?,
            None => false,
        },
    })
}

/// Runs the gauntlet of `scope` in run `slug`'s worktree, its log at the run
/// directory's `gauntlet.log`. At the full level on a clean worktree the
/// result is logged on the run card.
///
/// # Errors
///
/// The state database, git or a step's log failed.
pub fn run(
    db: &mut Board,
    layout: &Layout,
    config: &Config,
    slug: &str,
    scope: Scope,
    force: bool,
    now: &str,
) -> Result<Outcome, Box<dyn std::error::Error + Send + Sync>> {
    let wt = db.read(|r| r.run(layout, slug).worktree())?;
    let log = layout.run(slug).path(Artifact::GauntletLog);
    let derived = derive(db, &wt, slug, scope, &config.main_branch)?;
    let steps = Steps {
        all: &config.gauntlet.step,
        level: derived.level,
        stage_tests: derived.stage_tests,
        base: derived.base.as_deref(),
        stack: config.stack.as_deref(),
        unreviewed: derived.unreviewed,
        test: &config.test,
    };
    let outcome = run_in(db, slug, &wt, &log, steps, force, now)?;
    if derived.level == Level::Full {
        match &outcome {
            Outcome::Pass {
                cov,
                sha,
                dirty: false,
                ..
            } => {
                let entry = Entry::GauntletPass {
                    cov: cov.clone(),
                    sha: sha.clone(),
                };
                db.write(|w| w.record(slug, &entry, now))?;
            }
            Outcome::Fail {
                step, sha, timeout, ..
            } if !dirty(&wt) => {
                let entry = Entry::GauntletFail {
                    step: step.clone(),
                    sha: sha.clone(),
                    timeout: *timeout,
                };
                db.write(|w| w.record(slug, &entry, now))?;
            }
            _ => {}
        }
    }
    Ok(outcome)
}

/// The coverage of the pass `run` cached under `key`.
fn cached(r: &Reader<'_>, run: &str, key: &str) -> rusqlite::Result<Option<String>> {
    r.conn()
        .query_row(
            "SELECT cov FROM gauntlet_cache WHERE run = ?1 AND tree = ?2",
            params![run, key],
            |r| r.get(0),
        )
        .optional()
}

/// Drops the pass `run` has cached.
fn clear(w: &Writer<'_>, run: &str) -> rusqlite::Result<()> {
    w.conn()
        .execute("DELETE FROM gauntlet_cache WHERE run = ?1", params![run])?;
    Ok(())
}

/// Caches a pass of `run` under `key`, replacing its earlier one.
fn store(w: &Writer<'_>, run: &str, key: &str, cov: &str, now: &str) -> rusqlite::Result<()> {
    w.conn().execute(
        "INSERT INTO gauntlet_cache (run, tree, cov, at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (run) DO UPDATE SET tree = excluded.tree, cov = excluded.cov, at = excluded.at",
        params![run, key, cov, now],
    )?;
    Ok(())
}

/// [`run`] without the card log.
fn run_in(
    db: &mut Board,
    run: &str,
    wt: &Path,
    log: &Path,
    steps: Steps<'_>,
    force: bool,
    now: &str,
) -> Result<Outcome, Box<dyn std::error::Error + Send + Sync>> {
    if !wt.is_dir() {
        return Ok(Outcome::NoWorktree);
    }
    if steps.level == Level::Full && steps.all.is_empty() {
        return Ok(Outcome::NoSteps);
    }
    let sha = git::short(wt, "HEAD").unwrap_or_default();
    let tree = tree(wt);
    let dirty = differs_from_head(wt, tree.as_deref());
    // The new tests run after the level's steps; they join the cache key, so
    // a pass is reused only for the same tests.
    let level = selected(wt, steps);
    let calls = stage_tests(wt, steps);
    if level.is_empty() && calls.is_empty() {
        return Ok(Outcome::Pass {
            cov: "?".to_owned(),
            sha,
            cached: false,
            dirty,
            no_step: level.is_empty(),
        });
    }
    let mut keyed = level.clone();
    keyed.extend(calls.iter().map(|c| c.step.clone()));
    let key = tree.as_deref().map(|t| cache_key(t, &keyed));
    if let (Some(key), false, false) = (&key, force, dirty) {
        let cached = db.read(|r| cached(r, run, key))?;
        if let Some(cov) = cached {
            return Ok(Outcome::Pass {
                cov,
                sha,
                cached: true,
                dirty,
                no_step: level.is_empty(),
            });
        }
    }
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| at(dir, e))?;
    }
    File::create(log).map_err(|e| at(log, e))?;
    let mut cov = None;
    for step in &level {
        let before = std::fs::metadata(log)?.len();
        match run_step(wt, step, log)? {
            StepResult::Ok => {}
            r => {
                db.write(|w| clear(w, run))?;
                return Ok(Outcome::Fail {
                    step: step.name.clone(),
                    sha,
                    timeout: matches!(r, StepResult::TimedOut),
                    log: log.to_path_buf(),
                });
            }
        }
        if step.coverage == Some(Coverage::LlvmCov) {
            // This step's bytes only; its output need not be UTF-8.
            let bytes = std::fs::read(log)?;
            let start = usize::try_from(before).unwrap_or(0).min(bytes.len());
            cov = coverage(&String::from_utf8_lossy(&bytes[start..]));
        }
    }
    for call in &calls {
        if let Some(failed) = call.run(wt, log)? {
            db.write(|w| clear(w, run))?;
            return Ok(Outcome::Fail {
                step: failed
                    .names
                    .iter()
                    .map(|n| format!("test:{n}"))
                    .collect::<Vec<_>>()
                    .join(","),
                sha,
                timeout: failed.timeout,
                log: log.to_path_buf(),
            });
        }
    }
    let cov = cov.unwrap_or_else(|| "?".to_owned());
    if let (Some(key), false) = (key, dirty) {
        db.write(|w| store(w, run, &key, &cov, now))?;
    }
    Ok(Outcome::Pass {
        cov,
        sha,
        cached: false,
        dirty,
        no_step: level.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::State;

    #[test]
    fn ut_coverage_is_the_third_percentage_of_the_last_total() {
        let out = "Filename  Regions Missed Cover Functions Missed Executed Lines Missed Cover\nTOTAL 100 20 80.00% 10 1 90.00% 500 94 81.20%\n";
        assert_eq!(coverage(out).as_deref(), Some("81.20%"));
        assert_eq!(coverage("nothing\n"), None);
    }

    #[test]
    fn ut_a_step_that_cannot_start_says_why_in_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("gauntlet.log");
        let step = Step {
            name: "nope".into(),
            cmd: vec!["ferrule-no-such-program".into()],
            timeout: Duration::from_secs(5),
            coverage: None,
            at: vec![Level::Full],
        };
        assert!(matches!(
            run_step(dir.path(), &step, &log).unwrap(),
            StepResult::Failed
        ));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(
            text.contains("could not start ferrule-no-such-program"),
            "{text}"
        );
    }

    fn test_command(prefix: Option<&str>, run: &[&str], failed: Option<&str>) -> TestCommand {
        let config = crate::config::TestCommandConfig {
            prefix: prefix.map(str::to_owned),
            run: run.iter().map(|&a| a.to_owned()).collect(),
            failed: failed.map(str::to_owned),
            escape: None,
            files: Vec::new(),
            declare: None,
        };
        let test = crate::config::RawTest {
            command: vec![config],
            timeout: Duration::from_secs(5),
        };
        TestCommands::from_config(&test)
            .unwrap()
            .iter()
            .next()
            .unwrap()
            .clone()
    }

    /// GA-E-047 — a call's step joins the test names by commas.
    #[test]
    fn ut_test_call_step_joins_names_by_commas() {
        let command = test_command(None, &["sh", "-c", "exit 0", "sh", "{test,}"], None);
        let call = TestCall::new(&command, vec!["a,b".into(), "c".into()]);
        assert_eq!(call.step.name, "test:a,b,test:c");
        assert_eq!(call.step.cmd.last().unwrap(), "a,b,c");
    }

    /// GA-E-048 — a call the system refuses to start names every test.
    #[test]
    fn ut_test_call_past_the_argument_limit_names_every_test() {
        let command = test_command(None, &["sh", "-c", "exit 0", "sh", "{test,}"], None);
        let names: Vec<String> = (0..30)
            .map(|i| format!("{i:02}{}", "x".repeat(128 * 1024)))
            .collect();
        let call = TestCall::new(&command, names.clone());
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("gauntlet.log");
        File::create(&log).unwrap();
        let failed = call.run(dir.path(), &log).unwrap().expect("fails");
        assert_eq!(failed.names, names);
        assert!(!failed.timeout);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("ferrule: could not start sh:"), "{text}");
    }

    #[test]
    fn ut_cache_key_is_stable() {
        let step = Step {
            name: "t".into(),
            cmd: vec!["true".into()],
            timeout: Duration::from_secs(5),
            coverage: None,
            at: vec![Level::Full],
        };
        let one = std::slice::from_ref(&step);
        assert_eq!(cache_key("abc", one), cache_key("abc", one));
        assert_eq!(
            cache_key("abc", one),
            format!("abc:{}", crate::install::hash(&format!("{one:?}")))
        );
        assert!(cache_key("abc", &[]).starts_with("abc:"));
    }

    fn step(name: &str, cmd: &[&str], at: &[Level]) -> Step {
        Step {
            name: name.into(),
            cmd: cmd.iter().map(|&c| c.to_owned()).collect(),
            timeout: Duration::from_secs(5),
            coverage: None,
            at: at.to_vec(),
        }
    }

    fn names(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(|s| s.name.as_str()).collect()
    }

    fn all<'a>(
        steps: &'a [Step],
        level: Level,
        base: Option<&'a str>,
        stack: Option<&'a str>,
    ) -> Steps<'a> {
        static NO_TEST: std::sync::LazyLock<TestCommands> =
            std::sync::LazyLock::new(TestCommands::default);
        Steps {
            all: steps,
            level,
            stage_tests: false,
            base,
            stack,
            unreviewed: false,
            test: &NO_TEST,
        }
    }

    /// GA-R-082, GA-R-083, GA-R-084, GA-E-009 — a level selects the steps
    /// naming it; full selects every step.
    #[test]
    fn ut_selection_follows_the_level() {
        let steps = [
            step("p", &["a"], &[Level::Push]),
            step("r", &["b"], &[Level::Review]),
            step("pr", &["c"], &[Level::Push, Level::Review]),
            step("f", &["d"], &[Level::Full]),
        ];
        let dir = tempfile::tempdir().unwrap();
        let pick = |l| names(&selected(dir.path(), all(&steps, l, None, None))).join(",");
        assert_eq!(pick(Level::Push), "p,pr");
        assert_eq!(pick(Level::Review), "r,pr");
        assert_eq!(pick(Level::Full), "p,r,pr,f");
    }

    /// GA-R-190 — a pass whose level selected no step says `steps=none`.
    #[test]
    fn ut_pass_line_says_steps_none() {
        let pass = |no_step| Outcome::Pass {
            cov: "?".to_owned(),
            sha: "abc".to_owned(),
            cached: true,
            dirty: false,
            no_step,
        };
        assert_eq!(
            pass(true).to_string(),
            "gauntlet=pass cov=? sha=abc steps=none cached"
        );
        assert_eq!(
            pass(false).to_string(),
            "gauntlet=pass cov=? sha=abc cached"
        );
    }

    fn workspace() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let wt = dir.path();
        for (d, name) in [("a", "alpha"), ("b", "beta")] {
            std::fs::create_dir_all(wt.join(d).join("src")).unwrap();
            std::fs::write(
                wt.join(d).join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\n"),
            )
            .unwrap();
            std::fs::write(wt.join(d).join("src/lib.rs"), "\n").unwrap();
        }
        std::fs::write(
            wt.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\"]\n",
        )
        .unwrap();
        git::run(wt, &["init", "-q"]).unwrap();
        git::run(wt, &["add", "."]).unwrap();
        git::run(
            wt,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "x",
            ],
        )
        .unwrap();
        dir
    }

    /// GA-R-091 — `crates` names the packages of the tracked and untracked
    /// files that differ from the base.
    #[test]
    fn ut_crates_names_the_changed_packages() {
        let dir = workspace();
        let wt = dir.path();
        assert!(crates(wt, "HEAD").is_empty());
        std::fs::write(wt.join("a/src/lib.rs"), "// changed\n").unwrap();
        assert_eq!(crates(wt, "HEAD"), ["alpha"]);
        std::fs::write(wt.join("b/src/new.rs"), "\n").unwrap();
        std::fs::write(wt.join("README.md"), "\n").unwrap();
        assert_eq!(crates(wt, "HEAD"), ["alpha", "beta"]);
    }

    /// GA-R-091, GA-E-011 — at review `{crates}` is `-p <name>` per touched crate, the
    /// whole workspace when none is.
    #[test]
    fn ut_crates_expands_per_touched_crate_at_review() {
        let dir = workspace();
        let wt = dir.path();
        let steps = [step("t", &["cargo", "test", "{crates}"], &[Level::Review])];
        let go = |base| {
            selected(wt, all(&steps, Level::Review, base, Some("rust")))[0]
                .cmd
                .join(" ")
        };
        assert_eq!(go(Some("HEAD")), "cargo test --workspace");
        std::fs::write(wt.join("b/src/lib.rs"), "// changed\n").unwrap();
        assert_eq!(go(Some("HEAD")), "cargo test -p beta");
        assert_eq!(go(None), "cargo test --workspace");
    }

    /// GA-E-011 — `{crates}` is the whole workspace at a push and at full.
    #[test]
    fn ut_crates_expands_to_workspace_at_push_and_full() {
        let dir = workspace();
        let wt = dir.path();
        std::fs::write(wt.join("b/src/lib.rs"), "// changed\n").unwrap();
        let steps = [step("t", &["cargo", "test", "{crates}"], &[Level::Push])];
        for level in [Level::Push, Level::Full] {
            let got = selected(wt, all(&steps, level, Some("HEAD"), Some("rust")));
            assert_eq!(got[0].cmd.join(" "), "cargo test --workspace", "{level:?}");
        }
    }

    /// GA-E-011 — `{crates}` is dropped on a stack that is not Rust.
    #[test]
    fn ut_crates_dropped_off_rust() {
        let dir = workspace();
        let steps = [step("t", &["make", "{crates}", "x"], &[Level::Push])];
        for stack in [None, Some("node")] {
            let got = selected(dir.path(), all(&steps, Level::Push, Some("HEAD"), stack));
            assert_eq!(got[0].cmd, ["make", "x"]);
        }
    }

    fn staged<'a>(
        steps: &'a [Step],
        stage: Option<u32>,
        unreviewed: bool,
        stack: Option<&'a str>,
    ) -> Steps<'a> {
        Steps {
            stage_tests: stage.is_some(),
            unreviewed,
            ..all(steps, Level::Push, Some("HEAD"), stack)
        }
    }

    fn widen_steps() -> [Step; 4] {
        [
            step("p", &["a"], &[Level::Push]),
            step("r", &["cargo", "test", "{crates}"], &[Level::Review]),
            step("pr", &["c"], &[Level::Push, Level::Review]),
            step("pc", &["cargo", "test", "{crates}"], &[Level::Push]),
        ]
    }

    /// Each scope takes its level, base and checks, with and without a
    /// stage.
    #[test]
    fn ut_scope_derives_level_base_and_stage_tests() {
        const NOW: &str = "2026-11-10T12:00";
        let dir = tempfile::tempdir().unwrap();
        let wt = dir.path();
        let commit = |message: &str| {
            let args = [
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                message,
            ];
            git::run(wt, &args).unwrap();
            git::out(wt, &["rev-parse", "--short", "HEAD"]).unwrap()
        };
        git::run(wt, &["init", "-q", "-b", "main"]).unwrap();
        commit("base");
        git::run(wt, &["checkout", "-q", "-b", "feat/demo"]).unwrap();
        let landed = commit("s0");
        let mut db = Board::memory().unwrap();
        let tier = [("tier".to_owned(), "batched".to_owned())];
        db.write(|w| {
            w.create("demo", State::InProgress, &[], NOW)?;
            w.create("demo.s0", State::Done, &[], NOW)?;
            w.create("demo.s1", State::Open, &tier, NOW)
        })
        .unwrap();
        crate::card::board::testing::log(&mut db, "demo.s0", &format!("commit={landed}"), &[], NOW)
            .unwrap();
        let got = |scope| derive(&db, wt, "demo", scope, "main").unwrap();
        let want = |level, base: bool, stage_tests, unreviewed| Derived {
            level,
            base: base.then(|| landed.clone()),
            stage_tests,
            unreviewed,
        };
        assert_eq!(
            got(Scope::Push { stage: None }),
            want(Level::Push, false, false, false)
        );
        assert_eq!(
            got(Scope::Push { stage: Some(1) }),
            want(Level::Push, true, true, true)
        );
        assert_eq!(
            got(Scope::Review { stage_tests: false }),
            want(Level::Review, true, false, false)
        );
        assert_eq!(
            got(Scope::Review { stage_tests: true }),
            want(Level::Review, true, true, false)
        );
        assert_eq!(got(Scope::Full), want(Level::Full, false, false, false));
    }

    /// Pins that a push-scope run runs only the steps naming the push level
    /// and logs no gauntlet line.
    #[test]
    fn ut_push_scope_logs_no_gauntlet_line() {
        const NOW: &str = "2026-11-10T12:00";
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_path_buf());
        let wt = layout.worktree("demo");
        std::fs::create_dir_all(&wt).unwrap();
        git::run(&wt, &["init", "-q", "-b", "main"]).unwrap();
        let mut db = Board::memory().unwrap();
        db.write(|w| w.create("demo", State::InProgress, &[], NOW))
            .unwrap();
        let mut config = Config::default();
        config.gauntlet.step = vec![
            step("p", &["true"], &[Level::Push]),
            step("f", &["false"], &[Level::Full]),
        ];
        let scope = Scope::Push { stage: None };
        let got = run(&mut db, &layout, &config, "demo", scope, false, NOW).unwrap();
        assert!(matches!(got, Outcome::Pass { .. }), "{got:?}");
        let lines = db
            .read(|r| r.events("demo", &[crate::card::typed::Name::Gauntlet]))
            .unwrap();
        assert!(lines.is_empty());
    }

    /// GA-R-115 — a stage is unreviewed at an effective tier other than own; a promotion makes it own.
    #[test]
    fn ut_unreviewed_follows_tier() {
        const NOW: &str = "2026-11-10T12:00";
        let mut db = Board::memory().unwrap();
        let f = |k: &str, v: &str| vec![(k.to_owned(), v.to_owned())];
        db.write(|w| {
            w.create("demo", State::Open, &[], NOW)?;
            for (n, t) in [(1, "own"), (2, "batched"), (3, "skipped")] {
                w.create(&format!("demo.s{n}"), State::Open, &f("tier", t), NOW)?;
            }
            w.create("demo.s4", State::Open, &f("tier", "batched"), NOW)
        })
        .unwrap();
        crate::card::board::testing::log(
            &mut db,
            "demo.s4",
            "tier=own",
            &["promoted=spec-change".to_owned()],
            NOW,
        )
        .unwrap();
        let got: Vec<bool> = (1..=4)
            .map(|n| unreviewed(&db, "demo", n).unwrap())
            .collect();
        assert_eq!(got, [false, true, true, false]);
    }

    /// GA-R-115, GA-E-011 — an unreviewed stage's checks add the review steps
    /// over the stage's crates; a push step's `{crates}` is scoped to the
    /// stage, and stays the workspace without one.
    #[test]
    fn ut_widened_stage_checks_add_review_steps_over_the_stage_crates() {
        let dir = workspace();
        let wt = dir.path();
        std::fs::write(wt.join("b/src/lib.rs"), "// changed\n").unwrap();
        let steps = widen_steps();
        let go = |stage, unreviewed| selected(wt, staged(&steps, stage, unreviewed, Some("rust")));
        let got = go(Some(1), true);
        assert_eq!(names(&got).join(","), "p,r,pr,pc");
        assert_eq!(got[1].cmd.join(" "), "cargo test -p beta");
        let got = go(Some(1), false);
        assert_eq!(names(&got).join(","), "p,pr,pc");
        assert_eq!(got[2].cmd.join(" "), "cargo test -p beta");
        let got = go(None, false);
        assert_eq!(got[2].cmd.join(" "), "cargo test --workspace");
    }

    /// GA-E-019, GA-E-010 — no crate touched, or a stack that is not Rust,
    /// leaves the push steps only.
    #[test]
    fn ut_widened_stage_checks_skip_review_steps_without_a_crate() {
        let dir = workspace();
        let wt = dir.path();
        let steps = widen_steps();
        let pick = |stack| names(&selected(wt, staged(&steps, Some(1), true, stack))).join(",");
        assert_eq!(pick(Some("rust")), "p,pr,pc");
        std::fs::write(wt.join("README.md"), "\n").unwrap();
        assert_eq!(pick(Some("rust")), "p,pr,pc");
        std::fs::write(wt.join("b/src/lib.rs"), "// changed\n").unwrap();
        assert_eq!(pick(Some("node")), "p,pr,pc");
    }

    /// GA-E-020 — a crate that only depends on the changed one is not among
    /// the stage's crates.
    #[test]
    fn ut_widened_stage_checks_leave_out_dependent_crates() {
        let dir = workspace();
        let wt = dir.path();
        let manifest = wt.join("b/Cargo.toml");
        let mut text = std::fs::read_to_string(&manifest).unwrap();
        text.push_str("[dependencies]\nalpha = { path = \"../a\" }\n");
        std::fs::write(&manifest, text).unwrap();
        git::run(wt, &["add", "."]).unwrap();
        git::run(
            wt,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "dep",
            ],
        )
        .unwrap();
        std::fs::write(wt.join("a/src/lib.rs"), "// changed\n").unwrap();
        let steps = widen_steps();
        let got = selected(wt, staged(&steps, Some(1), true, Some("rust")));
        assert_eq!(got[1].cmd.join(" "), "cargo test -p alpha");
        assert!(!got[1].cmd.contains(&"beta".to_owned()));
    }

    /// Levels selecting different steps give
    /// different cache keys, so a pass at one level is not reused at another.
    #[test]
    fn ut_cache_key_differs_between_levels() {
        let steps = [
            step("p", &["x"], &[Level::Push]),
            step("r", &["y"], &[Level::Review]),
        ];
        let dir = tempfile::tempdir().unwrap();
        let at = |l| {
            let chosen = selected(dir.path(), all(&steps, l, None, None));
            cache_key("abc", &chosen)
        };
        assert_ne!(at(Level::Push), at(Level::Review));
        assert_ne!(at(Level::Push), at(Level::Full));
        assert_eq!(at(Level::Push), at(Level::Push));
    }

    #[cfg(unix)]
    #[test]
    fn ut_timeout_kills_the_steps_grandchildren() {
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let step = Step {
            name: "slow".into(),
            cmd: vec![
                "sh".into(),
                "-c".into(),
                format!("sh -c 'echo $$ > {}; sleep 100' & wait", pidfile.display()),
            ],
            timeout: Duration::from_secs(1),
            coverage: None,
            at: vec![Level::Full],
        };
        let log = dir.path().join("log");
        assert!(matches!(
            run_step(dir.path(), &step, &log).unwrap(),
            StepResult::TimedOut
        ));
        let pid = std::fs::read_to_string(&pidfile).unwrap();
        let alive = (0..20).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            Command::new("kill")
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        });
        assert!(!alive, "grandchild {pid} survived the timeout");
    }

    /// Pins that no write transaction is open while a step runs: another
    /// connection writes the board meanwhile.
    #[test]
    fn ut_a_running_step_leaves_the_board_writable() {
        use crate::store::{Build, Site};
        const NOW: &str = "2026-11-10T12:00";
        let dir = tempfile::tempdir().unwrap();
        let wt = dir.path().to_owned();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@t"],
            &["commit", "-q", "--allow-empty", "-m", "base"],
        ] {
            crate::git::run(&wt, args).unwrap();
        }
        let site = Site::new(wt.clone(), wt.clone(), Build::Release);
        let mut db = Board::create(&site).unwrap();
        let script = "touch started; i=0; while [ ! -f go ] && [ $i -lt 100 ]; \
                      do sleep 0.1; i=$((i+1)); done";
        let step = Step {
            name: "wait".into(),
            cmd: vec!["sh".into(), "-c".into(), script.into()],
            timeout: Duration::from_secs(30),
            coverage: None,
            at: vec![Level::Full],
        };
        let other = std::thread::spawn({
            let wt = wt.clone();
            move || {
                for _ in 0..100 {
                    if wt.join("started").exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let wrote = Board::create(&site)
                    .unwrap()
                    .write(|w| w.create("demo", State::Open, &[], NOW));
                std::fs::write(wt.join("go"), "").unwrap();
                wrote
            }
        });
        let steps = Steps {
            all: std::slice::from_ref(&step),
            level: Level::Full,
            stage_tests: false,
            base: None,
            stack: None,
            unreviewed: false,
            test: &Config::default().test,
        };
        let log = wt.join("gauntlet.log");
        let got = run_in(&mut db, "demo", &wt, &log, steps, false, NOW).unwrap();
        other.join().unwrap().unwrap();
        assert!(matches!(got, Outcome::Pass { .. }), "{got:?}");
    }
}
