//! `ferrule board`: the task board's cards, fields, moves and log.

use ferrule_core::card::board::Slug;
use ferrule_core::remote::Hosts;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use ferrule_core::card::board::{self, Cause, State};
use ferrule_core::card::typed::Name;
use ferrule_core::card::vocab;
use ferrule_core::config::Config;
use ferrule_core::git;
use ferrule_core::pr::publish;
use ferrule_core::project;
use ferrule_core::refusal::{Exit, Refusal};
use ferrule_core::run::steps;
use ferrule_core::run::testproof::TestCheck;
use ferrule_core::store::Site;
use ferrule_core::store::{Board, Error as StoreError, Origin};
use ferrule_core::term::{self, Style};

use super::{exit, internal, refuse};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CardKind {
    /// A stage card, `<slug>.s<n>`.
    Stage,
    /// A run card, `<slug>`.
    #[value(alias = "parent")]
    Run,
}

/// What `board show` prints of a card.
struct ShowPart<'a> {
    fields: bool,
    log: bool,
    last: Option<usize>,
    event: Option<&'a str>,
}

impl ShowPart<'_> {
    /// `text`, a card as `board::show` renders it, cut to this part. `log`
    /// is its log as `(at, body)`, already cut to the part's event.
    fn cut(&self, text: &str, mut log: Vec<(String, String)>) -> String {
        let fields = text.split("---\n").nth(1).unwrap_or("");
        if let Some(n) = self.last {
            log.drain(..log.len().saturating_sub(n));
        }
        let mut out = String::new();
        if self.fields {
            let _ = write!(out, "---\n{fields}---\n");
        }
        if self.log {
            for (at, body) in log {
                let _ = writeln!(out, "{at} {body}");
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CardState {
    /// Not started.
    Open,
    /// Being worked on.
    Inprogress,
    /// Waiting for review or approval.
    Inreview,
    /// Finished.
    Done,
}

const EVENTS_AFTER_LONG_HELP: &str = "\
Output:
  <card> <at> <event> ...    One log line per match across the run card and
                             all its stage cards, in the order
                             they were logged. Nothing when no line
                             matches.
Filters: --event <name> keeps that event's lines (`follow-up`, `spec-delta`,
`commit`, ...). --last <n> the latest n of them.
Refusals:
  events=refused reason=card hint=check the slug with `ferrule board list`
                             No such run (exit 1).
Exit codes: 0 ok, 1 refused, 4 internal error.
Examples:
  ferrule board events <slug> --event follow-up
  ferrule board events <slug> --event spec-delta --last 5
See: ferrule guide show board";

const BOARD_AFTER_LONG_HELP: &str = "\
Output:
  <state> <id>  <title>      One line per card, run cards before their stages.
                             The title is the card's `title` field, if any.
                             Nothing when there is no board yet.
Filters: --state keeps the cards in that state (repeat for several).
--run <slug> keeps that run card and its stages. Both together keep the
cards that match both.
Exit codes: 0 ok, 4 internal error.
Examples:
  ferrule board list --state inprogress --state inreview
  ferrule board list --run <slug>
See: ferrule guide show board";

const DUMP_AFTER_LONG_HELP: &str = "\
Output:
  One compact JSON line: `version` and `runs`, one entry per run with its
  cards, events, `waiting` stop and `archived` marker. A board with no run
  prints `{\"version\":1,\"runs\":[]}`. The global `--format` option is
  ignored: the output is always JSON.
Filters: --run <slug> keeps that run. --state keeps the runs whose card is in
that state (repeat for several), each with all its stage cards. --archived
adds the archived runs after the live ones.
Exit codes: 0 ok, 4 internal error.
Examples:
  ferrule board dump | jq .
  ferrule board dump --state inreview --state inprogress
  ferrule board dump --run <slug> --archived
See: ferrule guide show board";

const SHOW_AFTER_LONG_HELP: &str = "\
Output:
  ---                        Markdown: frontmatter between `---` fences (id,
  id: <id>                   parent for a stage card, state, then the fields),
  state: <state>             then one `<UTC minute> <event> ...` line per log
  ---                        entry, oldest first.
Filters: --fields prints only the frontmatter. --log only the log lines.
--event <name> keeps the log lines of that event (`commit`, `gauntlet`,
`test-red`, ...), --last <n> the latest n of them. Either one still prints
the frontmatter unless --log is given.
Examples:
  ferrule board show <slug>.s1 --log --last 5
  ferrule board show <slug>.s1 --event commit
Refusals:
  card-show=refused reason=card
                             No such card. Check it with
                             `ferrule board list` (hint= says so)
Exit codes: 0 ok, 1 refused, 4 internal error.
See: ferrule guide show board";

const FIELD_AFTER_LONG_HELP: &str = "\
Output:
  <value>                    The value on one line. Nothing, with exit 0, when
                             the card, the field or the log key is absent.
Fields:
  <name>                     A frontmatter field (`ferrule guide show board`)
  state                      open, inprogress, inreview or done
  log:<key>                  The value last logged under <key>: a `<key>=`
                             event's or a `<key>=` on any line, so
                             `log:commit` is the last `commit=<sha>`. A
                             line's free text never counts
  pass-sha                   The `sha=` of the last `gauntlet=pass` line

Examples:
  ferrule board field <slug> branch
  ferrule board field <slug>.s1 log:commit
  ferrule board field <slug>.s1 pass-sha
Exit codes: 0 ok, 4 internal error.
See: ferrule guide show board";

const NEW_AFTER_LONG_HELP: &str = "\
Output:
  (nothing)                      The card was created. Exit 0.
Refusals:
  card-new=refused reason=exists The card exists already. Pick another id, or
                                 change it with `ferrule board set`
  card-new=reject reason=key key=<k>
                                 <k> is not a field of this kind of card. The
                                 hint lists the allowed ones (see Fields)
  card-new=reject reason=arg arg=<a>
                                 A field argument without `=`. Write key=value
  card-new=reject reason=owned key=<k>
                                 Only a ferrule command sets <k> (gate2,
                                 gate4, branch, worktree, issue, pr).
                                 The hint names it
  card-new=reject reason=state state=done
                                 A stage card cannot start done. Create it
                                 open and move it once its commit is verified
Every refusal ends in `hint=<fix>`. Nothing is created on a refusal.
Fields (`ferrule board set` takes the same):
  stage card <slug>.s<n>         title, blocked-by, files, branch, stop.
                                 `ferrule gate approve <slug> gate2` creates
                                 the stage cards and sets title, blocked-by,
                                 files, branch and stop itself.
  run card <slug>                kind, epic, slices, issue, pr, branch,
                                 gate1, skipped, arch, no-arch, gate2, gate4,
                                 split, artifacts, worktree. The workflow
                                 sets these itself, so do not set them by
                                 hand: gate1, arch, gate2 and
                                 gate4 (`ferrule gate approve`), branch
                                 (approve gate2), kind and epic (`run init`
                                 of a slice, `gate approve gate1 --epic`),
                                 issue, slices and split (`ferrule issue
                                 file`, gate2 files the issue too), pr
                                 (`ferrule pr open`, or the first `pr push`).
Exit codes: 0 ok, 1 refused (exists), 2 rejected input, 4 internal error.
See: ferrule guide show board";

const SET_AFTER_LONG_HELP: &str = "\
Output:
  (nothing)                      The fields were written, all in one
                                 transaction. Exit 0.
Refusals:
  card-set=refused reason=card   No such card. Check it with
                                 `ferrule board list`
  card-set=refused reason=step   An important step was skipped. Carries
                                 step=<name>. The hint names who does it.
                                 Nothing is written
  card-set=reject reason=key key=<k>
                                 <k> is not a field of this kind of card. The
                                 hint lists the allowed ones, also under
                                 Fields in `ferrule board new --help` (do not
                                 hand-set the ones the workflow commands
                                 write: gate1, arch, gate2, gate4,
                                 branch, issue, pr, slices, split, steps).
                                 Every key is checked first, so nothing is
                                 written
  card-set=reject reason=arg arg=<a>
                                 A field argument without `=`. Write key=value.
                                 Nothing is written
  card-set=reject reason=owned key=<k>
                                 Only a ferrule command gives <k> a value
                                 (gate2, gate4, branch, worktree,
                                 issue, pr, steps). The hint names it.
                                 `<k>=` clears one, except steps.
                                 Nothing is written
Every refusal ends in `hint=<fix>`.
Exit codes: 0 ok, 1 refused (card), 2 rejected input, 4 internal error.
See: ferrule guide show board";

const MOVE_AFTER_LONG_HELP: &str = "\
Output:
  (nothing)                      Moved, and `moved=<state>` logged on the card.
                                 Moving to the card's own state is a no-op.
  pr-body=pushed                 The run has a PR. Its body was
                                 re-rendered and pushed.
  pr-body=unchanged              The run has a PR. The body did not change.
  pr-body=refused reason=stage-ref stage-ref=<t> hint=<fix>
                                 The body names a stage <t> that does not exist.
  pr-body=refused reason=no-merge-risk hint=<fix>
                                 pr.md of a published PR has no `## Merge risk`
                                 section. The PR keeps its body.
  pr-body=failed reason=too-large size=<n> limit=<m> hint=<fix>
                                 The body is over the host's limit after every
                                 cut. The PR keeps its body.
  pr-body=failed                 The host could not be reached or
                                 refused the update, or
                                 ferrule.toml is unreadable. The move
                                 stands (details on stderr).
Refusals:
  card-move=refused reason=card  No such card. Check it with
                                 `ferrule board list`
  card-move=refused reason=<r> from=<s> to=<s> hint=<fix>
                                 The board forbids the move. Nothing changes.
  card-move=refused reason=step  An important step was skipped. Carries
                                 step=<name> and stage=s<n>. The hint names
                                 who does it. Checked for a committed stage
                                 moved to done, before reason=unverified. A
                                 stage with a stop= line waits for
                                 approved=stage
Reasons:
  transition                     Not an allowed move for this kind of card. The
                                 hint names the moves allowed from its state:
                                   stage:  open -> inprogress
                                           inprogress -> inreview
                                           inreview -> done | inprogress
                                           done -> inprogress
                                   run card: open -> inprogress (gate2 set), or
                                               inreview (epic only)
                                             inprogress <-> inreview
                                             done -> nowhere
  blocked-by                     A stage moved to inprogress while a card in its
                                 `blocked-by` is not done
  commit                         A stage moved to done with no `commit=` in its
                                 log. Commit it with `ferrule stage commit`
  unverified                     A stage moved to done whose `commit=` sha no
                                 run `pushed=` or `gauntlet=pass` covers.
                                 `ferrule pr push` logs the `pushed=` that does
  gate2                          The run card moved to inprogress before its
                                 `gate2` field is set. `ferrule gate approve`
Exit codes: 0 ok, 1 refused (no such card), 2 refused (reason),
4 internal error.
See: ferrule guide show board";

const LOG_AFTER_LONG_HELP: &str = "\
Output:
  (nothing)                      The line was appended, stamped with the UTC
                                 minute. Exit 0.
Refusals:
  card-log=refused reason=card   No such card. Check it with
                                 `ferrule board list`
  card-log=reject reason=<r> event=<e> hint=<fix>
                                 The vocabulary refuses the line. Nothing is
                                 appended. <e> is the event without its `=`.
Reasons:
  event                          Not an event. `ferrule board vocab` lists them
  key                            A `key=value` the event does not take (a
                                 `stop` also needs `kind=`)
  scope                          The event is for the other card kind (stage
                                 or run)
  value                          A value, positional word or `-- text` the
                                 event does not accept: an empty or quoted
                                 value, a value outside the event's set, text
                                 where none is allowed or none where it is
                                 required, a missing `origin=` on `spec-delta`
  length                         The line, timestamp included, is over 160
                                 characters
  budget                         The stage card has used its `read` budget
                                 (3, or `read_budget` of `ferrule.toml`), never
                                 read past it: stop with status=blocked
  reason=typed                   A `note` that starts with an event's name.
                                 `use=<event>` names the event to log instead
  reason=inprogress              `commit=` on a card still in `inprogress`.
                                 `move=inreview` says to move it first
  reason=owner                   An event only a ferrule command writes (the
                                 `owner` column of `board vocab` says
                                 `ferrule`), e.g. `gauntlet=`. The hint names
                                 the command that logs it
  The `hint=` of `reason=value` and `reason=key` names what that event
  takes, e.g. the one-of set (`checks=` takes pass|fail), required keys
  (`stop` needs `kind=question|approval|stage|blocked`, `spec-delta` needs
  `origin=user|review|impl`) and whether `-- text` is required, optional or
  not allowed.
  `[ids]` in a hint or in `board vocab` is an optional list of fixed spec IDs
  like MB-R-001, comma-separated without spaces if several (MB-R-001,MB-R-002).
  The hint of a value refusal names what that event takes.
Exit codes: 0 ok, 1 refused (no such card), 2 rejected line, 4 internal error.
See: ferrule guide show board

Examples:
  ferrule board log <slug>.s1 note -- parses_empty passed from the start
  ferrule board log <slug>.s1 read path=src/lib.rs -- what the plan left out
  ferrule board vocab               every event and its arguments";

const VOCAB_AFTER_LONG_HELP: &str = "\
Output:
  A table, one event per line, with the columns
  scope       stage, run or both: the cards the event may be logged on
  event       The name. A trailing `=` means the value follows it (`commit=`)
  values      For a valued event: `any` or the allowed values, `|`-separated
  positional  Words before the keys: `id,kind` (a spec ID, then added,
              changed or dropped) or `[ids]` (optional fixed spec IDs like MB-R-001, comma-separated
              without spaces if several)
  keys        The `key=value` arguments the event accepts
  text        Whether `-- <free text>` is no, yes or required
  owner       `agent` for an event `board log` takes. `ferrule` for one only a
              ferrule command logs (`board log` refuses it, reason=owner)
Filters: --event <name> keeps that event (with or without its `=`). --kind
stage|run keeps the events that card kind takes (`both` events count for
either).
Refusals:
  vocab=none hint=no such event for this card kind; ferrule board vocab lists them all
              No event matches the filters. Exit 1.
Exit codes: 0 ok, 1 nothing matched, 4 internal error.
See: ferrule guide show board";

const IMPORT_AFTER_LONG_HELP: &str = "\
Output:
  import=ok cards=<n>            All <n> cards were loaded (frontmatter, log).
                                 Skipped: the run card fields `gate3`, `lane`,
                                 `upstream`, `with-arch` and `with-plan`, and a
                                 stage card's `worktree`.
Refusals:
  import=refused reason=invalid detail=\"<text>\" hint=<fix>
                                 Nothing was loaded. <text> is
                                 `<path>: <problem>` for a card file whose
                                 `id:` or `parent:` disagrees with its name,
                                 whose `state:` is not the state directory it
                                 sits in, that has a key its kind does not
                                 carry, or whose log line stamp is not
                                 `YYYY-MM-DDTHH:MM`, `card <id> is already on
                                 the board`, an I/O error or `state database:
                                 ...`. Fix the file or the board and run it
                                 again.
Exit codes: 0 ok, 2 refused, 4 internal error.
See: ferrule guide show board";

const HINT_KEY_VALUE: &str = "pass each field as key=value";
const HINT_EXISTS: &str = "pick another id, or change the card with `ferrule board set`";

fn hint_field(card: &str) -> String {
    board::fields_hint(board::CardId::parse(card).stage.is_some())
}
#[derive(Debug, Subcommand)]
pub enum BoardCommand {
    /// List every card with its state and title.
    #[command(after_long_help = BOARD_AFTER_LONG_HELP)]
    List {
        /// Only cards in this state. Repeat for several.
        #[arg(long, value_enum)]
        state: Vec<CardState>,
        /// Only this run's cards: its run card and its stages.
        #[arg(long, value_name = "SLUG")]
        run: Option<String>,
    },
    /// Print the board as one JSON document.
    #[command(after_long_help = DUMP_AFTER_LONG_HELP)]
    Dump {
        /// Only this run.
        #[arg(long, value_name = "SLUG")]
        run: Option<String>,
        /// Only runs whose card is in this state. Repeat for several.
        #[arg(long, value_enum)]
        state: Vec<CardState>,
        /// Archived runs too.
        #[arg(long)]
        archived: bool,
    },
    /// Print the log lines of a run card and its stage cards.
    #[command(after_long_help = EVENTS_AFTER_LONG_HELP)]
    Events {
        /// The run's slug.
        slug: Slug,
        /// Only the lines of this event, e.g. `follow-up` or `spec-delta`.
        #[arg(long, value_name = "NAME")]
        event: Option<String>,
        /// Only the latest n lines.
        #[arg(long, value_name = "N")]
        last: Option<usize>,
    },
    /// Print a card: frontmatter and log.
    #[command(after_long_help = SHOW_AFTER_LONG_HELP)]
    Show {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// Only the frontmatter fields.
        #[arg(long, conflicts_with_all = ["log", "last", "event"])]
        fields: bool,
        /// Only the log.
        #[arg(long)]
        log: bool,
        /// Only the latest n log lines.
        #[arg(long, value_name = "N")]
        last: Option<usize>,
        /// Only the log lines of this event, e.g. `commit` or `gauntlet`.
        #[arg(long, value_name = "NAME")]
        event: Option<String>,
    },
    /// Print one value of a card. Nothing when absent.
    #[command(after_long_help = FIELD_AFTER_LONG_HELP)]
    Field {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// A frontmatter field, `log:<key>` (the last `<key>=` in the log),
        /// `pass-sha` (the sha of the last `gauntlet=pass`) or `state`.
        field: String,
    },
    /// Create a card.
    #[command(after_long_help = NEW_AFTER_LONG_HELP)]
    New {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// The state the card starts in.
        #[arg(long, value_enum, default_value_t = CardState::Open)]
        state: CardState,
        /// Frontmatter fields, `key=value` each.
        #[arg(value_name = "KEY=VALUE")]
        fields: Vec<String>,
    },
    /// Set frontmatter fields. An empty value removes one.
    #[command(after_long_help = SET_AFTER_LONG_HELP)]
    Set {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// Frontmatter fields, `key=value` each. `key=` removes one.
        #[arg(required = true, value_name = "KEY=VALUE")]
        fields: Vec<String>,
    },
    /// Move a card to another state, if the board allows it.
    #[command(after_long_help = MOVE_AFTER_LONG_HELP)]
    Move {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// The state to move to.
        state: CardState,
    },
    /// Append an event to a card's log.
    ///
    /// Refuses an event, key or value the vocabulary does not accept, naming
    /// what it expects.
    #[command(after_long_help = LOG_AFTER_LONG_HELP)]
    Log {
        /// Card id: `<slug>` or `<slug>.s<n>`.
        #[arg(value_parser = ferrule_core::card::board::parse_card_id)]
        card: String,
        /// `<name>` or `<name>=<value>`. `board vocab` lists them.
        event: String,
        /// The event's arguments: `[positional…] [key=value…] [-- free text]`.
        #[arg(
            trailing_var_arg = true,
            allow_hyphen_values = true,
            value_name = "ARG"
        )]
        args: Vec<String>,
    },
    /// List the events `board log` accepts.
    #[command(after_long_help = VOCAB_AFTER_LONG_HELP)]
    Vocab {
        /// Only this event, with or without its `=`.
        #[arg(long, value_name = "NAME")]
        event: Option<String>,
        /// Only the events this kind of card takes.
        #[arg(long, value_enum)]
        kind: Option<CardKind>,
    },
    /// Load a markdown board into the state database: all cards or none.
    #[command(after_long_help = IMPORT_AFTER_LONG_HELP)]
    Import {
        /// Directory holding `open/`, `inprogress/`, `inreview/` and
        /// `done/`, one `<id>.md` per card.
        board: PathBuf,
    },
}

