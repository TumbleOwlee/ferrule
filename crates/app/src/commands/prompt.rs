//! `ferrule prompt`: what the user is shown at a stop.

use ferrule_core::card::board::Slug;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clap::{Args, Subcommand, ValueEnum};
use ferrule_core::body::Metadata;
use ferrule_core::card::board;
use ferrule_core::config::Config;
use ferrule_core::project::{self, Layout};
use ferrule_core::prompt::render::{Request, Viewed};
use ferrule_core::prompt::{self, approval};
use ferrule_core::refusal::Refusal;
use ferrule_core::remote;

use super::board::store;
use super::exit;
use super::{internal, refuse};
use crate::cli::stage_id;

/// Shown after `ferrule prompt render --help`.
const RENDER_AFTER_LONG_HELP: &str = "\
Output:
  The whole message, line by line, to relay verbatim. Compose nothing.
  By kind:
  gate1 arch epic gate2 stage replan gate4
                       `<title> · <slug> · <files with rev>` header, a
                       `Viewer:` note when the files did not open, the quoted
                       lines (Goal:, Entries:, Plan:, Confirm: ...),
                       `Approving will:`, `Options:` and `Answer: ...`
  question             `Question · <slug> · <where> · <agent> · <n> decisions`,
                       question.md verbatim, `Answer: <1: a · 2: b · ...>`
  blocked              a one-decision question: a) answer, b) re-plan, c) stop.
                       With `--local <sha> --remote <sha>` (a diverged push
                       refusal's `local=` and `remote=`) a question naming no
                       stage, saying to rebase or merge through ferrule, or
                       resolve it outside ferrule and record it with the
                       rebase or merge command, never force-push by hand:
                       a) rebase through ferrule, b) merge through ferrule,
                       c) resolved outside ferrule, push again, d) stop. With
                       `--mismatch <why>` (a sha push refusal's `mismatch=`) a
                       question naming no stage, saying the push stays refused
                       until a stage commit lands on top and a merge of the
                       base made by hand is recorded with `ferrule run merge
                       <slug>`, then pushed again: a) continue with the next
                       stage, push after its commit (only while a stage is left),
                       b) fixed outside ferrule, push again, c) stop. With
                       `--pr-body <reason>` (the `reason=` of a push's
                       `pr-body=failed`) a question naming no stage, saying
                       the branch is pushed but the PR was not updated or
                       opened: a) push again, b) continue, the next push
                       tries again, c) stop
  auto                 `Landed <stage> · ... · next: <s<n>|gate 4>`. No log
  gate2-notice, replan-notice
                       one header line, then the Confirm: block. No log
  approved             approved [spec-rev=<n>] [arch-rev=<n>]
                       [decisions-seen=<n>]
Files the stop shows are opened in the viewer and recorded as the approval
marker (see `ferrule prompt show`).

Flags each kind needs:
  auto                 --stage
  replan-notice        --from
  The others read their flags when given. A missing required flag is a
  usage error.

Logged on the card:
  stop kind=approval gate=<gate>   <gate> is gate1, arch, epic, gate2 or
                                   replan for that kind
  stop kind=approval gate=gate4    kind gate4
  stop kind=stage                  stage
  stop kind=question               question
  stop kind=blocked                blocked
  spec-rev=<n>, arch-rev=<n>, decisions-seen=<n>
                                   approved: the revisions the user saw

The gate 4 stop shows `Gauntlet: failed step=<step>` before `Approving will:`
when the full gauntlet failed on the branch's head.

Refusals:
  render=refused reason=card hint=check the slug with `ferrule board list`
                       exit 1. The run has no card. ferrule run init <slug>
                       or fix the slug
  render=refused reason=step
                       exit 1. gate2, gate2-notice, replan and replan-notice
                       without a plan review. gate4 without posted=split, or
                       split=settled on the user's word, for a noted split,
                       live-check=closed for a live-repo, a settled branch
                       review, its minors fixed or a full gauntlet on the head.
                       Carries step=<name>. Nothing is logged and no file is
                       opened
  prompt render: a flag this kind needs is missing. See --help
                       exit 2. Add --stage (auto) or --from (replan-notice)
  prompt show: ...     the viewer step refused. See `ferrule prompt show`
