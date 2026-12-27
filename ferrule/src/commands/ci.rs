//! `ferrule ci`: checks of the code, local and remote.

use ferrule_core::card::board::Slug;
use ferrule_core::remote::Hosts;
use std::io::{self, Write};

use clap::Subcommand;
use ferrule_core::card::board;
use ferrule_core::config::Level;
use ferrule_core::refusal::Refusal;
use ferrule_core::remote;
use ferrule_core::run::gauntlet::{self, Outcome, Steps};

use super::board::store;
use super::{exit, internal, layout, refuse};
use crate::cli::stage_id;

/// Shown after `ferrule ci gauntlet --help`.
const GAUNTLET_AFTER_LONG_HELP: &str = "\
Levels (--level, default full):
  push    the steps whose `at` names push
  review  the steps whose `at` names review
  full    every step
A step runs at full always and at the levels its `at = [..]` lists; a step
with no `at` runs only at full. `{crates}` in a step's `cmd` expands to
`--workspace`, at review to `-p <crate>` for each crate the diff since the
review point's base touches, at push with --stage to `-p <crate>` for each
crate the stage's diff touches, and is dropped when `stack` is not rust.
--stage s<n> also runs the tests the stage's diff adds or rewrites, all of
one test command's tests in one call when its `run` holds a repeat group or
join, else one call per test, whatever the stack; for a stage that
commits before any review (batched or skipped) also the review-level steps,
when its diff touches a crate (`stack = \"rust\"` only).
Output (the steps' own output goes to .ferrule/runs/<slug>/gauntlet.log):
  gauntlet=pass cov=<pct> sha=<sha> [steps=none] [cached] [dirty]
      Every step passed; `cov` is the line coverage of the step marked
      `coverage = \"llvm-cov\"`, `?` when none is. `cached`: this exact tree
      passed before with the same steps and nothing ran; --force runs it
      anyway. A failing run forgets the cached pass. `dirty`: the worktree
      holds changes beyond HEAD, so the pass is not of the commit; it is
      never cached, and `ferrule pr push` refuses it. At level full on a
      clean worktree, logs `gauntlet=pass|fail` on the run card.
      `steps=none`: the push or review level selected no `[[gauntlet.step]]`
      (none names that level in `at`), so no configured step ran; still a
      pass. Never at level full.
Failures:
  gauntlet=fail step=<name> sha=<sha> log=<path>
      The step exited non-zero; read the log, fix, rerun.
  gauntlet=fail step=<name> sha=<sha> reason=timeout log=<path>
      The step ran past its timeout and was killed.
  gauntlet=fail step=test:<name>[,test:<name>...] sha=<sha> [reason=timeout] log=<path>
      A stage-check call failed: the tests its failure pattern names, or
      every test of the call when it names none or timed out.
Refusals (nothing ran):
  gauntlet=refused reason=card hint=check the slug with `ferrule board list`
      There is no board yet, so no run; nothing is created.
  gauntlet=refused reason=no-worktree hint=<fix>
      The run has no worktree; `ferrule gate approve <slug> gate2` adds it.
  gauntlet=refused reason=no-steps hint=<fix>
      ferrule.toml has no [[gauntlet.step]]; add the project's checks.
Exit codes: 0 pass, 1 fail, 4 internal error.
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`; the exit code is unchanged.
See: ferrule guide show verify";

/// Shown after `ferrule ci wait --help`.
const WAIT_AFTER_LONG_HELP: &str = "\
Output:
  ci=<code> [failed=<jobs>]        The checks' exit code (0 is green) and,
                                   when red, the comma-separated failed jobs
  <error line>...                  When red: the failed run's error lines
  next=, run:, do:, guide: lines   The next step, as `ferrule gate next <slug>
                                   ci ci=<code>` prints it; see its help
The output of the wait is saved in .ferrule/runs/<slug>/ci.log.
Refusals:
  ci=refused reason=card           No such run; check the slug with
                                   `ferrule board list`
  ci=refused reason=no-pr          The run has no PR recorded; open it with
                                   `ferrule pr open <slug>`
  ci=refused reason=no-checks      The PR reports no checks (CI has not started
                                   or the repo has none); nothing is logged,
                                   rerun once checks appear
  ci=refused reason=host|credentials|not-found|ref detail=\"<error>\"
                                   The host failed: no answer or an
                                   unreadable one (host), credentials
                                   missing or malformed, nothing matched
                                   (not-found), a bad reference (ref, exit 2)
The ci=refused lines end in ` hint=<fix>`.
Exit codes: 0 ok, 1 refused, 2 usage, 4 internal error.
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`; the exit code is unchanged.
See: ferrule guide show gate4";

const FAILED_AFTER_LONG_HELP: &str = "\
Output (stdout): the error lines of the failed job's log, one per line, each
followed by `--context` lines; nothing when the log has none. Exit 0.
Refusals (stdout):
  ci=refused reason=detached hint=HEAD is on no branch; name it: ferrule ci failed <branch>
      No branch was named and HEAD is detached.
  ci=refused reason=not-found detail=\"<error>\" hint=check the number, branch or run asked for
      No failed run, or no failing job matching `--job`.
  ci=refused reason=host|credentials|not-found|ref detail=\"<error>\" hint=<fix>
      The host or tracker failed: `host` it did not answer or answered
      unreadably (auth, network), `credentials` its credentials are
      missing or malformed, `not-found` nothing matched, `ref` the
      reference is no issue or PR (exit 2).
Exit codes: 0 ok, 1 refused, 2 usage, 4 internal error.
Backend: reads the run's logs from the configured code host (`gh run view` on
GitHub, pipelines on Bitbucket).
On GitHub only a run of the branch's head commit counts: `No failed run found
for branch '<b>' at <sha>` when only an older commit failed.
See: ferrule guide show gate4";

#[derive(Debug, Subcommand)]
pub enum CiCommand {
    /// Run the gauntlet in the run's worktree.
    ///
    /// The steps are `[[gauntlet.step]]` of `ferrule.toml`. Prints one
    /// status line; the output goes to the run's gauntlet.log.
    #[command(after_long_help = GAUNTLET_AFTER_LONG_HELP)]
    Gauntlet {
        /// The run's slug.
        slug: Slug,
        /// Run even when this tree passed before.
        #[arg(long)]
        force: bool,
        /// The steps to run: push, review or full [default: full].
        #[arg(long, value_name = "LEVEL", value_parser = level)]
        level: Option<Level>,
        /// Also run the tests this stage's diff adds or rewrites.
        #[arg(long, value_parser = stage_id, value_name = "STAGE")]
        stage: Option<u32>,
    },
    /// Wait for the PR's checks and print the next step.
    ///
    /// Logs `ci=`; on red, also prints the failed run's error lines.
    #[command(after_long_help = WAIT_AFTER_LONG_HELP)]
    Wait {
        /// The run's slug.
        slug: Slug,
    },
    /// Print the error lines of a failed CI run.
    ///
    /// The failed run of the branch's head commit (an older commit's
    /// failure is not shown) and its first failing job unless `--run` and
    /// `--job` name others. `ci wait` prints the same lines when
    /// it waits for a run's checks.
    #[command(after_long_help = FAILED_AFTER_LONG_HELP)]
    Failed {
        /// The branch [default: the current branch].
        #[arg(conflicts_with = "run")]
        branch: Option<String>,
        /// A run id (GitHub) or pipeline uuid or number (Bitbucket).
        #[arg(long, value_name = "ID")]
        run: Option<String>,
        /// The failing job (step) whose name contains this, ignoring case.
        #[arg(long, value_name = "NAME")]
        job: Option<String>,
        /// Lines to print after each error line.
        #[arg(long, value_name = "N", default_value_t = 0)]
        context: usize,
    },
}

pub fn run(command: &CiCommand, out: &mut impl Write) -> io::Result<u8> {
    match command {
        CiCommand::Gauntlet {
            slug,
            force,
            level,
            stage,
        } => run_gauntlet(slug, *force, level.unwrap_or(Level::Full), *stage, out),
        CiCommand::Wait { slug } => wait(slug, out),
        CiCommand::Failed {
            branch,
            run,
            job,
            context,
        } => {
            let config = super::config()?;
            let query = remote::Query {
                run: run.as_deref(),
                job: job.as_deref(),
                context: *context,
            };
            super::pr::failed(&config, branch.as_deref(), query, out)
        }
    }
}

fn level(s: &str) -> Result<Level, String> {
    match s {
        "push" => Ok(Level::Push),
        "review" => Ok(Level::Review),
        "full" => Ok(Level::Full),
        _ => Err(format!("expected push, review or full, got {s}")),
    }
}

fn run_gauntlet(
    slug: &str,
    force: bool,
    level: Level,
    stage: Option<u32>,
    out: &mut impl Write,
) -> io::Result<u8> {
    let layout = layout();
    let config = super::config()?;
    // No board, no run: the gauntlet never creates one.
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("gauntlet"));
    };
    let wt = s
        .read(|r| r.worktree(&layout, slug, slug))
        .map_err(internal)?;
    let log = layout.run_dir(slug).join("gauntlet.log");
    let base =
        gauntlet::base(&s, &wt, slug, level, stage, &config.main_branch).map_err(internal)?;
    let unreviewed = match (level, stage) {
        (Level::Push, Some(n)) => gauntlet::unreviewed(&s, slug, n).map_err(internal)?,
        _ => false,
    };
    let outcome = gauntlet::run(
        &mut s,
        slug,
        &wt,
        &log,
        Steps {
            all: &config.gauntlet.step,
            level,
            stage,
            base: base.as_deref(),
            stack: config.stack.as_deref(),
            test: &config.test,
            unreviewed,
        },
        force,
        &board::now(),
    )
    .map_err(internal)?;
    writeln!(out, "{outcome}")?;
    Ok(if matches!(outcome, Outcome::Pass { .. }) {
        exit::OK
    } else {
        exit::REFUSED
    })
}

fn wait(slug: &str, out: &mut impl Write) -> io::Result<u8> {
    use ferrule_core::run::ci;
    let layout = layout();
    let config = super::config()?;
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("ci"));
    };
    let w = match ci::wait(
        &mut s,
        &layout,
        &config,
        &Hosts::from_config(&config, &layout.root),
        slug,
        board::now,
    ) {
        Ok(w) => w,
        Err(e) => {
            if let Some(r) = e.refusal(slug) {
                return refuse(out, &r);
            }
            return match e {
                ci::Error::Publish(e) => super::issue::post_failed(e, "ci", out),
                ci::Error::Next(e) => Err(internal(e)),
                ci::Error::NoPr | ci::Error::NoChecks => Ok(exit::REFUSED),
            };
        }
    };
    write!(out, "ci={}", w.code)?;
    if !w.failed.is_empty() {
        write!(out, " failed={}", w.failed.join(","))?;
    }
    writeln!(out)?;
    for l in w.lines.iter().chain(&w.next) {
        writeln!(out, "{l}")?;
    }
    Ok(exit::OK)
}