/// The board this checkout's build resolves to. `None` when there is none
/// yet, which reads as an empty board.
pub(crate) fn store() -> io::Result<Option<Board>> {
    let board = Board::open_existing(&Site::current()).map_err(internal)?;
    if let Some(b) = &board {
        notice(b);
    }
    Ok(board)
}

/// Tells on stderr that this open took a dev copy of an older shared board.
fn notice(board: &Board) {
    if let Origin::Taken {
        path,
        shared,
        schema,
    } = board.origin()
    {
        eprintln!(
            "ferrule=dev-copy copy={} shared={shared} schema={schema}",
            path.display()
        );
    }
}

/// The board this checkout's build resolves to, created when there is
/// none: for the commands that start a board.
pub(crate) fn create_store() -> io::Result<Board> {
    let board = Board::create(&Site::current()).map_err(internal)?;
    notice(&board);
    Ok(board)
}

/// The board's database when `id` names a card on it. `None` otherwise.
pub(crate) fn card_store(id: &str) -> io::Result<Option<Board>> {
    match store()? {
        Some(s) if s.read(|r| r.state(id)).map_err(internal)?.is_some() => Ok(Some(s)),
        _ => Ok(None),
    }
}

fn state(s: CardState) -> State {
    match s {
        CardState::Open => State::Open,
        CardState::Inprogress => State::InProgress,
        CardState::Inreview => State::InReview,
        CardState::Done => State::Done,
    }
}

