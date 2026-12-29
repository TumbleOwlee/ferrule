//! `ferrule hook`: the hooks Claude Code calls, answered from the JSON
//! payload on stdin.

mod git;

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use clap::Subcommand;
use ferrule_core::card::board::State;
use ferrule_core::config::Config;
use ferrule_core::hook::attribution::{self, Rewrite};
use ferrule_core::hook::guard;
use ferrule_core::hook::prober;
use ferrule_core::hook::readonly;
use ferrule_core::install;
use ferrule_core::project;
use ferrule_core::run::live;
use serde::Deserialize;
use serde_json::{Value, json};

use super::exit;
use git::{GIT_AFTER_LONG_HELP, GitHook};

/// Shown after `ferrule hook shell --help`.
const SHELL_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `PreToolUse` hook on Bash), not by hand.
Reads the hook payload as JSON on stdin: tool_name, tool_input.command, cwd.
Output:
  (nothing)            exit 0. The call is allowed (also any tool but Bash)
  one JSON line        exit 0. PermissionDecision \"deny\" with a reason that
                       names the ferrule command to run instead
Refuses:
  a write to a file only ferrule writes (state.db, ferrule.lock, ...) or
                       to the guard's own settings (.ferrule/ferrule.toml,
                       .claude/settings.json, .claude/settings.local.json),
                       by any glob, brace or case form, and removing or
                       moving .ferrule itself or a tree holding it (rm -rf .,
                       \"$PWD\", find -delete). git clean -x over it from
                       anywhere, git stash --all. Setting core.hooksPath.
                       After cd - or popd the guard takes the directory as
                       .ferrule
  a flood: a cat over [guard] cat_max_lines or cat_max_words (200, 1500), unfiltered git diff/show,
                       unfiltered find -type, a raw CI log
  a git or gh call a ferrule command replaces. The reason names it
                       (`[guard] allow` in ferrule.toml lets one through).
                       Commit-making calls count: merge, cherry-pick,
                       revert, am, commit-tree, send-pack, update-ref on a
                       branch. Seen behind wrappers (timeout, nice, env,
                       sudo, exec, xargs, find -exec, ...), in sh -c and
                       eval strings, by absolute path, behind gh -R, and
                       in git -c / git config / gh alias definitions, and in
                       interpreter code (python -c, perl -e, node -e, awk
                       system(), sed e, a heredoc fed to one). In the
                       command lines git settings hand to git (-c and git
                       config values, GIT_SSH_COMMAND and the other command
                       variables, rebase -x, bisect run, submodule foreach)
                       and in aliases of the git configuration
  git settings from the environment (GIT_CONFIG_*, --config-env),
                       help.autocorrect, git pull without --ff-only
  what the guard cannot follow: ANSI-C quoting $'...', arithmetic ((...)),
                       a substitution inside ${...} or $((...)), a script
                       piped, heredoc'd, here-string'd or redirected from
                       <(...) into a shell, a file written and then run in
                       the same call,
                       source or eval, a variable or substitution where the
                       program or a git/gh subcommand goes, cd into a glob
  every call but `ferrule setup install` while the binary and the project's pin
                       or lock disagree: `ferrule=refused reason=version ... hint=<fix>`
Errors (stderr):
  ferrule hook: unreadable PreToolUse payload (...). Refusing the call
                       exit 2, which blocks the call. Fix the hook command
Exit codes: 0 ok, 2 blocked, unreadable payload or internal error (a
failing guard refuses the call).";

/// Shown after `ferrule hook attribution --help`.
const ATTRIBUTION_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `PreToolUse` hook on Bash), not by hand.
Reads the hook payload as JSON on stdin: tool_name, tool_input.command, cwd.
Output:
  (nothing)            exit 0. The command carries no attribution trailer
  one JSON line        exit 0. UpdatedInput is the command with the
                       Co-Authored-By / \"Generated with\" lines dropped
                       (every other tool_input field kept). A `$(cat <<EOF …)`
                       message body counts, as do gh release and git tag
