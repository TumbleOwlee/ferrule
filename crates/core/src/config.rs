//! `.ferrule/ferrule.toml`: what differs between projects, read once per
//! command. Every key has a default, so a project without the file works.
//! An unknown key is refused.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Deserializer};

use crate::hook::guard::ReadLimits;
use crate::run::testproof::TestCommands;

/// The settings file's name inside `.ferrule/`.
pub const FILE: &str = "ferrule.toml";

/// A project's settings. Every key is optional and an unknown one is an error.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The ferrule version the project is pinned to.
    pub version: Option<String>,
    /// `hosts`, which earlier versions wrote and nothing reads.
    #[serde(rename = "hosts")]
    legacy_hosts: Ignored,
    /// The project's stack, detected at install.
    pub stack: Option<String>,
    /// The branch runs merge into.
    pub main_branch: String,
    /// `[backend]`: the issue tracker and the code host.
    pub backend: Backend,
    /// `[gauntlet]`: the build, lint and test steps.
    pub gauntlet: Gauntlet,
    /// `[viewer]`: how approval files are shown.
    pub viewer: Viewer,
    /// `[hook]`: the agent guards' own settings.
    pub hook: Hook,
    /// `[guard]`: the session guard's settings.
    pub guard: Guard,
    /// `[design]`: the models of competing designs.
    pub design: Design,
    /// `[thresholds]`: the limits commands enforce.
    pub thresholds: Thresholds,
    /// `[test]`: the commands that run single tests.
    pub test: TestCommands,
}

/// A value accepted and dropped, so a key nothing reads any more still
/// loads under `deny_unknown_fields`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Ignored;

impl<'de> Deserialize<'de> for Ignored {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(d).map(|_| Ignored)
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: None,
            legacy_hosts: Ignored,
            stack: None,
            main_branch: "main".to_owned(),
            backend: Backend::default(),
            gauntlet: Gauntlet::default(),
            viewer: Viewer::default(),
            hook: Hook::default(),
            guard: Guard::default(),
            design: Design::default(),
            thresholds: Thresholds::default(),
            test: TestCommands::default(),
        }
    }
}

/// Which hosts a project works with.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Backend {
    /// Where issues live.
    pub tracker: Tracker,
    /// Where pull requests and their CI live. `ci`, its former name, is
    /// still read.
    #[serde(alias = "ci")]
    pub host: Host,
}

/// An issue tracker ferrule supports.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Tracker {
    /// Through `gh`.
    #[default]
    Github,
    /// Through the REST API, credentials in `.ferrule/jira.local.json`.
    Jira,
}

/// A code host ferrule supports.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Host {
    /// Through `gh`.
    #[default]
    Github,
    /// Through the REST API, credentials in `.ferrule/bitbucket.local.json`.
    Bitbucket,
}

/// The project's own checks.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Gauntlet {
    /// Run in order in the worktree. The first failure ends the gauntlet.
    pub step: Vec<Step>,
}

/// One command of the gauntlet.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// The word `gauntlet=fail step=<name>` reports.
    pub name: String,
    /// Program and arguments, run without a shell.
    pub cmd: Vec<String>,
    /// `90s`, `15m`, `1h`.
    #[serde(default = "default_timeout", deserialize_with = "duration")]
    pub timeout: Duration,
    /// How the pass's `cov=` is read from this step's output.
    #[serde(default)]
    pub coverage: Option<Coverage>,
    /// The levels this step runs at besides full. `[full]` when absent.
    #[serde(default = "default_at")]
    pub at: Vec<Level>,
}

/// How much of the gauntlet runs: a push, a review point or gate 3.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Before a push.
    Push,
    /// At a review point.
    Review,
    /// Every step, at gate 3.
    Full,
}

fn default_at() -> Vec<Level> {
    vec![Level::Full]
}

/// How a step's output yields the line coverage.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Coverage {
    /// The third percentage on `cargo llvm-cov`'s last `TOTAL` line.
    LlvmCov,
}

pub(crate) fn default_timeout() -> Duration {
    Duration::from_mins(30)
}