Exit codes: 0 ok, 1 refused (a shown file is not readable), 2 usage,
3 content (a shown summary is over its cap), 4 internal error.
See: ferrule guide show approval";

/// Shown after `ferrule prompt lines --help`.
const LINES_AFTER_LONG_HELP: &str = "\
Output:
  <line>               a quoted line of each file, in file order, never the
                       rest of the file: Goal:, Scenarios:, Entries:, Plan:,
                       Issue:, PR:, Review:, Needs user: ... by file kind
  Confirm:             then `- <decision or slice>` lines: slices no slice or
                       two slices claim, and the decisions made since --seen
  Confirm: nothing flagged
                       when the files confirm and nothing is flagged
Errors (stderr):
  prompt lines: not readable: <file>
                       exit 1. The other files still print. Fix the path
Exit codes: 0 ok, 1 refused (a file not readable), 2 usage, 4 internal error.
See: ferrule guide show approval";

/// Shown after `ferrule prompt show --help`.
const SHOW_AFTER_LONG_HELP: &str = "\
Output, one block per file:
  prompt show: opened with <viewer>: <path> [(approval marker: <slug>)]
                       the viewer opened it. Then the file's quoted lines
                       unless --no-lines
  prompt show: stdout: <path> [(approval marker: <slug>)]
                       no viewer is configured, or it cannot be started. The whole file follows
  prompt show: viewer failed: <path> [(approval marker: <slug>)]
                       the viewer exited non-zero. Exit 1. Open it by hand
The files of a run replace that run's approval marker, so the approval that
follows records exactly these revisions.
Errors (stderr):
  prompt show: not readable: <file>
                       exit 1. Nothing is shown. Fix the path
  prompt show: refused: <file> is <n> lines / <b> bytes, cap is ...
                       exit 3. Only *.summary.md and *.verdict.md are capped
                       (`[thresholds]`), and the stage table of
                       plan.summary.md does not count. Have the agent that
                       wrote it trim it, never show the full file instead
Exit codes: 0 ok, 1 refused, 2 usage, 3 content (summary over its cap),
4 internal error.
See: ferrule guide show approval";