Refuses:
  a command that commits or posts from a file carrying such a trailer:
                       deny with the file's path. Remove those lines from
                       the file and retry
  a message word carrying such a trailer next to a $ or backtick
                       expansion (\"$VERSION\", $(date)): deny, since the
                       rewrite would quote the expansion. Drop the trailer
                       lines and retry
Errors (stderr):
  ferrule hook: unreadable PreToolUse payload (...). Refusing the call
                       exit 2, which blocks the call
Exit codes: 0 ok, 2 blocked, unreadable payload or internal error (a
failing guard refuses the call).";

/// Shown after `ferrule hook reviewer --help`.
const REVIEWER_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `PreToolUse` hook on Bash for the
fe-reviewer agent), not by hand.
Reads the hook payload as JSON on stdin: tool_name, tool_input.command, cwd.
Output:
  (nothing)            exit 0. The call is read-only, or only appends to
                       review.md or rewrites review.verdict.md
  one JSON line        exit 0. PermissionDecision \"deny\" with the reason
Refuses:
  any command off the read-only allowlist: ls cat head tail wc grep rg find
                       (no -exec/-delete/-fprint) sed -n (no w/e commands)
                       awk (no redirection, system, pipes) diff cmp file stat
                       tree pwd echo printf sort uniq cut tr nl basename
                       dirname realpath jq date (no -s/--set) sha256sum.
                       Rtk bypass rg. gh api graphql (queries only) and
                       gh <command> --help. git log|show|diff (no --output,
                       --ext-diff)|status|blame|grep|rev-parse|ls-files|
                       ls-tree|cat-file|merge-base|describe|shortlog, branch
                       and tag only to list. cargo test|check|clippy|tree|
                       metadata, fmt --check (no --print-config,
                       --config). Ferrule's read-only commands (board
                       show|list|field|events|vocab|dump, run
                       status|diff|log|plan-diff, stage verify, file, spec,
                       issue view|search|request|body|milestones, pr
                       view|body, guide, prompt lines, ci failed). Wrappers
                       (env, timeout, A=b cmd), sh -c, eval and $'...' are
                       refused. Output goes to
                       /dev/null, appends to review.md, rewrites
                       review.verdict.md, or, for a ferrule read command,
                       goes into the system temp directory
  the `[hook.readonly] allow` prefixes of ferrule.toml extend the allowlist
                       (`make check`). `mutating` prefixes are refused even
                       then. Record what you needed to probe as a finding
                       instead
  every call but `ferrule setup install` while the binary and the project's pin
                       or lock disagree: `ferrule=refused reason=version ... hint=<fix>`
  deny when ferrule.toml cannot be read: ferrule hook reviewer: <error>
Errors (stderr):
  ferrule hook: unreadable PreToolUse payload (...). Refusing the call
                       exit 2, which blocks the call
Exit codes: 0 ok, 2 blocked, unreadable payload or internal error (a
failing guard refuses the call).";

/// Shown after `ferrule hook checker --help`.
const CHECKER_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `PreToolUse` hook on Bash for the
fe-checker agent), not by hand.
Reads the hook payload as JSON on stdin: tool_name, tool_input.command, cwd.
Output:
  (nothing)            exit 0. The call is read-only, or only rewrites
                       check-comprehension.md or check-zoom-out.md
  one JSON line        exit 0. PermissionDecision \"deny\" with the reason
Refuses:
  any command off the read-only allowlist: ls cat head tail wc grep rg find
                       (no -exec/-delete/-fprint) sed -n (no w/e commands)
                       awk (no redirection, system, pipes) diff cmp file stat
                       tree pwd echo printf sort uniq cut tr nl basename
                       dirname realpath jq date (no -s/--set) sha256sum.
                       Rtk bypass rg. gh api graphql (queries only) and
                       gh <command> --help. git log|show|diff (no --output,
                       --ext-diff)|status|blame|grep|rev-parse|ls-files|
                       ls-tree|cat-file|merge-base|describe|shortlog, branch
                       and tag only to list. cargo test|check|clippy|tree|
                       metadata, fmt --check (no --print-config,
                       --config). Ferrule's read-only commands (board
                       show|list|field|events|vocab|dump, run
                       status|diff|log|plan-diff, stage verify, file, spec,
                       issue view|search|request|body|milestones, pr
                       view|body, guide, prompt lines, ci failed). Wrappers
                       (env, timeout, A=b cmd), sh -c, eval and $'...' are
                       refused. Output goes to
                       /dev/null, rewrites check-comprehension.md or
                       check-zoom-out.md, or, for a ferrule read command,
                       goes into the system temp directory
  the `[hook.readonly] allow` prefixes of ferrule.toml extend the allowlist
                       (`make check`). `mutating` prefixes are refused even
                       then. Record what you needed to probe as a finding
                       instead
  every call but `ferrule setup install` while the binary and the project's pin
                       or lock disagree: `ferrule=refused reason=version ... hint=<fix>`
  deny when ferrule.toml cannot be read: ferrule hook checker: <error>
