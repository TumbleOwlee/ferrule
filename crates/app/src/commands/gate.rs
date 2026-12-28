//! `ferrule gate`: approvals, and the step after an agent reports.

use ferrule_core::card::board::Slug;
use std::io::{self, Write};

use clap::{Args, Subcommand, ValueEnum};
use ferrule_core::card::board;
use ferrule_core::refusal::Refusal;
use ferrule_core::remote::Hosts;
use ferrule_core::run::check::{self, Check};
use ferrule_core::run::gate::{self, Approval, Gate, Gate2};
use ferrule_core::run::next::{self, At, Status};
use ferrule_core::run::tier::{self, TierRefused};

use super::board::store;
use super::{exit, internal, layout, refuse};

/// Shown after `ferrule gate approve --help`.
const APPROVE_AFTER_LONG_HELP: &str = "\
Output:
  approve=done gate=<gate> [issue=<n>] [worktree=<path>] [stages=<n>] [action=recorded] [<record>]
      The approval is recorded. `<record>` is what the last stop showed:
      `spec-rev=<n>`, `arch-rev=<n>` and `decisions-seen=<lines>`, also logged
      on the card. `issue=`, `worktree=` and `stages=` appear for gate2 only.
      Every approval, a repeated one too, logs `approved=<gate>` on the card.
      At `arch` and `epic`, each design check with a current result logs
      `design-check scope=<scope> findings=<n> changed=0` on the card, except
      a result ending in `Logged: change` (an earlier `change` answer logged
      it), and both check result files and `check-loop.md` are removed.
      `ferrule gate ready` logs the round form
      `design-check scope=<s> findings=<n> fixed=<n> round=<k>`.
      `action=recorded`: the gate was approved already. Its date is kept
      (gate2 still does whatever is missing: worktree, stage cards).
Gates, the parent card field each dates, what must come first and the
parent states each is approved in:
  gate1    gate1   -                         open
  arch     arch    -                         open
  epic     arch    kind: epic (gate1 --epic) open
  gate2    gate2   arch (date, no-arch or    open, inprogress
                   skipped)
  stage    -       gate2                     inprogress, inreview
  replan   -       gate2                     inprogress, inreview
  gate4    gate4   gate2                     inprogress, inreview
  arch and epic also date gate1 while it is pending. Gate2 does too.
  `--plan-stop` (arch only, else exit 2) records `plan-stop: yes`: gate 2
  keeps its own stop after the combined early stop.
  `--epic` records `kind: epic`. `stage replan start`
  removes gate4: the run is approved there anew.
  gate2 files the issue and adds the worktree first, then writes its
  fields, the parent's move and the stage cards in one transaction: a
  refused move leaves none of them.
Refusals:
  approve=refused reason=card      No such run. Check the slug with
                                   `ferrule board list`
  approve=refused reason=order missing=<gate>
                                   A gate it follows is not approved. The hint
                                   names the approval to run first
  approve=refused reason=state state=<state>
                                   The parent card is in a state the gate is
                                   not approved in (table above)
  approve=refused reason=epic      gate1 --epic on a run past gate 1: arch or
                                   gate2 recorded, or stage cards exist
  approve=refused reason=branch branch=<branch>
                                   gate2: --branch differs from the branch the
                                   card records
  approve=refused reason=no-plan   gate2: plan.md is missing from the run dir
  approve=refused reason=no-stages gate2: plan.md has no `## Shared` stage table
  approve=refused reason=usage     gate2: --issue is neither `new` nor a number
  approve=refused reason=tier stage=s<n> risk=<host-writes|persisted-state|public-surface> hint=<fix>
                                   gate2: a stage with a risk got the skipped
                                   tier, by the plan or by --tiers. Nothing is
                                   written. Fix: --tiers s<n>=own (or batched)
  approve=refused reason=tier stage=s<n> risk=<word> hint=<fix>
                                   gate2: the plan's Risk cell names a word
                                   that is no risk. Nothing is written
  approve=refused reason=worktree detail=\"<git's error>\"
                                   gate2: `git worktree add` failed
  approve=refused reason=move      gate2: the parent card cannot move to
                                   inprogress
  approve=refused reason=no-issue|no-branch
                                   gate2: filing the issue failed
  approve=refused reason=unsupported host=<host>
                                   gate2: the tracker cannot file or search
                                   issues (Jira)
  approve=refused reason=stage-ref stage-ref=<token>
                                   gate2: the issue body names a stage or an
                                   agent (exit 3)
  approve=refused reason=missing file=<path>
                                   gate2: a run file the issue body needs is
                                   absent
  approve=refused reason=host|credentials|not-found|ref detail=\"<error>\"
                                   The host failed: no answer or an
                                   unreadable one (host), credentials
                                   missing or malformed, nothing matched
                                   (not-found), a bad reference (ref, exit 2)