/// `key=value` arguments. The first without `=` is returned as the error.
fn key_values(args: &[String]) -> Result<Vec<(String, String)>, String> {
    args.iter()
        .map(|a| {
            a.split_once('=')
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .ok_or_else(|| a.clone())
        })
        .collect()
}

/// `board log`'s words after the event, `--` included: clap consumes a `--`
/// that comes right after the event as its own escape, so it is taken back
/// from the raw arguments, whose tail the parsed words are.
fn with_separator(args: &[String]) -> Vec<String> {
    // Lossy, as main reads them: `env::args` panics on a word that is not
    // UTF-8.
    let raw: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let separated = raw
        .len()
        .checked_sub(args.len() + 1)
        .is_some_and(|i| raw[i] == "--");
    let mut out = Vec::with_capacity(args.len() + 1);
    if separated {
        out.push("--".to_owned());
    }
    out.extend(args.iter().cloned());
    out
}

pub fn run(command: &BoardCommand, style: Option<Style>, out: &mut impl Write) -> io::Result<u8> {
    match command {
        BoardCommand::Field { card, field: f } => field(card, f, out),
        BoardCommand::Log { card, event, args } => log(card, event, &with_separator(args), out),
        BoardCommand::Move { card, state: to } => move_card(card, state(*to), out),
        BoardCommand::Show {
            card,
            fields,
            log,
            last,
            event,
        } => {
            let part = ShowPart {
                fields: !*log,
                log: !*fields,
                last: *last,
                event: event.as_deref(),
            };
            show(card, &part, style, out)
        }
        BoardCommand::Events { slug, event, last } => events(slug, event.as_deref(), *last, out),
        BoardCommand::List { state: states, run } => {
            let states: Vec<State> = states.iter().map(|s| state(*s)).collect();
            list(&states, run.as_deref(), style, out)
        }
        BoardCommand::Dump {
            run,
            state: states,
            archived,
        } => {
            let states: Vec<State> = states.iter().map(|s| state(*s)).collect();
            dump_board(run.as_deref(), &states, *archived, out)
        }
        BoardCommand::Import { board } => import(board, out),
        BoardCommand::Vocab { event, kind } => {
            let scope = kind.map(|k| match k {
                CardKind::Stage => vocab::Scope::Stage,
                CardKind::Run => vocab::Scope::Parent,
            });
            if let Some(table) = vocab::table_for(event.as_deref(), scope) {
                write!(out, "{table}")?;
                return Ok(exit::OK);
            }
            writeln!(
                out,
                "vocab=none hint=no such event for this card kind; ferrule board vocab lists them all"
            )?;
            Ok(exit::REFUSED)
        }
        BoardCommand::New {
            card,
            state: st,
            fields,
        } => new(card, state(*st), fields, out),
        BoardCommand::Set { card, fields } => set(card, fields, out),
    }
}