/// `<n>s`, `<n>m` or `<n>h`.
fn parse_duration(s: &str) -> Option<Duration> {
    let unit = s.chars().next_back()?;
    let n: u64 = s[..s.len() - unit.len_utf8()].parse().ok()?;
    let secs = match unit {
        's' => n,
        'm' => n.checked_mul(60)?,
        'h' => n.checked_mul(3600)?,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

fn duration<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
    let s = String::deserialize(d)?;
    parse_duration(&s)
        .ok_or_else(|| serde::de::Error::custom(format!("expected <n>s, <n>m or <n>h, got {s}")))
}

fn models<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let models = Vec::<String>::deserialize(d)?;
    let distinct: HashSet<&String> = models.iter().collect();
    if (2..=3).contains(&models.len()) && distinct.len() == models.len() {
        Ok(models)
    } else {
        Err(serde::de::Error::custom(
            "[design] models must list two or three different models",
        ))
    }
}

/// One `[[test.command]]` table.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestCommandConfig {
    /// Starts the names of this command's tests. Required with several commands.
    pub prefix: Option<String>,
    /// Program and arguments, run without a shell. `{test}` is replaced by
    /// the test name without its prefix, a whole `{…}` argument holding
    /// `{test}` repeats its words once per name, and `{test<sep>}` joins the
    /// names by `<sep>`.
    pub run: Vec<String>,
    /// A regular expression a failing run prints a line of. `{test}` stands
    /// for the escaped name. Unset: a non-zero exit is the failure.
    pub failed: Option<String>,
    /// `"regex"`: every test name in `run` gets its regex metacharacters
    /// backslash-escaped. Unset: names unescaped.
    pub escape: Option<String>,
    /// Globs of the files this command's tests live in.
    #[serde(default)]
    pub files: Vec<String>,
    /// A regular expression with a `name` group a test's declaration matches.
    pub declare: Option<String>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RawTest {
    /// `[[test.command]]` tables, or the old string list as one unprefixed
    /// command.
    #[serde(deserialize_with = "test_commands")]
    pub(crate) command: Vec<TestCommandConfig>,
    /// `90s`, `15m`, `1h`. Shared by every command.
    #[serde(deserialize_with = "duration")]
    pub(crate) timeout: Duration,
}

impl Default for RawTest {
    fn default() -> Self {
        RawTest {
            command: Vec::new(),
            timeout: default_timeout(),
        }
    }
}

fn test_commands<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<TestCommandConfig>, D::Error> {
    use serde::de::Error;
    let value = toml::Value::deserialize(d)?;
    let toml::Value::Array(items) = &value else {
        return Err(D::Error::custom(
            "[test] command must be a list of arguments or [[test.command]] tables",
        ));
    };
    if items.iter().all(toml::Value::is_str) {
        let run = items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        return Ok(vec![TestCommandConfig {
            prefix: None,
            run,
            failed: None,
            escape: None,
            files: Vec::new(),
            declare: None,
        }]);
    }
    value.try_into().map_err(D::Error::custom)
}

/// Where `prompt show` opens files.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Viewer {
    /// Program and arguments. Each file's path is appended. Unset: the
    /// files are printed to stdout.
    pub command: Option<Vec<String>>,
}

/// The settings of the agent hooks.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Hook {
    /// `[hook.readonly]`: the read-only guards.
    pub readonly: Readonly,
}

/// The command guard of every session.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Guard {
    /// Raw commands the project re-opens although ferrule replaces them,
    /// as word prefixes (`gh api`).
    pub allow: Vec<String>,
    /// Most lines a `cat` may read.
    pub cat_max_lines: usize,
    /// Most words a `cat` may read.
    pub cat_max_words: usize,
}

impl Default for Guard {
    fn default() -> Self {
        Guard {
            allow: Vec::new(),
            cat_max_lines: ReadLimits::DEFAULT.lines,
            cat_max_words: ReadLimits::DEFAULT.words,
        }
    }
}

/// How competing designs are drafted.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Design {
    /// The models that draft, one design each.
    #[serde(deserialize_with = "models")]
    pub models: Vec<String>,
}

impl Default for Design {
    fn default() -> Self {
        Design {
            models: vec!["opus".to_owned(), "fable".to_owned()],
        }
    }
}