The approve=refused lines end in ` hint=<fix>`.
Exit codes: 0 done, 1 refused, 2 usage, 4 internal error.
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`. The exit code is unchanged.
See: ferrule guide show approval";

/// Shown after `ferrule gate next --help`.
const NEXT_AFTER_LONG_HELP: &str = "\
Statuses each position takes:
  gate1    ready, no-diff, question. size=epic marks a brief too big for one
           run
  gate2    ready, findings, clean, question, arch-gap, split, behavior-change,
           new, reuse (with issue=<n>). Clean and findings count=0 need
           minors=<n>
  replan   ready, findings, clean, question, arch-gap, split, behavior-change.
           Clean and findings count=0 need minors=<n>
  stage    findings (with count=<n>), clean. Clean and findings count=0 need
           minors=<n>
  gate3    findings (with count=<n>), clean. Clean and findings count=0 need
           minors=<n>
  gate4    ready, question
  ci       ci=<exit code of gh pr checks>
  checks   done, none: the checkers' lines are taken but not decided on. The
           decision reads the result files and `check-loop.md`

Output, in order:
  logged: <event>                  An event logged on the card:
                                   `plan-review=findings count=<n> round=<r> [minors=<n>]`,
                                   `plan-review=clean round=<r> [minors=<n>]`,
                                   `review=<n>-open scope=branch`,
                                   `review=<n>-open scope=<stage|batch> round=<k>`,
                                   `review=clean scope=<stage|batch> [minors=<n>]`,
                                   `review=<n>-resolved [minors=<n>]`,
                                   `review=clean [minors=<n>]`,
                                   `replan=pre-authorized`, `ci=<code>`,
                                   `spawn agent=plan-reviewer` (gate2, replan:
                                   ready), `spawn agent=architect` or
                                   `spawn agent=planner` (gate1). A status line that repeats the
                                   newest event of the run's review cycle is a
                                   retry: nothing is logged again, no round is
                                   used up and `next=` is the same.
  next=<word> [reason=<why>]       The one next action:
    arch             gate1: a brief of 2 or 3 entries: spawn the architect,
                     no stop
    plan             gate1: a brief of 0 or 1 entries: run `board set <slug>
                     arch=skipped`, spawn the planner, no stop
    relay            question: relay the question file to the user
    arch-gap         spawn the architect, then resume the planner
    split            handle the split request
    behavior-change  back to the spec author
    review           spawn the plan reviewer
    follow-up        spawn the plan reviewer again after findings
    revise           plan review found issues (rounds 1 and 2): resume the
                     planner with the review file
    issue            plan review is done (clean, findings count=0, or findings
                     in round 3): ask the spec author for the tracking issue
    stop             show the stop and wait for the user's approval (gate1: a
                     brief of more than 3 entries, or size=epic)
    notice           show the notice, then go on as if approved
    fix              stage: findings are open. Gate3: findings are open.
                     Ci: CI is red
    minors           a clean review left minors (`next=minors then=<word>`):
                     resume the implementer (stage, gate3) or the planner
                     (gate2, replan) to fix them, no re-review. then=
                     names the step whose run:/do:/guide: lines follow
    stage-stop       stage clean, or gate3 clean with a stage not done:
                     decide its stop
    pr               gate3 clean on every stage: spawn the spec author for
                     the PR body
    done             ci=0: clean up the run
    pass-back        checks: a finding is left and the run is below the third
                     (`next=pass-back run=<k>`): the findings are copied into
                     `check-loop.md` and relayed to the architect
    stop             checks: no finding, or the third run: show the stop
  reason=<why>                     Why `stop` stops, or `pr` has `needs-user`.
                                   `minors` carries the reason of the step it
                                   precedes.
                                   gate2 stops for: size (a brief of more
                                   than 3 entries), no-arch-stop, plan-stop
                                   (asked for at the architecture stop),
                                   needs-user and reuse. A re-plan stops for: not-gate4,
                                   needs-user and arch-moved. Otherwise it
                                   logs
                                   replan=pre-authorized and gives `notice`.
  run: <command>                   A command to run now, slug filled in
  do: <what>                       What to do next (spawn, resume, show)
  guide: ferrule guide show <topic> --slug <slug>
                                   The topic to read before acting
Errors:
  run-next=refused reason=card     No such run (exit 1). Check the slug with
                                   `ferrule board list`
  run-next=refused reason=unknown at=<pos> status=<word>
                                   The position does not take that status
                                   (exit 2). The list above has the valid ones
  usage: ferrule gate next <slug> <pos> status=<word>  (stderr, exit 2)
                                   The status line lacks status= (ci=<code>
                                   at ci), ci= is no exit code, issue= is
                                   neither a number nor new, or findings
                                   lacks a numeric count=
The run-next lines end in ` hint=<fix>`.
A log line the vocabulary rejects is a bug, not a refusal: exit 4.
Exit codes: 0 ok, 1 refused, 2 usage, 4 internal error.

Example:
  ferrule gate next <slug> gate2 status=ready file=plan.md
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`. The exit code is unchanged.";