fn field(card: &str, field: &str, out: &mut impl Write) -> io::Result<u8> {
    let Some(s) = store()? else {
        return Ok(exit::OK);
    };
    let value = s
        .read(|r| match field {
            "state" => Ok(r.state(card)?.map(|st| st.as_str().to_owned())),
            "pass-sha" => Ok(r.pass_shas(card)?.pop()),
            f => match f.strip_prefix("log:") {
                Some(key) => r.last_logged(card, key),
                None => r.field(card, f),
            },
        })
        .map_err(internal)?;
    if let Some(v) = value {
        writeln!(out, "{v}")?;
    }
    Ok(exit::OK)
}

fn log(card: &str, event: &str, args: &[String], out: &mut impl Write) -> io::Result<u8> {
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("card-log"));
    };
    let config = super::config()?;
    match s.write(|w| {
        w.log_with_budget(
            card,
            event,
            args,
            &board::now(),
            config.thresholds.read_budget,
            true,
        )
    }) {
        Ok(()) => Ok(exit::OK),
        Err(e) => match &e.cause {
            Cause::NoCard => refuse(out, &Refusal::card("card-log")),
            Cause::Rejected(r) => refuse(out, &r.refusal()),
            Cause::Exists
            | Cause::BadId
            | Cause::Field(_)
            | Cause::Refused { .. }
            | Cause::Sql(_) => Err(internal(e)),
        },
    }
}