/// What the read-only guards refuse or allow beyond their own lists.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Readonly {
    /// Commands the reviewer's and the checker's guards refuse besides their own list, as word
    /// prefixes (`cargo add` refuses `cargo add serde`).
    pub mutating: Vec<String>,
    /// Commands the reviewer's and the checker's guards let through besides their allowlist, as
    /// word prefixes (`make check` allows `make check ARGS=x`).
    pub allow: Vec<String>,
}

/// The limits commands enforce.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Thresholds {
    /// `read` events one stage card may carry.
    pub read_budget: usize,
    /// A user-facing summary longer than this is refused.
    pub summary_max_lines: usize,
    /// A user-facing summary with more bytes is refused.
    pub summary_max_bytes: usize,
    /// `spec related`, `spec refs` and `issue search` print at most this
    /// many hits. More is refused.
    pub search_max: usize,
    /// How long `ci wait` waits for the PR's checks before giving up.
    #[serde(deserialize_with = "duration")]
    pub ci_wait: Duration,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            read_budget: 3,
            summary_max_lines: 25,
            summary_max_bytes: 2048,
            search_max: 40,
            ci_wait: Duration::from_hours(2),
        }
    }
}

/// Why the settings did not load.
#[derive(Debug)]
pub enum Error {
    /// The file exists and could not be read.
    Io(std::io::Error),
    /// The file is not valid TOML or holds an unknown key.
    Parse(toml::de::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{FILE}: {e}"),
            Error::Parse(e) => write!(f, "{FILE}: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Parse(e) => Some(e),
        }
    }
}