#[derive(Debug, Subcommand)]
pub enum PromptCommand {
    /// Print a stop's whole message and log the stop.
    ///
    /// Built from the run's files and cards. Opens the files the user
    /// reviews in the viewer.
    #[command(after_long_help = RENDER_AFTER_LONG_HELP)]
    Render(Box<PromptRenderArgs>),
    /// Print the lines of approval files the user is shown.
    ///
    /// Ends with `Confirm:` over the decisions made since the last approval.
    #[command(after_long_help = LINES_AFTER_LONG_HELP)]
    Lines {
        /// The approval files.
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// decisions.md's line count at the last approval.
        #[arg(long, default_value_t = 0)]
        seen: usize,
    },
    /// Open files in the viewer and record them as shown.
    ///
    /// Uses the `[viewer]` command of `ferrule.toml`, else prints to stdout.
    #[command(after_long_help = SHOW_AFTER_LONG_HELP)]
    Show {
        /// The files to show.
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// Print only which files were shown, not their quoted lines.
        #[arg(long)]
        no_lines: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PromptKind {
    /// Approval: the brief.
    Gate1,
    /// Approval: the architecture.
    Arch,
    /// Approval: an epic's slices.
    Epic,
    /// Approval: the plan and the tracking issue.
    Gate2,
    /// Approval: a stage.
    Stage,
    /// Approval: a re-plan.
    Replan,
    /// Approval: the pull request.
    Gate4,
    /// Question: an agent's decision batch.
    Question,
    /// Question: a blocked stage.
    Blocked,
    /// Notice: a stage continued on its own.
    Auto,
    /// Notice: gate 2 after the combined stop.
    Gate2Notice,
    /// Notice: a re-plan that needs no stop.
    ReplanNotice,
    /// The record of the last approval.
    Approved,
}

#[derive(Debug, Args)]
pub struct PromptRenderArgs {
    /// The run's slug.
    pub slug: Slug,
    /// The stop to render. Each flag below names the kinds it applies to.
    pub kind: PromptKind,
    /// stage, auto, blocked: the stage, `s<n>`.
    #[arg(long, value_parser = stage_id, value_name = "STAGE")]
    pub stage: Option<u32>,
    /// replan, replan-notice: the first stage re-planned, `s<n>`.
    #[arg(long, value_parser = stage_id, value_name = "STAGE")]
    pub from: Option<u32>,
    /// gate1, stage, blocked: why the run stops.
    #[arg(long)]
    pub reason: Option<String>,
    /// stage: the reason's detail.
    #[arg(long)]
    pub detail: Option<String>,
    /// gate1: the brief proposes an epic.
    #[arg(long)]
    pub epic: bool,
    /// gate2, epic: `new`, or the number or Jira key of an issue the run reuses.
    #[arg(long)]
    pub issue: Option<String>,
    /// gate4: the PR number.
    #[arg(long)]
    pub pr: Option<String>,
    /// blocked: the local head of a diverged branch. Needs `--remote`.
    #[arg(long, requires = "remote", value_name = "SHA")]
    pub local: Option<String>,
    /// blocked: the remote head of a diverged branch. Needs `--local`.
    #[arg(long, requires = "local", value_name = "SHA")]
    pub remote: Option<String>,
    /// blocked: a sha push refusal's `mismatch=`. Renders the sha stop.
    #[arg(long, conflicts_with_all = ["local", "remote"], value_name = "WHY")]
    pub mismatch: Option<String>,
    /// blocked: the reason= of a push's pr-body=failed. Renders the stop after a failed PR update.
    #[arg(long = "pr-body", conflicts_with_all = ["local", "remote", "mismatch"], value_name = "REASON")]
    pub pr_body: Option<String>,
    /// question: where the run is, a gate or `s<n>`.
    #[arg(long = "where", value_name = "WHERE")]
    pub at: Option<String>,
    /// question: the agent that asks.
    #[arg(long)]
    pub agent: Option<String>,
}

pub fn run(command: &PromptCommand, out: &mut impl Write) -> io::Result<u8> {
    match command {
        PromptCommand::Lines { files, seen } => lines(files, *seen, out),
        PromptCommand::Show { files, no_lines } => show(files, !*no_lines, out),
        PromptCommand::Render(args) => render(args, out),
    }
}

fn lines(files: &[PathBuf], seen: usize, out: &mut impl Write) -> io::Result<u8> {
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let (lines, unreadable) = prompt::lines::lines(&paths, seen);
    for l in lines {
        writeln!(out, "{l}")?;
    }
    for u in &unreadable {
        eprintln!("prompt lines: not readable: {u}");
    }
    Ok(if unreadable.is_empty() {
        exit::OK
    } else {
        exit::REFUSED
    })
}

/// How a file was shown, or why not.
pub enum Shown {
    Viewer(String),
    Stdout,
    /// The viewer program cannot be found or run (a bare name on `PATH` can
    /// report permission denied): shown as on stdout.
    Missing,
    /// The viewer did not start or failed: why, from its error output.
    Failed(String),
}

/// Runs the viewer on `path` with its output kept out of the caller's.
/// When it fails, the last line it wrote to stderr says why.
fn view(viewer: &[String], path: &Path) -> Shown {
    let Some((program, args)) = viewer.split_first() else {
        return Shown::Stdout;
    };
    let ran = Command::new(program)
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match ran {
        Ok(o) if o.status.success() => Shown::Viewer(program.clone()),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let why = err.lines().rev().find(|l| !l.trim().is_empty());
            Shown::Failed(match why {
                Some(l) => format!("{program}: {}", l.trim()),
                None => format!("{program} exited {}", o.status.code().unwrap_or(1)),
            })
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            Shown::Missing
        }
        Err(e) => Shown::Failed(format!("{program}: {e}")),
    }
}

/// A file shown, how, and the run whose approval marker it joined.
pub type ShownFile = (PathBuf, Shown, Option<String>);

/// Validates, records (with `record`) and opens `files`. The shown line
/// per file. Refuses everything when one file is unreadable (exit 1) or a
/// summary is over its cap (exit 3), its message under `label`.
pub fn open(
    files: &[PathBuf],
    label: &str,
    record: bool,
    err: &mut impl Write,
) -> io::Result<Result<Vec<ShownFile>, u8>> {
    let layout = Layout::new(project::main_checkout());
    let config = super::config()?;
    let mut abs = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(f) else {
            writeln!(err, "{label}: not readable: {}", f.display())?;
            return Ok(Err(exit::REFUSED));
        };
        if let Some((lines, bytes)) = approval::over_cap(f, &text, &config.thresholds) {
            let counted = if f.ends_with("plan.summary.md") {
                " outside its stage table"
            } else {
                ""
            };
            writeln!(
                err,
                "{label}: refused: {} is {lines} lines / {bytes} bytes{counted}, cap is {} lines / {} bytes; have the agent that wrote it trim it, never show the full file instead",
                f.display(),
                config.thresholds.summary_max_lines,
                config.thresholds.summary_max_bytes
            )?;
            return Ok(Err(exit::CONTENT));
        }
        abs.push(f.canonicalize()?);
    }
    // Showing a file records it on the run that owns it; with no board
    // there is none, and showing creates none.
    let board = if record { store()? } else { None };
    let runs = match board {
        Some(mut s) => approval::record(&mut s, &layout, &abs, &board::now()).map_err(internal)?,
        None => vec![None; abs.len()],
    };
    let viewer = config.viewer.command.unwrap_or_default();
    Ok(Ok(abs
        .into_iter()
        .zip(runs)
        .map(|(path, run)| {
            let shown = view(&viewer, &path);
            (path, shown, run)
        })
        .collect()))
}