fn move_card(card: &str, to: State, out: &mut impl Write) -> io::Result<u8> {
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("card-move"));
    };
    if to == State::Done
        && let Some(skipped) = skipped_step(&s, card)?
    {
        return refuse(out, &skipped.refusal("card-move"));
    }
    let cwd = std::env::current_dir()?;
    let contains = |c: &str, h: &str| git::is_ancestor(&cwd, c, h);
    match s.write(|w| w.move_card(card, to, &board::now(), &contains)) {
        Ok(()) => {
            sync_body(&mut s, card, out)?;
            Ok(exit::OK)
        }
        Err(e) => match e.move_refusal(to) {
            Some(r) => refuse(out, &r),
            None => Err(internal(e)),
        },
    }
}

/// The step a committed stage in review lacks before it is done. Any other
/// card gets the board's own answer.
fn skipped_step(s: &Board, card: &str) -> io::Result<Option<steps::Skipped>> {
    let id = board::CardId::parse(card);
    let Some(n) = id.stage.and_then(|n| n.parse().ok()) else {
        return Ok(None);
    };
    let layout = super::layout();
    let config = Config::load(&layout.root).unwrap_or_default();
    s.read(|r| {
        let committed =
            r.state(card)? == Some(State::InReview) && !r.events(card, &[Name::Commit])?.is_empty();
        if !committed {
            return Ok(None);
        }
        let point = steps::Point::StageDone(n);
        steps::skipped(&r.run(&layout, id.run), &config, point)
    })
    .map_err(internal)
}