Errors (stderr):
  ferrule hook: unreadable PreToolUse payload (...). Refusing the call
                       exit 2, which blocks the call
Exit codes: 0 ok, 2 blocked, unreadable payload or internal error (a
failing guard refuses the call).";

/// Shown after `ferrule hook prober --help`.
const PROBER_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `PreToolUse` hook on Write and Edit for
the fe-prober agent), not by hand.
Reads the hook payload as JSON on stdin: tool_name, tool_input.file_path.
Output:
  (nothing)            exit 0. The path is allowed (also any other tool)
  one JSON line        exit 0. PermissionDecision \"deny\" with the reason
Refuses:
  a path outside .ferrule/scratch/ and a run's diagnosis.md and question.md,
                       and every relative path. Shell commands are not
                       covered
Errors (stderr):
  ferrule hook: unreadable PreToolUse payload (...). Refusing the call
                       exit 2, which blocks the call
Exit codes: 0 ok, 2 blocked, unreadable payload or internal error (a
failing guard refuses the call).";

/// Shown after `ferrule hook session-start --help`.
const SESSION_START_AFTER_LONG_HELP: &str = "\
Called by Claude Code's settings (a `SessionStart` hook), not by hand. Reads
no input.
Output (stdout, added to the session's context):
  [ferrule] <version message>
                       the binary and the project's pin or lock disagree.
                       Follow the message
  [ferrule] unfinished cards — a run was interrupted:
  <card> <state>       one line per card in inprogress or inreview
  Ask to resume: reconcile every card against git before acting on it
  (ferrule guide show resume).
Prints nothing when there is no board or no unfinished card.
Exit codes: 0 ok, 4 internal error.
See: ferrule guide show resume";

#[derive(Debug, Subcommand)]
pub enum HookCommand {
    /// Guard every Bash call (`PreToolUse`).
    ///
    /// Refuses writes to files only ferrule writes, output floods, the git
    /// and gh calls a ferrule command replaces (naming that command), and
    /// shell constructs it cannot follow.
    #[command(after_long_help = SHELL_AFTER_LONG_HELP)]
    Shell,
    /// Strip attribution trailers from a Bash call (`PreToolUse`).
    #[command(after_long_help = ATTRIBUTION_AFTER_LONG_HELP)]
    Attribution,
    /// Keep the reviewer read-only (`PreToolUse`).
    ///
    /// Refuses every write except the run's review.md and
    /// review.verdict.md.
    #[command(after_long_help = REVIEWER_AFTER_LONG_HELP)]
    Reviewer,
    /// Keep the design checks read-only (`PreToolUse`).
    ///
    /// Refuses every write except the run's check-comprehension.md and
    /// check-zoom-out.md.
    #[command(after_long_help = CHECKER_AFTER_LONG_HELP)]
    Checker,
    /// Keep the prober's Write and Edit calls in its scratch checkout (`PreToolUse`).
    #[command(after_long_help = PROBER_AFTER_LONG_HELP)]
    Prober,
    /// Name the runs an interrupted session left (`SessionStart`).
    #[command(after_long_help = SESSION_START_AFTER_LONG_HELP)]
    SessionStart,
    /// Run a git hook (`pre-commit`, `commit-msg`, `pre-push`).
    ///
    /// `pre-commit` and `pre-push` refuse the main branch. `commit-msg`
    /// strips attribution trailers from the message file.
    #[command(after_long_help = GIT_AFTER_LONG_HELP)]
    Git {
        /// The hook git is running.
        hook: GitHook,
        /// The arguments git passes the hook.
        args: Vec<String>,
    },
}

/// The part of Claude Code's `PreToolUse` payload the guards read.
#[derive(Debug, Deserialize)]
struct Payload {
    tool_name: String,
    /// Kept whole: a rewrite hands back every field, changed or not.
    #[serde(default)]
    tool_input: Value,
    cwd: Option<PathBuf>,
}

/// Exit 2 blocks the tool call with stderr as the reason. Claude Code lets
/// a call through on any other non-zero exit, so a `PreToolUse` guard that
/// cannot read its payload, fails or panics refuses with 2 instead.
pub fn run(command: &HookCommand, input: &mut impl Read, out: &mut impl Write) -> io::Result<u8> {
    match command {
        HookCommand::SessionStart => return session_start(out),
        HookCommand::Git { hook, args } => return git::run(*hook, args, input),
        _ => {}
    }
    let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pre_tool_use(command, input, out)
    }));
    match guarded {
        Ok(Ok(code)) => Ok(code),
        Ok(Err(e)) => {
            eprintln!("ferrule hook: {e}; refusing the call");
            Ok(exit::USAGE)
        }
        Err(_) => {
            eprintln!("ferrule hook: internal error; refusing the call");
            Ok(exit::USAGE)
        }
    }
}