fn show(files: &[PathBuf], with_lines: bool, out: &mut impl Write) -> io::Result<u8> {
    let shown = match open(files, "prompt show", true, &mut io::stderr())? {
        Ok(s) => s,
        Err(code) => return Ok(code),
    };
    let mut code = exit::OK;
    for (path, how, run) in shown {
        let marker = run
            .map(|r| format!(" (approval marker: {r})"))
            .unwrap_or_default();
        match how {
            Shown::Viewer(v) => writeln!(
                out,
                "prompt show: opened with {v}: {}{marker}",
                path.display()
            )?,
            Shown::Failed(why) => {
                writeln!(
                    out,
                    "prompt show: viewer failed: {}{marker}",
                    path.display()
                )?;
                eprintln!("prompt show: {why}");
                code = exit::REFUSED;
            }
            Shown::Stdout | Shown::Missing => {
                writeln!(out, "prompt show: stdout: {}{marker}", path.display())?;
                out.write_all(&std::fs::read(&path)?)?;
                continue;
            }
        }
        if with_lines {
            let (lines, _) = prompt::lines::lines(&[path.as_path()], 0);
            for l in lines {
                writeln!(out, "{l}")?;
            }
        }
    }
    Ok(code)
}

/// The flags the kind reads.
fn request(args: &PromptRenderArgs) -> Request {
    let issue = args.issue.clone();
    match args.kind {
        PromptKind::Gate1 => Request::Gate1 {
            epic: args.epic,
            reason: args.reason.clone(),
        },
        PromptKind::Arch => Request::Arch,
        PromptKind::Epic => Request::Epic { issue },
        PromptKind::Gate2 => Request::Gate2 { issue },
        PromptKind::Stage => Request::Stage {
            stage: args.stage,
            reason: args.reason.clone(),
            detail: args.detail.clone(),
        },
        PromptKind::Replan => Request::Replan { from: args.from },
        PromptKind::Gate4 => Request::Gate4 {
            pr: args.pr.clone(),
        },
        PromptKind::Question => Request::Question {
            at: args.at.clone(),
            agent: args.agent.clone(),
        },
        // clap refuses a mix of the heads, `--mismatch` and `--pr-body`.
        PromptKind::Blocked => match (&args.local, &args.remote, &args.mismatch, &args.pr_body) {
            (Some(local), Some(remote), ..) => Request::Diverged {
                local: local.clone(),
                remote: remote.clone(),
            },
            (_, _, Some(mismatch), _) => Request::PushRefused {
                mismatch: mismatch.clone(),
            },
            (.., Some(reason)) => Request::PrBodyFailed {
                reason: reason.clone(),
            },
            _ => Request::Blocked {
                stage: args.stage,
                reason: args.reason.clone(),
            },
        },
        PromptKind::Auto => Request::Auto { stage: args.stage },
        PromptKind::Gate2Notice => Request::Gate2Notice { issue },
        PromptKind::ReplanNotice => Request::ReplanNotice { from: args.from },
        PromptKind::Approved => Request::Approved,
    }
}