fn show(card: &str, part: &ShowPart, style: Option<Style>, out: &mut impl Write) -> io::Result<u8> {
    let shown = match store()? {
        Some(s) => s
            .read(|r| {
                r.show(card)?
                    .map(|text| Ok::<_, StoreError>((text, r.log_lines(card, part.event)?)))
                    .transpose()
            })
            .map_err(internal)?,
        None => None,
    };
    if let Some((text, log)) = shown {
        let text = part.cut(&text, log);
        match style {
            Some(s) if part.fields => write!(out, "{}", styled_card(&text, s))?,
            Some(s) => write!(out, "{}", styled_card(&format!("---\n---\n{text}"), s))?,
            None => write!(out, "{text}")?,
        }
        Ok(exit::OK)
    } else {
        refuse(out, &Refusal::card("card-show"))
    }
}

/// `board::show`'s card as aligned fields over its log, timestamps dimmed.
fn styled_card(text: &str, s: Style) -> String {
    let mut parts = text.splitn(3, "---\n");
    let fields = parts.nth(1).unwrap_or("");
    let log = parts.next().unwrap_or("");
    let pairs: Vec<(&str, &str)> = fields.lines().filter_map(|l| l.split_once(": ")).collect();
    let w = pairs.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (k, v) in pairs {
        let v = if k == "state" {
            term::state(v, s)
        } else {
            term::sanitize(v)
        };
        let _ = writeln!(out, "{}  {v}", term::strong(&format!("{k:<w$}"), s));
    }
    if !log.is_empty() {
        out.push('\n');
    }
    for line in log.lines() {
        let (at, body) = line.split_once(' ').unwrap_or((line, ""));
        let _ = writeln!(out, "{}  {}", term::faint(at, s), term::sanitize(body));
    }
    out
}

fn events(
    slug: &str,
    event: Option<&str>,
    last: Option<usize>,
    out: &mut impl Write,
) -> io::Result<u8> {
    let Some(s) = card_store(slug)? else {
        return refuse(out, &Refusal::card("events"));
    };
    let mut lines: Vec<String> = s
        .read(|r| r.run_log_lines(slug, event))
        .map_err(internal)?
        .into_iter()
        .map(|(card, at, body)| format!("{card} {at} {body}"))
        .collect();
    if let Some(n) = last {
        lines.drain(..lines.len().saturating_sub(n));
    }
    for line in lines {
        writeln!(out, "{line}")?;
    }
    Ok(exit::OK)
}