fn pre_tool_use(
    command: &HookCommand,
    input: &mut impl Read,
    out: &mut impl Write,
) -> io::Result<u8> {
    let mut raw = Vec::new();
    input.read_to_end(&mut raw)?;
    let payload: Payload = match serde_json::from_slice(&raw) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ferrule hook: unreadable PreToolUse payload ({e}); refusing the call");
            return Ok(exit::USAGE);
        }
    };
    if matches!(command, HookCommand::Prober) {
        let verdict = match payload.tool_name.as_str() {
            "Write" | "Edit" => {
                let path = payload.tool_input.get("file_path").and_then(Value::as_str);
                prober::write(path.unwrap_or_default(), &project::main_checkout())
                    .map(Verdict::Deny)
            }
            _ => None,
        };
        return answer(verdict, out);
    }
    if payload.tool_name != "Bash" {
        return Ok(exit::OK);
    }
    let Some(cmd) = payload.tool_input.get("command").and_then(Value::as_str) else {
        return Ok(exit::OK);
    };
    let cwd = payload.cwd.clone().unwrap_or_else(|| PathBuf::from("."));
    // A version mismatch refuses every call but the update it asks for.
    let guards = matches!(
        command,
        HookCommand::Shell | HookCommand::Reviewer | HookCommand::Checker
    );
    let mismatch = (guards && !install::is_update(cmd))
        .then(|| install::version_mismatch(&project::toplevel()))
        .flatten();
    let verdict = match command {
        _ if let Some(m) = &mismatch => Some(Verdict::Deny(m.message())),
        HookCommand::Shell => shell(cmd, &cwd),
        HookCommand::Attribution => attribution(cmd, &cwd, &payload.tool_input),
        HookCommand::Reviewer => read_only(cmd, &cwd, "reviewer", readonly::REVIEWER),
        HookCommand::Checker => read_only(cmd, &cwd, "checker", readonly::CHECKER),
        HookCommand::Prober | HookCommand::SessionStart | HookCommand::Git { .. } => None,
    };
    answer(verdict, out)
}

/// Prints what a `PreToolUse` guard decided. Nothing allows the call.
fn answer(verdict: Option<Verdict>, out: &mut impl Write) -> io::Result<u8> {
    let output = match verdict {
        None => return Ok(exit::OK),
        Some(Verdict::Deny(reason)) => json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        }),
        Some(Verdict::Rewrite(input)) => json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "updatedInput": input,
                "additionalContext": "ferrule dropped a tool-attribution trailer from this command; this repo never carries one.",
            }
        }),
    };
    writeln!(out, "{output}")?;
    Ok(exit::OK)
}