/// Who holds an epic and its links on the configured tracker. The issue text
/// when the configuration does not load.
fn metadata(layout: &Layout) -> Metadata {
    Config::load(&layout.root).map_or(Metadata::Prose, |c| {
        remote::issue_tracker(&c, &layout.root).filing().metadata()
    })
}

fn render(args: &PromptRenderArgs, out: &mut impl Write) -> io::Result<u8> {
    let slug = args.slug.as_str();
    let request = request(args);
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("render"));
    };
    let layout = Layout::new(project::main_checkout());
    // The exit code of a viewer step that refused.
    let mut refused = exit::REFUSED;
    let mut view = |files: &[PathBuf]| -> Option<Viewed> {
        // Core render records what was shown on its own connection.
        let shown = match open(files, "prompt render", false, &mut io::stderr()) {
            Ok(Ok(s)) => s,
            Ok(Err(code)) => {
                refused = code;
                return None;
            }
            Err(_) => return Some(Viewed::Failed),
        };
        for (_, how, _) in &shown {
            if let Shown::Failed(why) = how {
                eprintln!("prompt render: {why}");
            }
        }
        if shown
            .iter()
            .any(|(_, how, _)| matches!(how, Shown::Failed(_)))
        {
            Some(Viewed::Failed)
        } else if shown
            .iter()
            .all(|(_, how, _)| matches!(how, Shown::Viewer(_)))
        {
            Some(Viewed::Opened)
        } else {
            Some(Viewed::Unavailable(
                shown.into_iter().map(|(p, _, _)| p).collect(),
            ))
        }
    };
    let rendered = prompt::render::render(
        &mut s,
        &layout,
        metadata(&layout),
        slug,
        &request,
        &board::now(),
        &mut view,
    );
    match rendered {
        Ok(lines) => {
            for l in lines {
                writeln!(out, "{l}")?;
            }
            Ok(exit::OK)
        }
        Err(prompt::render::Error::Usage) => {
            eprintln!("prompt render: a flag this kind needs is missing; see --help");
            Ok(exit::USAGE)
        }
        Err(prompt::render::Error::Card) => refuse(out, &Refusal::card("render")),
        Err(prompt::render::Error::Skipped(s)) => refuse(out, &s.refusal("render")),
        Err(prompt::render::Error::Show) => Ok(refused),
        Err(prompt::render::Error::Sql(e)) => Err(internal(e)),
        Err(e @ prompt::render::Error::Board(_)) => Err(internal(e)),
    }
}