fn dump_board(
    run: Option<&str>,
    states: &[State],
    archived: bool,
    out: &mut impl Write,
) -> io::Result<u8> {
    let Some(s) = store()? else {
        writeln!(out, "{{\"version\":1,\"runs\":[]}}")?;
        return Ok(exit::OK);
    };
    let doc = s
        .read(|r| ferrule_core::card::dump::dump(r, run, states, archived))
        .map_err(internal)?;
    writeln!(out, "{}", serde_json::to_string(&doc).map_err(internal)?)?;
    Ok(exit::OK)
}

fn list(
    states: &[State],
    run: Option<&str>,
    style: Option<Style>,
    out: &mut impl Write,
) -> io::Result<u8> {
    let Some(s) = store()? else {
        return Ok(exit::OK);
    };
    let cards = s
        .read(|r| {
            r.all()?
                .into_iter()
                .filter(|(id, st)| {
                    (states.is_empty() || states.contains(st))
                        && run.is_none_or(|run| board::CardId::parse(id).run == run)
                })
                .map(|(id, st)| {
                    let title = r.field(&id, "title")?;
                    Ok::<_, StoreError>((id, st, title))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(internal)?;
    for (id, st, title) in cards {
        let state = match style {
            Some(style) => format!(
                "{}{}",
                term::state(st.as_str(), style),
                " ".repeat(10 - st.as_str().len())
            ),
            None => format!("{:<10}", st.as_str()),
        };
        match title {
            Some(t) => writeln!(out, "{state} {id}  {t}")?,
            None => writeln!(out, "{state} {id}")?,
        }
    }
    Ok(exit::OK)
}

/// `<verb>=reject reason=arg`: a field argument without `=`.
fn bad_arg(verb: &'static str, arg: &str) -> Refusal {
    Refusal::new(verb, "arg")
        .reject()
        .field("arg", arg)
        .hint(HINT_KEY_VALUE)
        .exit(Exit::Usage)
}

/// `<verb>=reject reason=key`: not a field of this kind of card.
fn bad_key(verb: &'static str, key: &str, card: &str) -> Refusal {
    Refusal::new(verb, "key")
        .reject()
        .field("key", key)
        .hint(hint_field(card))
        .exit(Exit::Usage)
}

/// A value for a key only ferrule commands set, refused naming the command.
/// `board set` may clear such a key unless the board says it stays. A key
/// the card's kind does not take is skipped: the board refuses it as a key.
fn owned(verb: &'static str, card: &str, fields: &[(String, String)]) -> Option<Refusal> {
    let id = board::CardId::parse(card);
    let mut taken = fields.iter().filter(|(k, _)| board::allowed(&id, k));
    taken.find_map(|(k, v)| {
        let hint = if !v.is_empty() {
            format!("only ferrule sets {k}, with `{}`", board::field_owner(k)?)
        } else if verb == "card-set" && !board::clearable(k) {
            format!("{k} stays set: it turns on the step checks of the run")
        } else {
            return None;
        };
        Some(
            Refusal::new(verb, "owned")
                .reject()
                .field("key", k)
                .hint(hint)
                .exit(Exit::Usage),
        )
    })
}

fn new(card: &str, st: State, fields: &[String], out: &mut impl Write) -> io::Result<u8> {
    let fields = match key_values(fields) {
        Ok(f) => f,
        Err(arg) => return refuse(out, &bad_arg("card-new", &arg)),
    };
    if let Some(r) = owned("card-new", card, &fields) {
        return refuse(out, &r);
    }
    if st == State::Done && board::CardId::parse(card).stage.is_some() {
        let r = Refusal::new("card-new", "state")
            .reject()
            .field("state", st)
            .hint("create the stage open; `ferrule board move` takes it to done once its commit is verified")
            .exit(Exit::Usage);
        return refuse(out, &r);
    }
    let mut s = create_store()?;
    match s.write(|w| w.create(card, st, &fields, &board::now())) {
        Ok(()) => Ok(exit::OK),
        Err(e) => match &e.cause {
            Cause::Exists => refuse(out, &Refusal::new("card-new", "exists").hint(HINT_EXISTS)),
            Cause::Field(k) => refuse(out, &bad_key("card-new", k, card)),
            // Create looks no card up, and the id was checked when parsed.
            Cause::NoCard
            | Cause::BadId
            | Cause::Rejected(_)
            | Cause::Refused { .. }
            | Cause::Sql(_) => Err(internal(e)),
        },
    }
}

fn set(card: &str, fields: &[String], out: &mut impl Write) -> io::Result<u8> {
    let fields = match key_values(fields) {
        Ok(f) => f,
        Err(arg) => return refuse(out, &bad_arg("card-set", &arg)),
    };
    if let Some(r) = owned("card-set", card, &fields) {
        return refuse(out, &r);
    }
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("card-set"));
    };
    if fields
        .iter()
        .any(|(k, v)| k == "diagnosis" && v == "reproduced")
    {
        let layout = super::layout();
        let config = Config::load(&layout.root).unwrap_or_default();
        let skipped = s
            .read(|r| steps::skipped(&r.run(&layout, card), &config, steps::Point::Diagnosed))
            .map_err(internal)?;
        if let Some(skipped) = skipped {
            return refuse(out, &skipped.refusal("card-set"));
        }
    }
    match s.write(|w| w.set_all(card, &fields)) {
        Ok(()) => Ok(exit::OK),
        Err(e) => match &e.cause {
            Cause::NoCard => refuse(out, &Refusal::card("card-set")),
            Cause::Field(k) => refuse(out, &bad_key("card-set", k, card)),
            // Set creates no card.
            Cause::Exists
            | Cause::BadId
            | Cause::Rejected(_)
            | Cause::Refused { .. }
            | Cause::Sql(_) => Err(internal(e)),
        },
    }
}

fn import(board_dir: &Path, out: &mut impl Write) -> io::Result<u8> {
    let mut s = create_store()?;
    match s.import(board_dir, &board::now()) {
        Ok(n) => {
            writeln!(out, "import=ok cards={n}")?;
            Ok(exit::OK)
        }
        Err(e) => {
            let r = Refusal::new("import", "invalid")
                .detail(e.to_string())
                .hint("fix the file or the board the detail names, then import again")
                .exit(Exit::Usage);
            refuse(out, &r)
        }
    }
}

/// `f` on the publish run for `slug`, over the open board `s`.
pub(crate) fn run_on<T>(
    s: &mut Board,
    config: &Config,
    slug: &str,
    f: impl FnOnce(&mut publish::Run) -> T,
) -> T {
    let layout = ferrule_core::project::Layout::new(project::main_checkout());
    let now = board::now();
    let hosts = Hosts::from_config(config, &layout.root);
    let mut run = publish::Run::new(s, &layout, config, slug, &now, &hosts);
    f(&mut run)
}

/// After a move, the run's PR body re-rendered and pushed when the
/// run has a PR. A failure to reach the host does not undo the move.
#[allow(clippy::redundant_closure_for_method_calls)]
pub(crate) fn sync_body(s: &mut Board, card: &str, out: &mut impl Write) -> io::Result<()> {
    let run = publish::run_of(card);
    // The card has moved by now, so a config that cannot be read fails the
    // sync, not the command.
    let config = match super::config() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("pr body: {e}");
            if s.read(|r| r.field(run, "pr")).map_err(internal)?.is_some() {
                writeln!(out, "pr-body=failed")?;
            }
            return Ok(());
        }
    };
    match run_on(s, &config, run, |r| r.sync_body()) {
        Ok(Some(sync)) => writeln!(out, "{sync}"),
        Ok(None) => Ok(()),
        Err(e) => {
            eprintln!("pr body: {e}");
            writeln!(out, "pr-body=failed")
        }
    }
}