enum Verdict {
    Deny(String),
    /// The whole tool input with the command replaced.
    Rewrite(Value),
}

/// The read-only guard of `hook` with the project's extra mutating commands.
/// A config it cannot read refuses the call rather than guess.
fn read_only(cmd: &str, cwd: &Path, hook: &str, writes: readonly::Writes) -> Option<Verdict> {
    match Config::load(&project::main_checkout()) {
        Ok(config) => readonly::readonly(
            cmd,
            cwd,
            readonly::ReadonlyPolicy {
                mutating: &config.hook.readonly.mutating,
                allow: &config.hook.readonly.allow,
                limits: limits(&config),
                writes,
            },
        )
        .map(Verdict::Deny),
        Err(e) => Some(Verdict::Deny(format!("ferrule hook {hook}: {e}"))),
    }
}

/// The `cat` limits of `[guard]`.
fn limits(config: &Config) -> guard::ReadLimits {
    guard::ReadLimits {
        lines: config.guard.cat_max_lines,
        words: config.guard.cat_max_words,
    }
}

/// The command guard with the project's `[guard] allow`. A config it
/// cannot read refuses the call rather than guess.
fn shell(cmd: &str, cwd: &Path) -> Option<Verdict> {
    match Config::load(&project::main_checkout()) {
        Ok(config) => {
            let underway = ferrule_core::run::rebase::underway_worktrees(&project::Layout::new(
                project::main_checkout(),
            ));
            let live_repos: Vec<String> = super::board::store()
                .ok()
                .flatten()
                .and_then(|s| {
                    s.read(|r| Ok::<_, ferrule_core::store::Error>(live::open_repos(r)))
                        .ok()
                })
                .unwrap_or_default();
            guard::shell(
                cmd,
                cwd,
                guard::Policy {
                    limits: limits(&config),
                    live_repos: &live_repos,
                    allow: &config.guard.allow,
                    underway: &underway,
                },
            )
            .map(Verdict::Deny)
        }
        Err(e) => Some(Verdict::Deny(format!("ferrule hook shell: {e}"))),
    }
}

fn attribution(cmd: &str, cwd: &Path, tool_input: &Value) -> Option<Verdict> {
    match attribution::rewrite(cmd, cwd) {
        Rewrite::Clean => None,
        Rewrite::InFile(path) => Some(Verdict::Deny(format!(
            "{path} carries a tool-attribution trailer (Co-Authored-By / \"Generated with\"), which this repo never carries. Remove those lines from the file and retry."
        ))),
        Rewrite::Expanding => Some(Verdict::Deny(
            "The message carries a tool-attribution trailer (Co-Authored-By / \"Generated with\"), which this repo never carries, next to a $ or backtick expansion a rewrite would turn into plain text. Drop the trailer lines from the command and retry.".to_owned(),
        )),
        Rewrite::Stripped(clean) => {
            let mut input = tool_input.clone();
            input["command"] = Value::String(clean);
            Some(Verdict::Rewrite(input))
        }
    }
}

/// Unfinished runs: any card in inprogress or inreview. Silent otherwise.
#[allow(clippy::redundant_closure_for_method_calls)]
fn session_start(out: &mut impl Write) -> io::Result<u8> {
    if let Some(m) = install::version_mismatch(&project::toplevel()) {
        writeln!(out, "[ferrule] {}", m.message())?;
    }
    let Ok(Some(s)) = super::board::store() else {
        return Ok(exit::OK);
    };
    let Ok(cards) = s.read(|r| r.all()) else {
        return Ok(exit::OK);
    };
    let open: Vec<_> = cards
        .iter()
        .filter(|(_, st)| matches!(st, State::InProgress | State::InReview))
        .collect();
    if open.is_empty() {
        return Ok(exit::OK);
    }
    writeln!(out, "[ferrule] unfinished cards — a run was interrupted:")?;
    for (id, st) in open {
        writeln!(out, "{id} {}", st.as_str())?;
    }
    writeln!(
        out,
        "Ask to resume: reconcile every card against git before acting on it (ferrule guide show resume)."
    )?;
    Ok(exit::OK)
}