impl Config {
    /// `<root>/.ferrule/ferrule.toml`, or the defaults when it is absent.
    pub fn load(root: &Path) -> Result<Self, Error> {
        let path = root.join(crate::project::DIR).join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(Error::Parse),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(Error::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GA-E-009 — a step's `at` parses, defaults to `[full]` and
    /// refuses an unknown level.
    #[test]
    fn ut_step_at_parses_defaults_and_refuses_unknown() {
        let c: Config = toml::from_str(
            "[[gauntlet.step]]\nname = \"a\"\ncmd = [\"x\"]\nat = [\"push\", \"review\"]\n\
             [[gauntlet.step]]\nname = \"b\"\ncmd = [\"y\"]\n",
        )
        .unwrap();
        assert_eq!(c.gauntlet.step[0].at, vec![Level::Push, Level::Review]);
        assert_eq!(c.gauntlet.step[1].at, vec![Level::Full]);
        let bad = toml::from_str::<Config>(
            "[[gauntlet.step]]\nname = \"a\"\ncmd = [\"x\"]\nat = [\"never\"]\n",
        );
        assert!(bad.is_err());
    }

    /// GW-R-100 — `[test]` defaults to no command and a 30-minute timeout.
    #[test]
    fn ut_test_table_defaults() {
        let d = Config::default();
        assert_eq!(d.test, TestCommands::default());
        assert!(d.test.command.is_empty());
        assert_eq!(d.test.timeout, Duration::from_mins(30));
        let c: Config = toml::from_str("[test]\ncommand = [\"x\", \"{test}\"]\n").unwrap();
        assert_eq!(c.test.timeout, Duration::from_mins(30));
        let c: Config = toml::from_str("[test]\ntimeout = \"90s\"\n").unwrap();
        assert_eq!(c.test.timeout, Duration::from_secs(90));
        assert!(c.test.command.is_empty());
    }

    fn load(text: &str) -> Result<Config, toml::de::Error> {
        toml::from_str(text)
    }

    fn table(body: &str) -> String {
        format!("[[test.command]]\nrun = [\"x\", \"{{test}}\"]\n{body}\n")
    }

    /// The old `[test] command` list loads as one unprefixed command with neither pattern.
    #[test]
    fn ut_test_command_list_loads_as_one_command() {
        let c = load("[test]\ncommand = [\"sh\", \"-c\", \"run --filter={test}\"]\n").unwrap();
        assert_eq!(
            c.test.command,
            vec![TestCommandConfig {
                prefix: None,
                run: vec!["sh".into(), "-c".into(), "run --filter={test}".into()],
                failed: None,
                escape: None,
                files: Vec::new(),
                declare: None,
            }]
        );
        let c = load(&format!(
            "{}{}",
            table("prefix = \"a:\"\nfailed = \"^F {test}$\"\nfiles = [\"*.rs\"]\ndeclare = \"fn (?P<name>\\\\w+)\""),
            ""
        ))
        .unwrap();
        assert_eq!(c.test.command[0].prefix.as_deref(), Some("a:"));
        assert_eq!(c.test.command[0].files, ["*.rs"]);
        assert!(load("[test]\ncommand = 3\n").is_err());
    }

    /// GW-E-031 — a test command with no `{test}` argument is refused at load.
    #[test]
    fn ut_test_command_needs_a_placeholder() {
        for bad in ["[\"make\", \"check\"]", "[]"] {
            let e = load(&format!("[test]\ncommand = {bad}\n")).unwrap_err();
            assert!(
                e.to_string()
                    .contains("test command needs a {test} argument"),
                "{e}"
            );
        }
        let e = load("[[test.command]]\nrun = [\"make\"]\n").unwrap_err();
        assert!(e.to_string().contains("needs a {test} argument"), "{e}");
        assert!(load("[test]\nnope = 1\n").is_err());
    }

    /// GW-R-105 — several commands each need a prefix.
    #[test]
    fn ut_test_commands_need_prefixes_when_several() {
        let two = format!("{}{}", table("prefix = \"a:\""), table(""));
        let e = load(&two).unwrap_err();
        assert!(e.to_string().contains("needs a prefix"), "{e}");
        let ok = format!("{}{}", table("prefix = \"a:\""), table("prefix = \"b:\""));
        assert_eq!(load(&ok).unwrap().test.command.len(), 2);
        assert!(load(&table("")).is_ok());
    }

    /// GW-E-037 — a prefix starting another is refused, naming both.
    #[test]
    fn ut_test_prefix_starting_another_is_refused() {
        let text = format!(
            "{}{}",
            table("prefix = \"web:\""),
            table("prefix = \"web:e2e:\"")
        );
        let e = load(&text).unwrap_err().to_string();
        assert!(e.contains("web:") && e.contains("web:e2e:"), "{e}");
    }

    /// GW-E-041 — a pattern that is no regular expression is refused.
    #[test]
    fn ut_test_pattern_must_compile() {
        let e = load(&table("failed = \"(\"")).unwrap_err().to_string();
        assert!(e.contains("failed"), "{e}");
        let e = load(&table("files = [\"*.rs\"]\ndeclare = \"(?P<name>\""))
            .unwrap_err()
            .to_string();
        assert!(e.contains("declare"), "{e}");
    }

    /// GW-E-042 — a declaration pattern needs a `name` group.
    #[test]
    fn ut_test_declare_needs_a_name_group() {
        let e = load(&table("files = [\"*.rs\"]\ndeclare = \"fn (\\\\w+)\""))
            .unwrap_err()
            .to_string();
        assert!(e.contains("name"), "{e}");
    }

    /// GW-E-043 — files and a declaration pattern go together.
    #[test]
    fn ut_test_files_and_declare_go_together() {
        assert!(load(&table("files = [\"*.rs\"]")).is_err());
        assert!(load(&table("declare = \"fn (?P<name>x)\"")).is_err());
    }

    /// GA-R-113 — `[thresholds]` no longer reads the stage-stop size keys.
    #[test]
    fn ut_thresholds_refuse_the_stage_stop_keys() {
        for key in [
            "stage_stop_lines",
            "stage_stop_files",
            "stage_stop_checkpoint",
        ] {
            let text = format!("[thresholds]\n{key} = 3\n");
            assert!(toml::from_str::<Config>(&text).is_err(), "{key}");
        }
    }

    #[test]
    fn ut_defaults_and_partial_files() {
        let c: Config = toml::from_str("[thresholds]\nread_budget = 7\n").unwrap();
        assert_eq!(c.main_branch, "main");
        assert_eq!(c.thresholds.read_budget, 7);
        assert_eq!(c.viewer.command, None);
    }

    /// SG-R-019 — `[guard]` defaults the `cat` limits to 200 lines and 1,500
    /// words and reads `cat_max_lines`.
    #[test]
    fn ut_guard_defaults_the_cat_limits() {
        let g = Guard::default();
        assert_eq!((g.cat_max_lines, g.cat_max_words), (200, 1500));
        let c: Config = toml::from_str("[guard]\ncat_max_lines = 5\n").unwrap();
        assert_eq!((c.guard.cat_max_lines, c.guard.cat_max_words), (5, 1500));
    }

    #[test]
    fn ut_the_designs_example_parses() {
        let c: Config = toml::from_str(
            r#"
version = "0.4.2"
hosts = ["claude"]
stack = "rust"

[backend]
tracker = "github"
host = "github"

[[gauntlet.step]]
name = "fmt"
cmd = ["cargo", "fmt", "--check"]
timeout = "15m"

[[gauntlet.step]]
name = "cov"
cmd = ["cargo", "llvm-cov", "--workspace", "--fail-under-lines", "80"]
timeout = "30m"
coverage = "llvm-cov"

[viewer]
command = ["glow"]

[hook.readonly]
mutating = ["cargo add", "cargo remove", "cargo install", "cargo update"]
allow = ["make check"]

[thresholds]
read_budget = 3
summary_max_lines = 25
summary_max_bytes = 2048
ci_wait = "45m"
"#,
        )
        .unwrap();
        assert_eq!(c.gauntlet.step[0].timeout, Duration::from_mins(15));
        assert_eq!(c.gauntlet.step[1].coverage, Some(Coverage::LlvmCov));
        assert_eq!(c.viewer.command.as_deref(), Some(&["glow".to_owned()][..]));
        assert_eq!(c.hook.readonly.mutating.len(), 4);
        assert_eq!(c.hook.readonly.allow, ["make check"]);
        assert_eq!(c.backend.tracker, Tracker::Github);
        let old: Config = toml::from_str("[backend]\nci = \"bitbucket\"\n").unwrap();
        assert_eq!(old.backend.host, Host::Bitbucket, "ci is still read");
        assert_eq!(c.thresholds.ci_wait, Duration::from_mins(45));
        assert_eq!(Thresholds::default().ci_wait, Duration::from_hours(2));
    }

    #[test]
    fn ut_durations() {
        assert_eq!(parse_duration("90s"), Some(Duration::from_secs(90)));
        assert_eq!(parse_duration("2h"), Some(Duration::from_hours(2)));
        assert_eq!(parse_duration("15"), None);
        assert_eq!(parse_duration(""), None);
        assert_eq!(parse_duration("5é"), None);
        assert_eq!(parse_duration("é"), None);
        assert_eq!(parse_duration("18446744073709551615h"), None);
    }

    #[test]
    fn ut_unknown_keys_are_refused() {
        assert!(toml::from_str::<Config>("main = \"x\"\n").is_err());
        assert!(toml::from_str::<Config>("[backend]\ntracker = \"gitlab\"\n").is_err());
        assert!(
            toml::from_str::<Config>(
                "[[gauntlet.step]]\nname = \"a\"\ncmd = []\ntimeout = \"soon\"\n"
            )
            .is_err()
        );
    }

    /// GA-R-250 — `[design] models` defaults to two models and lists two or
    /// three different ones.
    #[test]
    fn ut_design_models_must_be_two_or_three_different() {
        let parse =
            |models: &str| toml::from_str::<Config>(&format!("[design]\nmodels = {models}\n"));
        assert_eq!(Config::default().design.models, ["opus", "fable"]);
        let empty: Config = toml::from_str("[design]\n").unwrap();
        assert_eq!(empty.design.models, ["opus", "fable"]);
        assert_eq!(parse(r#"["a", "b"]"#).unwrap().design.models, ["a", "b"]);
        assert_eq!(
            parse(r#"["a", "b", "c"]"#).unwrap().design.models,
            ["a", "b", "c"]
        );
        for bad in [
            "[]",
            r#"["a"]"#,
            r#"["a", "b", "c", "d"]"#,
            r#"["a", "b", "a"]"#,
        ] {
            let err = parse(bad).expect_err(bad).to_string();
            assert!(
                err.contains("[design] models must list two or three different models"),
                "{bad}: {err}"
            );
        }
    }
}