/// The checks before a commit, the commit, then `commit=` on the card.
pub(super) fn commit(
    card: Option<&str>,
    message: &[String],
    replaced: &[(String, String)],
    add: &[String],
    out: &mut impl Write,
) -> io::Result<u8> {
    use ferrule_core::run::commit::{self, CommitArgs};
    let here = std::env::current_dir()?;
    let config = super::config()?;
    let mut db = if card.is_some() { store()? } else { None };
    let message = message.join("\n\n");
    let done = commit::commit(
        db.as_mut(),
        &here,
        &config.main_branch,
        CommitArgs {
            card,
            message: &message,
            add,
        },
        TestCheck {
            commands: &config.test,
            replaced,
        },
        &board::now(),
    )
    .map_err(internal)?;
    let c = match done {
        Ok(c) => c,
        Err(r) => return refuse(out, &r.refusal(card)),
    };
    print_committed(&c, card, out)
}

/// The checks of `--adopt`, then `commit=` of HEAD on the card. No commit is made.
pub(super) fn adopt(
    card: &str,
    sha: &str,
    replaced: &[(String, String)],
    out: &mut impl Write,
) -> io::Result<u8> {
    use ferrule_core::run::commit;
    let here = std::env::current_dir()?;
    let config = super::config()?;
    let mut db = store()?;
    let done = commit::adopt(
        db.as_mut(),
        &here,
        &config.main_branch,
        card,
        sha,
        TestCheck {
            commands: &config.test,
            replaced,
        },
        &board::now(),
    )
    .map_err(internal)?;
    let c = match done {
        Ok(c) => c,
        Err(r) => return refuse(out, &r.refusal(Some(card))),
    };
    print_committed(&c, Some(card), out)
}

fn print_committed(
    c: &ferrule_core::run::commit::Committed,
    card: Option<&str>,
    out: &mut impl Write,
) -> io::Result<u8> {
    write!(out, "commit=done sha={}", c.sha)?;
    match &c.logged {
        None => {}
        Some(Ok(id)) => write!(out, " card={id}")?,
        Some(Err(e)) => {
            writeln!(out, " card-log=failed")?;
            eprintln!(
                "stage commit: committed {} but could not log it on {}: {e}",
                c.sha,
                card.unwrap_or("")
            );
            return Ok(exit::REFUSED);
        }
    }
    writeln!(out)?;
    Ok(exit::OK)
}