const CHANGE_AFTER_LONG_HELP: &str = "\
Usage: ferrule gate change <slug> <arch|epic> -- <answer>
  The answer words are joined with spaces and relayed verbatim. A finding
  counts as changed when the answer names its ID (`C2`, `z1`) as a whole word.
Output:
  change=done gate=<gate> comprehension=<findings>/<changed>|logged|- zoom-out=<findings>/<changed>|logged|-
      One `design-check scope=<scope> findings=<n> changed=<n>` line is logged
      per check with a current result. `-` marks a check without a result,
      which logs no line. `logged` marks a result an earlier `change` answer
      already logged: no line again. Both files are kept, each logged one
      ending in a `Logged: change` line.
  do: relay to the architect: <answer> · check results: <path>, <path>|none
      The answer and the result files present, paths relative to the project
      root. Relay the line verbatim.
  change=refused reason=card|order|state|answered ... hint=<fix>
      card: no such run. order: `epic` on a run that is not an epic. state:
      the run is not open. answered: the `arch` field already holds a value.
      Nothing is logged.
Exit codes: 0 ok, 1 refused, 2 usage, 4 internal error.

Example:
  ferrule gate change <slug> arch -- change C2 and Z1
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`. The exit code is unchanged.";

const READY_AFTER_LONG_HELP: &str = "\
Usage: ferrule gate ready <slug> <arch|epic> [--fixed <IDs>] [--needs-user <IDs>]
  Run after the architect answers `ready`, before the checks rerun. IDs are
  comma-separated `C<n>`/`Z<n>` (either case, no leading zero) or `-`.
  With a pass-back pending, `--fixed` and `--needs-user` log one
  `design-check scope=<s> findings=<n> fixed=<n> round=<k>` per check with a
  result and copy the `--needs-user` findings into `check-loop.md`. Otherwise
  the loop restarts at run 1 and the flags are ignored. A malformed ID is
  exit 2.
Output:
  ready=done gate=<gate> removed=<0|1|2> run=<k>
      The check result files removed. An absent file is no error. `run` is
      the loop's check run the checks now start.
  ready=refused reason=card|order|state|answered … hint=<fix>
      card: no such run. order: `epic` on a run that is not an epic. state:
      the run is not open. answered: the `arch` field already holds a value.
      Nothing is removed.
Exit codes: 0 ok, 1 refused, 2 usage, 4 internal error.

Example:
  ferrule gate ready <slug> arch
Dev build: the open that takes a copy of an older shared board prints to stderr
`ferrule=dev-copy copy=<path> shared=<n> schema=<m>`. The exit code is unchanged.";

#[derive(Debug, Subcommand)]
pub enum GateCommand {
    /// Record an approved gate.
    ///
    /// `gate2` also files the issue, adds the worktree, moves the parent
    /// card to inprogress and creates the stage cards.
    #[command(after_long_help = APPROVE_AFTER_LONG_HELP)]
    Approve(ApproveArgs),
    /// Record a `change` answer at the architecture or epic stop.
    ///
    /// Logs the stop's design-check lines and keeps both check result files.
    #[command(after_long_help = CHANGE_AFTER_LONG_HELP)]
    Change {
        /// The run's slug.
        slug: Slug,
        /// The stop answered.
        #[arg(value_enum)]
        gate: ChangeGate,
        /// The user's answer, joined with spaces.
        #[arg(last = true, required = true)]
        answer: Vec<String>,
    },
    /// Clear the stop's check results and advance the design-check loop.
    #[command(after_long_help = READY_AFTER_LONG_HELP)]
    Ready {
        /// The run's slug.
        slug: Slug,
        /// The stop answered.
        #[arg(value_enum)]
        gate: ChangeGate,
        /// Comma-separated IDs of the passed-back findings the architect fixed.
        #[arg(long, value_name = "IDS")]
        fixed: Option<String>,
        /// Comma-separated IDs of the passed-back findings left for the user.
        #[arg(long = "needs-user", value_name = "IDS")]
        needs_user: Option<String>,
    },
    /// Log an agent's outcome and print the next step.
    ///
    /// Prints `next=`, then `run:` and `do:` lines and a `guide:` line
    /// naming the topic to read next.
    ///
    /// Reads `status=`, `count=`, `issue=` and `ci=` from the status line and
    /// ignores the rest. Prints `run-next=unknown` (exit 2) for a status the
    /// position does not take.
    #[command(after_long_help = NEXT_AFTER_LONG_HELP)]
    Next {
        /// The run's slug.
        slug: Slug,
        /// Where the run is: the step whose agent wrote the status line.
        #[arg(value_enum)]
        position: NextAt,
        /// The agent's status line, as one argument or several.
        #[arg(
            required = true,
            allow_hyphen_values = true,
            value_name = "STATUS_LINE"
        )]
        status: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GateName {
    /// The brief.
    Gate1,
    /// The architecture.
    Arch,
    /// An epic's slices.
    Epic,
    /// The plan and the tracking issue.
    Gate2,
    /// A stage stop.
    Stage,
    /// A re-plan.
    Replan,
    /// The pull request.
    Gate4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ChangeGate {
    /// The architecture.
    Arch,
    /// An epic's slices.
    Epic,
}

#[derive(Debug, Args)]
pub struct ApproveArgs {
    /// The run's slug.
    pub slug: Slug,
    /// The gate the user approved.
    pub gate: GateName,
    /// gate1: the run is an epic. Records `kind: epic`.
    #[arg(long)]
    pub epic: bool,
    /// arch: gate 2 keeps its own stop. Records `plan-stop: yes`.
    #[arg(long)]
    pub plan_stop: bool,
    /// gate2: `new`, or the number of an issue the run reuses.
    #[arg(long)]
    pub issue: Option<String>,
    /// gate2: the branch [default: feat/<slug>].
    #[arg(long)]
    pub branch: Option<String>,
    /// gate2: stages that stop for approval beyond the plan's, e.g. `s1,s3`.
    #[arg(long, value_parser = ferrule_core::run::gate::parse_stops)]
    pub stops: Option<String>,
    /// gate2: tiers beyond the plan's, only the stages to change, e.g.
    /// `s2=batched,s3=skipped` (own|batched|skipped).
    #[arg(long, value_parser = parse_tiers)]
    pub tiers: Option<String>,
    /// gate2: the `owner/name` a live check may write to.
    #[arg(long, value_parser = ferrule_core::run::gate::parse_live_repo)]
    pub live_repo: Option<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum NextAt {
    /// The spec author's brief.
    Gate1,
    /// Planner, plan reviewer, the spec author's issue answer.
    Gate2,
    /// A re-plan's planner and plan reviewer.
    Replan,
    /// A stage or batch review.
    Stage,
    /// The branch review.
    Gate3,
    /// The spec author's PR body.
    Gate4,
    /// `ci=<exit code of gh pr checks>`.
    Ci,
    /// Both design checks' hand-offs (`status=none` when neither returned one).
    Checks,
}

pub fn run(command: &GateCommand, out: &mut impl Write) -> io::Result<u8> {
    match command {
        GateCommand::Approve(args) => approve(args, out),
        GateCommand::Change { slug, gate, answer } => change(slug, *gate, answer, out),
        GateCommand::Ready {
            slug,
            gate,
            fixed,
            needs_user,
        } => ready(slug, *gate, fixed.as_deref(), needs_user.as_deref(), out),
        GateCommand::Next {
            slug,
            position,
            status,
        } => next_step(slug, *position, status, out),
    }
}

/// Prints how a gate operation (`verb`) failed and answers its exit code.
pub(super) fn failed(
    e: gate::Error,
    verb: &'static str,
    slug: &str,
    out: &mut impl Write,
) -> io::Result<u8> {
    match e {
        gate::Error::Refused(r) => refuse(out, &r.refusal(verb, slug)),
        gate::Error::Publish(e) => super::issue::post_failed(e, verb, out),
        gate::Error::Remote(e) => refuse(out, &e.refusal(verb)),
        gate::Error::Board(e) => Err(internal(e)),
        gate::Error::Io(e) => Err(e),
        gate::Error::Sql(e) => Err(internal(e)),
    }
}

/// The gate's approval. A flag of another gate is dropped.
fn approval(args: &ApproveArgs) -> Approval {
    match args.gate {
        GateName::Gate1 => Approval::Gate1 { epic: args.epic },
        GateName::Arch => Approval::Arch {
            plan_stop: args.plan_stop,
        },
        GateName::Epic => Approval::Epic,
        GateName::Gate2 => Approval::Gate2(Gate2 {
            issue: args.issue.clone(),
            branch: args.branch.clone(),
            stops: gate::stop_arg(args.stops.as_deref()),
            // A malformed `--tiers` was refused by its value parser.
            tiers: tier::parse_overrides(args.tiers.as_deref().unwrap_or("")).unwrap_or_default(),
            live_repo: args.live_repo.clone(),
        }),
        GateName::Stage => Approval::Stage,
        GateName::Replan => Approval::Replan,
        GateName::Gate4 => Approval::Gate4,
    }
}

fn approve(args: &ApproveArgs, out: &mut impl Write) -> io::Result<u8> {
    if args.plan_stop && args.gate != GateName::Arch {
        eprintln!("approve: --plan-stop is taken by the arch gate only");
        return Ok(exit::USAGE);
    }
    let approval = approval(args);
    let gate_name = approval.gate().as_str();
    let slug = args.slug.as_str();
    let layout = layout();
    let config = super::config()?;
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("approve"));
    };
    let hosts = Hosts::from_config(&config, &layout.root);
    match gate::approve(
        &mut s,
        &layout,
        &config,
        &hosts,
        slug,
        &approval,
        &board::now(),
    ) {
        Ok(a) => {
            write!(out, "approve=done gate={gate_name}")?;
            if let Some(i) = a.issue {
                write!(out, " issue={i}")?;
            }
            if let Some(w) = &a.worktree {
                write!(out, " worktree={w}")?;
            }
            if let Some(n) = a.stages {
                write!(out, " stages={n}")?;
            }
            if a.recorded {
                write!(out, " action=recorded")?;
            }
            if !a.record.is_empty() {
                write!(out, " {}", a.record)?;
            }
            writeln!(out)?;
            Ok(exit::OK)
        }
        Err(e) => failed(e, "approve", slug, out),
    }
}

fn change(slug: &str, gate: ChangeGate, answer: &[String], out: &mut impl Write) -> io::Result<u8> {
    let g = match gate {
        ChangeGate::Arch => Gate::Arch,
        ChangeGate::Epic => Gate::Epic,
    };
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("change"));
    };
    let layout = layout();
    let answer = answer.join(" ");
    match gate::change(&mut s, &layout, g, slug, &answer, &board::now()) {
        Ok(c) => {
            write!(out, "change=done gate={}", g.as_str())?;
            for check in Check::ALL {
                match c.logged.iter().find(|l| l.check == check) {
                    Some(l) => write!(out, " {}={}/{}", check.scope(), l.findings, l.changed)?,
                    None if c.marked.contains(&check) => {
                        write!(out, " {}=logged", check.scope())?;
                    }
                    None => write!(out, " {}=-", check.scope())?,
                }
            }
            writeln!(out)?;
            let paths: Vec<String> = c
                .results
                .iter()
                .map(|p| {
                    p.strip_prefix(&layout.root)
                        .unwrap_or(p)
                        .display()
                        .to_string()
                })
                .collect();
            let paths = if paths.is_empty() {
                "none".to_owned()
            } else {
                paths.join(", ")
            };
            writeln!(
                out,
                "do: relay to the architect: {answer} · check results: {paths}"
            )?;
            Ok(exit::OK)
        }
        Err(e) => failed(e, "change", slug, out),
    }
}

fn ready(
    slug: &str,
    gate: ChangeGate,
    fixed: Option<&str>,
    needs_user: Option<&str>,
    out: &mut impl Write,
) -> io::Result<u8> {
    let g = match gate {
        ChangeGate::Arch => Gate::Arch,
        ChangeGate::Epic => Gate::Epic,
    };
    let verdict = match check::Verdict::parse(fixed, needs_user) {
        Ok(v) => v,
        Err(why) => {
            eprintln!(
                "usage: ferrule gate ready <slug> <arch|epic> [--fixed <IDs>] [--needs-user <IDs>]: {why}"
            );
            return Ok(exit::USAGE);
        }
    };
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("ready"));
    };
    match gate::ready(&mut s, &layout(), g, slug, &verdict, &board::now()) {
        Ok(r) => {
            writeln!(
                out,
                "ready=done gate={} removed={} run={}",
                g.as_str(),
                r.removed,
                r.run
            )?;
            Ok(exit::OK)
        }
        Err(e) => failed(e, "ready", slug, out),
    }
}

fn next_step(slug: &str, at: NextAt, status: &[String], out: &mut impl Write) -> io::Result<u8> {
    let at = match at {
        NextAt::Gate1 => At::Gate1,
        NextAt::Gate2 => At::Gate2,
        NextAt::Replan => At::Replan,
        NextAt::Stage => At::Stage,
        NextAt::Gate3 => At::Gate3,
        NextAt::Gate4 => At::Gate4,
        NextAt::Ci => At::Ci,
        NextAt::Checks => At::Checks,
    };
    let status = Status::parse(status);
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("run-next"));
    };
    match next::next(&mut s, &layout(), slug, at, &status, &board::now()) {
        Ok(lines) => {
            for l in lines {
                writeln!(out, "{l}")?;
            }
            Ok(exit::OK)
        }
        Err(next::Error::Usage) => {
            eprintln!(
                "usage: ferrule gate next <slug> {} status=<word>…",
                at.as_str()
            );
            Ok(exit::USAGE)
        }
        Err(e) => match e.refusal(at) {
            Some(r) => refuse(out, &r),
            None => Err(internal(e)),
        },
    }
}

/// `--tiers` as given, when every item is `s<n>=own|batched|skipped`: a typo
/// would otherwise drop a tier the user asked for.
fn parse_tiers(v: &str) -> Result<String, String> {
    match tier::parse_overrides(v) {
        Ok(_) => Ok(v.to_owned()),
        Err(TierRefused::UnknownStage(item)) => Err(format!(
            "'{item}' is no stage tier; give them as s2=batched,s3=skipped"
        )),
        Err(TierRefused::UnknownTier(word)) => Err(format!(
            "'{word}' is no tier; give them as s2=batched,s3=skipped (own, batched or skipped)"
        )),
        Err(TierRefused::Risky { .. } | TierRefused::UnknownRisk { .. }) => {
            Err("a risky stage cannot be skipped".to_owned())
        }
    }
}
