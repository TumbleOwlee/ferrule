//! The orchestration commands driving one run through its gates against a
//! real repository with a bare origin and a fake `gh`.

mod golden;

use std::path::{Path, PathBuf};
use std::process::Command;

use golden::{FakeGh, GH_FIELDS, Run, fixtures, gh_json, seed_card, seed_log, seed_set};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A clone of a bare origin holding main with one spec file, a passing
/// gauntlet and a fake `gh`.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    gh: FakeGh,
}

const PLAN: &str = "# demo — plan (rev 1)

## Shared
| Stage | Title | Files | Blocked by |
|---|---|---|---|
| s0 | Land spec | docs/specs/modbus/requirements.md | — |
| s1 | Add backoff | src/client.rs | s0 |
| s2 | Show status | src/tab.rs, src/view.rs | s1 |

## Stage s0: Land spec
";

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin.git");
        let root = dir.path().join("r");
        git(
            dir.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                origin.to_str().unwrap(),
            ],
        );
        git(
            dir.path(),
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                root.to_str().unwrap(),
            ],
        );
        git(&root, &["checkout", "-q", "-b", "main"]);
        let specs = root.join("docs/specs/modbus");
        std::fs::create_dir_all(&specs).unwrap();
        std::fs::write(
            specs.join("requirements.md"),
            "**MB-R-001** — The client connects.\n",
        )
        .unwrap();
        std::fs::write(root.join(".gitignore"), "/.ferrule/\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "base"]);
        git(&root, &["push", "-q", "-u", "origin", "main"]);
        std::fs::create_dir_all(root.join(".ferrule")).unwrap();
        std::fs::write(
            root.join(".ferrule/ferrule.toml"),
            "[[gauntlet.step]]\nname = \"check\"\ncmd = [\"true\"]\nat = [\"push\"]\n",
        )
        .unwrap();
        Project {
            _dir: dir,
            root,
            gh: FakeGh::new(),
        }
    }

    fn ferrule(&self, args: &[&str]) -> Run {
        self.gh
            .on(Run::new(args))
            .env("CLAUDE_PROJECT_DIR", &self.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .cwd(&self.root)
    }

    /// `ferrule` run inside the run's worktree, with a git identity.
    fn in_wt(&self, args: &[&str]) -> String {
        self.gh
            .on(Run::new(args))
            .env("CLAUDE_PROJECT_DIR", &self.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .cwd(self.worktree())
            .text()
    }

    /// `ferrule` run with the clock at `now`.
    fn at(&self, now: &str, args: &[&str]) -> String {
        self.ferrule(args).env("FERRULE_NOW", now).text()
    }

    fn ok(&self, args: &[&str]) -> String {
        let got = self.ferrule(args).text();
        assert!(got.ends_with("exit=0"), "{args:?}: {got}");
        got.trim_end_matches("exit=0").trim_end().to_owned()
    }

    fn run_dir(&self) -> PathBuf {
        self.root.join(".ferrule/runs/demo")
    }

    fn worktree(&self) -> PathBuf {
        self.root.join(".ferrule/worktrees/demo")
    }

    fn field(&self, card: &str, key: &str) -> String {
        self.ok(&["board", "field", card, key])
    }

    /// The demo run's artifacts, the plan with its stage table.
    fn artifacts(&self) {
        let src = fixtures().join("board/artifacts/demo");
        for e in std::fs::read_dir(src).unwrap() {
            let e = e.unwrap();
            let name = e.file_name();
            if name != "request.md" {
                std::fs::copy(e.path(), self.run_dir().join(name)).unwrap();
            }
        }
        std::fs::write(self.run_dir().join("plan.md"), PLAN).unwrap();
    }

    /// The bare origin's path.
    fn origin(&self) -> PathBuf {
        self.root.parent().unwrap().join("origin.git")
    }

    /// A sibling clone of the origin on `branch`, brought up to date when it exists.
    fn sibling(&self, name: &str, branch: &str) -> PathBuf {
        let dir = self.root.parent().unwrap().join(name);
        if dir.is_dir() {
            git(&dir, &["pull", "-q", "--ff-only", "origin", branch]);
            return dir;
        }
        git(
            self.root.parent().unwrap(),
            &[
                "clone",
                "-q",
                "-b",
                branch,
                self.origin().to_str().unwrap(),
                name,
            ],
        );
        dir
    }

    /// Commits on `branch` from a sibling clone and pushes it to the
    /// origin with raw git: the short sha pushed.
    fn diverge_branch(&self, branch: &str) -> String {
        let dir = self.sibling("other", branch);
        std::fs::write(dir.join("other.txt"), "other\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "other"]);
        git(&dir, &["push", "-q", "origin", branch]);
        git(&dir, &["rev-parse", "--short", "HEAD"])
    }

    /// [`Project::diverge_branch`] on the run's branch.
    fn diverge(&self) -> String {
        self.diverge_branch("feat/demo")
    }

    /// The origin's short head of `branch`.
    fn origin_head(&self, branch: &str) -> String {
        git(&self.origin(), &["rev-parse", "--short", branch])
    }

    /// Commits a change in the worktree as stage `sid` and logs it.
    fn land(&self, sid: &str, file: &str) -> String {
        let card = format!("demo.{sid}");
        self.ok(&["board", "move", &card, "inprogress"]);
        let path = self.worktree().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("{sid}\n")).unwrap();
        git(&self.worktree(), &["add", "."]);
        git(&self.worktree(), &["commit", "-qm", sid]);
        let sha = git(&self.worktree(), &["rev-parse", "--short", "HEAD"]);
        self.ok(&["board", "move", &card, "inreview"]);
        seed_log(
            &self.root,
            "2026-10-05T09:00",
            &card,
            &[&format!("commit={sha}")],
        );
        // What `stage tier` logs: without it the stage does not move to done.
        let tier = ["tier=own", "review=none"];
        seed_log(&self.root, "2026-10-05T09:00", &card, &tier);
        sha
    }
}

fn threads(path: &str) -> String {
    format!(
        r#"{{"data":{{"repository":{{"pullRequest":{{"state":"OPEN","isDraft":true,"reviewThreads":{{"nodes":[{{"id":"T1","isResolved":false,"path":"{path}","line":3,"originalLine":3,"comments":{{"nodes":[{{"databaseId":11,"author":{{"login":"al"}},"createdAt":"t","body":"why?"}}]}}}}]}}}}}}}}}}"#
    )
}

const NO_THREADS: &str = r#"{"data":{"repository":{"pullRequest":{"state":"OPEN","isDraft":true,"reviewThreads":{"nodes":[]}}}}}"#;

const THREADS_QUERY: &str = "query=query($owner: String!, $repo: String!, $pr: Int!, $after: String) {\n  repository(owner: $owner, name: $repo) {";

fn graphql(pr: &str) -> Vec<String> {
    [
        "api",
        "graphql",
        "-F",
        "owner={owner}",
        "-F",
        "repo={repo}",
        "-F",
        &format!("pr={pr}"),
        "-f",
        THREADS_QUERY,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `gh issue list` looking for an open issue titled `title`.
fn find(title: &str) -> Vec<String> {
    [
        "issue",
        "list",
        "--state",
        "open",
        "--author",
        "@me",
        "--limit",
        "100",
        "--search",
        &format!("\"{title}\" in:title"),
        "--json",
        "number,title",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `gh issue view <n>` of an open issue without comments.
fn no_comments(gh: &FakeGh, n: &str) {
    gh.serve(
        &["issue", "view", n, "--json", GH_FIELDS],
        &gh_json(&format!(
            "#{n} An issue [OPEN]\nhttps://github.com/o/r/issues/{n}\nby someone\n\nbody\n"
        )),
    );
}

/// The area the demo run's brief names, `area:modbus`, is on issue `n`.
fn serve_links(gh: &FakeGh, n: &str) {
    serve_graph(gh, n, &["area:modbus"], None, &[]);
}

/// What the host answers for issue `n` to the node-id and the links
/// queries, which share one fixture key: its `labels`, its `parent` and
/// the issues it `relates` to.
fn serve_graph(gh: &FakeGh, n: &str, labels: &[&str], parent: Option<u64>, relates: &[u64]) {
    let number = format!("number={n}");
    let labels: Vec<String> = labels
        .iter()
        .map(|l| format!(r#"{{"name":"{l}"}}"#))
        .collect();
    let node = |b: &u64| {
        format!(
            r#"{{"number":{b},"url":"https://github.com/o/r/issues/{b}","repository":{{"nameWithOwner":"o/r"}}}}"#
        )
    };
    let parent = parent.map_or_else(|| "null".to_owned(), |p| node(&p));
    let relates: Vec<String> = relates.iter().map(node).collect();
    gh.serve(
        &[
            "api",
            "graphql",
            "-F",
            "owner={owner}",
            "-F",
            "repo={repo}",
            "-F",
            &number,
            "-f",
            "query=query($owner: String!, $repo: String!, $number: Int!) { repository(owner: $owner, name: $repo) { nameWithOwner issue(number: $number) {",
        ],
        &format!(
            r#"{{"data":{{"repository":{{"nameWithOwner":"o/r","issue":{{"id":"I{n}","state":"OPEN","milestone":null,"labels":{{"nodes":[{}]}},"parent":{parent},"blockedBy":{{"nodes":[]}},"issueDependenciesSummary":{{"blockedBy":0}},"relatesTo":{{"nodes":[{}]}}}}}}}}}}"#,
            labels.join(","),
            relates.join(",")
        ),
    );
}

/// The reads the host answers for an adopted issue `n` that differs from
/// the run's text and already carries its label.
fn adopted_issue(gh: &FakeGh, n: &str) {
    no_comments(gh, n);
    serve_links(gh, n);
}

/// `gh issue edit` giving adopted issue `n` the run's title and body.
fn edit_issue(n: &str, title: &str) -> Vec<String> {
    ["issue", "edit", n, "--title", title, "--body-file", "-"]
        .map(str::to_owned)
        .to_vec()
}

/// `gh pr list` looking for the open PR of `branch`.
fn pr_list(branch: &str) -> Vec<String> {
    [
        "pr",
        "list",
        "--head",
        branch,
        "--state",
        "open",
        "--json",
        "number,isCrossRepository",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn serve(gh: &FakeGh, args: &[String], text: &str) {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    gh.serve(&args, text);
}

/// Gates approved out of order are refused and write nothing.
fn out_of_order(p: &Project) {
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate4"]).text(),
        "approve=refused reason=order missing=gate2 \
         hint=approve gate2 first: ferrule gate approve demo gate2\nexit=1"
    );
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate2", "--issue", "new"])
            .text(),
        "approve=refused reason=order missing=arch \
         hint=approve arch first: ferrule gate approve demo arch\nexit=1"
    );
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "epic"]).text(),
        "approve=refused reason=order missing=gate1 \
         hint=approve gate1 first: ferrule gate approve demo gate1 --epic\nexit=1"
    );
    assert!(!p.ok(&["board", "show", "demo"]).contains("gate"));
}

/// Init, the brief and the architecture approved, then gate 2.
fn through_gate2(p: &Project) {
    let gh = &p.gh;
    gh.serve(
        &["issue", "view", "7", "--json", GH_FIELDS],
        &gh_json(&std::fs::read_to_string(fixtures().join("issue/plain.txt")).unwrap()),
    );

    serve_graph(gh, "7", &[], None, &[]);
    assert_eq!(
        p.ok(&["run", "init", "demo", "--issue", "7"]),
        "init=done slug=demo"
    );
    let request = std::fs::read_to_string(p.run_dir().join("request.md")).unwrap();
    assert!(
        request.starts_with("As a user I want my client to reconnect."),
        "{request}"
    );
    assert!(
        !p.run_dir().join("issue-spec.md").exists(),
        "a plain issue carries no brief"
    );
    assert!(
        p.ferrule(&["run", "init", "demo"])
            .text()
            .starts_with("init=refused reason=exists hint=")
    );
    p.artifacts();

    out_of_order(p);

    p.ok(&["prompt", "render", "demo", "gate1"]);
    let gate1 = p.ok(&["gate", "approve", "demo", "gate1"]);
    assert!(
        gate1.starts_with("approve=done gate=gate1 spec-rev=5"),
        "{gate1}"
    );
    assert_eq!(p.field("demo", "gate1"), "2026-10-05");
    // Approved again a day later: the date stands.
    let again = p.at("2026-10-06T09:00", &["gate", "approve", "demo", "gate1"]);
    assert!(
        again.starts_with("approve=done gate=gate1 action=recorded"),
        "{again}"
    );
    assert_eq!(p.field("demo", "gate1"), "2026-10-05");
    p.ok(&["gate", "approve", "demo", "arch"]);
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate1", "--epic"])
            .text(),
        "approve=refused reason=epic hint=the run is past gate 1 (arch or gate2 \
         recorded, or stage cards exist); an epic is chosen at gate 1 only; see \
         `ferrule run status demo`\nexit=1"
    );

    serve(gh, &find("Reconnect dropped Modbus clients"), "[]");
    gh.serve(
        &[
            "issue",
            "create",
            "--title",
            "Reconnect dropped Modbus clients",
            "--body-file",
            "-",
            "--label",
            "area:modbus",
        ],
        "https://github.com/o/r/issues/12\n",
    );
    serve_labels(gh, &["area:modbus"]);
    serve_links(gh, "12");
    let gate2 = p.ok(&["gate", "approve", "demo", "gate2", "--issue", "new"]);
    assert!(
        gate2.starts_with(
            "approve=done gate=gate2 issue=12 worktree=.ferrule/worktrees/demo stages=3"
        ),
        "{gate2}"
    );
    assert_eq!(p.field("demo", "issue"), "12");
    assert_eq!(p.field("demo", "branch"), "feat/demo");
    assert_eq!(p.field("demo", "state"), "inprogress");
    assert_eq!(p.field("demo.s1", "blocked-by"), "[demo.s0]");
    assert_eq!(p.field("demo.s2", "files"), "[src/tab.rs, src/view.rs]");
    assert_eq!(p.field("demo.s1", "stop"), "yes");
    assert_eq!(p.field("demo.s2", "stop"), "no");
    assert!(p.worktree().join("docs").is_dir());
    assert!(
        gh.log()
            .contains("issue create --title Reconnect dropped Modbus clients --body-file -")
    );

    gate2_again(p);
}

/// Gate 2 approved again: what is missing is redone, nothing twice; the
/// recorded branch and the started run hold.
fn gate2_again(p: &Project) {
    let gh = &p.gh;
    // The worktree directory lost: approving again recreates it on the
    // existing branch and files nothing twice.
    std::fs::remove_dir_all(p.worktree()).unwrap();
    let again = p.ok(&["gate", "approve", "demo", "gate2"]);
    assert!(
        again.starts_with(
            "approve=done gate=gate2 issue=12 worktree=.ferrule/worktrees/demo stages=3"
        ),
        "{again}"
    );
    assert!(again.contains(" action=recorded"), "{again}");
    assert!(p.worktree().join("docs").is_dir());
    assert_eq!(p.field("demo", "issue"), "12");
    assert_eq!(gh.log().matches("issue create").count(), 1);

    // The recorded branch: the same --branch is fine, another one refused.
    let same = p.at(
        "2026-10-06T09:00",
        &["gate", "approve", "demo", "gate2", "--branch", "feat/demo"],
    );
    assert!(same.contains(" action=recorded"), "{same}");
    assert_eq!(p.field("demo", "gate2"), "2026-10-05");
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate2", "--branch", "fix/demo"])
            .text(),
        "approve=refused reason=branch branch=feat/demo hint=the run's branch is \
         feat/demo; drop --branch or pass --branch feat/demo\nexit=1"
    );
    assert_eq!(p.field("demo", "branch"), "feat/demo");

    // Started: gate 1 and the epic are behind the run.
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate1", "--epic"])
            .text(),
        "approve=refused reason=state state=inprogress hint=gate1 is approved only \
         while the run card is open; see `ferrule run status demo`\nexit=1"
    );
    assert_eq!(p.field("demo", "kind"), "");
}

/// s0 lands: the first push opens the draft PR, a move re-renders it, a
/// review thread sends s0 back.
fn first_stage(p: &Project) {
    let gh = &p.gh;
    let sha0 = p.land("s0", "docs/specs/modbus/requirements.md");
    gh.serve(
        &[
            "pr",
            "create",
            "--draft",
            "--head",
            "feat/demo",
            "--base",
            "main",
            "--title",
            "Reconnect dropped Modbus clients",
            "--body-file",
            "-",
        ],
        "https://github.com/o/r/pull/34\n",
    );
    serve(gh, &pr_list("feat/demo"), "[]");
    let pushed = p.ok(&["pr", "push", "demo"]);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
    assert!(
        pushed.ends_with(" checks=fast pr-body=opened pr=34"),
        "{pushed}"
    );
    assert_eq!(p.field("demo", "pr"), "34");
    assert_eq!(
        git(&p.root, &["rev-parse", "--short", "origin/feat/demo"]),
        sha0
    );
    assert!(p.field("demo", "log:pushed").starts_with(&sha0));

    gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":true,"body":"stale"}"#,
    );
    gh.serve(&["pr", "edit", "34", "--body-file", "-"], "");
    assert_eq!(
        p.ok(&["board", "move", "demo.s0", "done"]),
        "pr-body=pushed"
    );
    assert!(
        gh.log().contains("pr edit 34 --body-file -"),
        "{}",
        gh.log()
    );

    serve(
        gh,
        &graphql("34"),
        &threads("docs/specs/modbus/requirements.md"),
    );
    assert_eq!(
        p.ok(&["pr", "feedback", "route", "demo"]),
        "pr=34 threads=1 stages=s0\npr-body=pushed"
    );
    assert_eq!(p.field("demo.s0", "state"), "inprogress");
    assert!(p.run_dir().join("pr-feedback.md").is_file());
}

/// A PR without checks is refused, not logged as a red `ci=1`.
fn no_checks_refused(p: &Project) {
    let gh = &p.gh;
    gh.serve_exit(
        &["pr", "checks", "34", "--watch"],
        "no checks reported on the 'feat/demo' branch\n",
        1,
    );
    assert_eq!(
        p.ferrule(&["ci", "wait", "demo"]).text(),
        "ci=refused reason=no-checks hint=the PR reports no checks yet; \
         rerun `ferrule ci wait demo` once CI has started\nexit=1"
    );
    assert!(!p.ok(&["board", "show", "demo"]).contains("ci=none"));
    // A call that read no checks (auth, a missing PR) is no red result.
    gh.serve_exit(&["pr", "checks", "34", "--watch"], "", 4);
    let failed = p.ferrule(&["ci", "wait", "demo"]).text();
    assert!(!failed.starts_with("ci=4"), "{failed}");
    assert!(!failed.ends_with("exit=0"), "{failed}");
    assert!(!p.ok(&["board", "show", "demo"]).contains("ci=4"));
}

/// Gate 4 published, then CI red and green.
fn publish_and_ci(p: &Project) {
    let gh = &p.gh;
    p.ok(&["board", "move", "demo.s0", "inreview"]);
    p.ok(&["board", "move", "demo.s0", "done"]);
    serve(gh, &graphql("34"), NO_THREADS);
    gh.serve(&["pr", "ready", "34"], "");
    gh.serve(
        &[
            "pr",
            "edit",
            "34",
            "--body-file",
            "-",
            "--title",
            "Reconnect dropped Modbus clients",
        ],
        "",
    );
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=gate4 \
         hint=approve gate4 first: ferrule gate approve <slug> gate4\nexit=1"
    );
    assert!(!gh.log().contains("pr ready"), "{}", gh.log());
    let gate4 = p.ok(&["gate", "approve", "demo", "gate4"]);
    assert!(gate4.starts_with("approve=done gate=gate4"), "{gate4}");
    assert_eq!(p.field("demo", "gate4"), "2026-10-05");
    // The tracker fails on the follow-up: the PR is ready, the follow-up
    // is not filed.
    let failed = p.ferrule(&["pr", "publish", "demo"]).text();
    assert!(failed.ends_with("exit=1"), "{failed}");
    assert_eq!(gh.log().matches("pr ready 34").count(), 1);
    // Rerun: the ready PR is left alone, pr=ready is logged once, the
    // follow-up is filed; a third run files nothing again.
    gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":false,"body":"full"}"#,
    );
    serve(
        gh,
        &find("Share the backoff helper with the RTU client"),
        r#"[{"number":40,"title":"Share the backoff helper with the RTU client"}]"#,
    );
    serve(
        gh,
        &edit_issue("40", "Share the backoff helper with the RTU client"),
        "",
    );
    adopted_issue(gh, "40");
    serve_links(gh, "12");
    serve_mutation(gh, RELATES, 40, 12);
    for _ in 0..2 {
        let published = p.ok(&["pr", "publish", "demo"]);
        assert_eq!(published, "publish=done pr=34 follow-ups=#40");
    }
    let log = gh.log();
    assert_eq!(
        log.matches("pr edit 34 --body-file - --title Reconnect dropped Modbus clients")
            .count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("pr ready 34").count(), 1, "{log}");
    assert_eq!(
        log.matches("--search \"Share the backoff helper").count(),
        2,
        "{log}"
    );
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches("pr=ready").count(), 1, "{shown}");
    assert_eq!(shown.matches("follow-ups=[40]").count(), 1, "{shown}");
    assert!(shown.contains("posted=follow-up issue=40 k=1"), "{shown}");

    gh.serve_exit(
        &["pr", "checks", "34", "--watch"],
        "test\tfail\t1m\thttps://x\ntest\tfail\t2m\thttps://x\n",
        1,
    );
    gh.serve(
        &[
            "api",
            "repos/{owner}/{repo}/commits/feat/demo",
            "--jq",
            ".sha",
        ],
        "feedbee\n",
    );
    let red = p.ok(&["ci", "wait", "demo"]);
    assert!(red.starts_with("ci=1 failed=test\n"), "{red}");
    no_checks_refused(p);
    gh.serve(
        &["pr", "checks", "34", "--watch"],
        "test\tpass\t1m\thttps://x\n",
    );
    std::fs::remove_file(gh.dir.path().join("fx").join("pr_checks_34_--watch.exit")).unwrap();
    let green = p.ok(&["ci", "wait", "demo"]);
    assert!(green.starts_with("ci=0\n"), "{green}");
    assert!(green.contains("ferrule run cleanup demo"), "{green}");
}

/// GA-R-001 — the stage gate approves while the run card is `inprogress` or
/// `inreview`.
#[test]
fn it_stage_gate_approves_during_implementation_and_review() {
    let p = Project::new();
    through_gate2(&p);
    first_stage(&p);
    p.ok(&["board", "move", "demo.s0", "inreview"]);
    p.ok(&["board", "move", "demo.s0", "done"]);
    std::fs::write(
        p.run_dir().join("review.verdict.md"),
        "# demo — review verdict (stage s1, pass 1)\n\nVerdict: clean\n",
    )
    .unwrap();
    std::fs::write(
        p.run_dir().join("plan.summary.md"),
        "# demo — plan summary (rev 1)\n\nDecide: 3 stages, s0 → s1 → s2.\n\n\
         | Stage | What | Pins | Files | Stop |\n|---|---|---|---|---|\n\
         | s0 | Land spec | all 4 entries | 2 (docs/specs/modbus) | — |\n\
         | s1 | Retry with backoff | MB-R-161 (1) | 1 (src/client.rs) | — |\n\
         | s2 | Render reconnecting | MB-R-042 (1) | 1 (src/tab.rs) | — |\n\n\
         Verification beyond unit tests:\n- none\n\n\
         Out of scope, raise separately:\n- none\n\nOpen: none\n",
    )
    .unwrap();
    seed_set(&p.root, "demo.s2", &["stop=yes"]);

    // s1, the run card in progress.
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    std::fs::create_dir_all(p.worktree().join("src")).unwrap();
    std::fs::write(p.worktree().join("src/client.rs"), "s1\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    let stop = p.ferrule(&["stage", "stop", "demo", "s1"]).text();
    assert!(stop.starts_with("stop=5 reason=plan-marked"), "{stop}");
    p.ok(&[
        "prompt",
        "render",
        "demo",
        "stage",
        "--stage",
        "s1",
        "--reason",
        "plan-marked",
    ]);
    let approved = p.ferrule(&["gate", "approve", "demo", "stage"]).text();
    assert!(
        approved.starts_with("approve=done gate=stage"),
        "{approved}"
    );
    let done = p.in_wt(&["stage", "commit", "demo.s1", "-m", "Add backoff"]);
    assert!(done.starts_with("commit=done sha="), "{done}");
    p.ok(&["pr", "push", "demo"]);
    let tier = ["tier=own", "review=none"];
    seed_log(&p.root, "2026-10-05T09:00", "demo.s1", &tier);
    p.ok(&["board", "move", "demo.s1", "done"]);

    // s2, the run card in review.
    p.ok(&["board", "move", "demo", "inreview"]);
    p.ok(&["board", "move", "demo.s2", "inprogress"]);
    std::fs::write(p.worktree().join("src/tab.rs"), "s2\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    p.ok(&["board", "move", "demo.s2", "inreview"]);
    let stop = p.ferrule(&["stage", "stop", "demo", "s2"]).text();
    assert!(stop.starts_with("stop=5 reason=plan-marked"), "{stop}");
    p.ok(&[
        "prompt",
        "render",
        "demo",
        "stage",
        "--stage",
        "s2",
        "--reason",
        "plan-marked",
    ]);
    let approved = p.ferrule(&["gate", "approve", "demo", "stage"]).text();
    assert!(
        approved.starts_with("approve=done gate=stage"),
        "{approved}"
    );
    assert_eq!(p.field("demo", "state"), "inreview");
    let done = p.in_wt(&["stage", "commit", "demo.s2", "-m", "Show status"]);
    assert!(done.starts_with("commit=done sha="), "{done}");
    let pushed = p.ferrule(&["pr", "push", "demo"]).text();
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
    seed_log(&p.root, "2026-10-05T09:00", "demo.s2", &tier);
    p.ok(&["board", "move", "demo.s2", "done"]);
    let g4 = p.ferrule(&["gate", "approve", "demo", "gate4"]).text();
    assert!(g4.starts_with("approve=done gate=gate4"), "{g4}");
    assert_eq!(p.field("demo", "gate4"), "2026-10-05");
}

/// GA-R-002 — the stage gate refuses any other run card state.
#[test]
fn it_stage_gate_refuses_other_parent_states() {
    for state in ["open", "done"] {
        let p = Project::new();
        seed_card(&p.root, "demo", state, &["gate2=2026-10-05"]);
        assert_eq!(
            p.ferrule(&["gate", "approve", "demo", "stage"]).text(),
            format!(
                "approve=refused reason=state state={state} hint=stage is approved only while the run card is inprogress or inreview; see `ferrule run status demo`\nexit=1"
            )
        );
    }
}

#[test]
fn it_one_run_from_init_to_ci() {
    let p = Project::new();
    through_gate2(&p);
    first_stage(&p);
    publish_and_ci(&p);
}

/// The full PR body of the demo run, as `ferrule pr body demo full` renders
/// it without its title line.
fn full_body(p: &Project) -> String {
    let out = p.ok(&["pr", "body", "demo", "full"]);
    let lines = out.lines().skip(1).skip_while(|l| l.is_empty());
    lines.collect::<Vec<_>>().join("\n")
}

/// GW-R-093, GW-E-026 — after publish a body sync writes the full body, on a
/// card move, a push and a feedback route, passing no title.
#[test]
fn it_body_sync_after_publish_keeps_the_full_body() {
    let p = Project::new();
    through_gate2(&p);
    first_stage(&p);
    publish_and_ci(&p);
    let gh = &p.gh;
    let same = |p: &Project| {
        let full = full_body(p);
        assert_eq!(gh.body().trim_end(), full.trim_end());
        assert!(!gh.body().starts_with("Draft"), "{}", gh.body());
    };

    assert_eq!(
        p.ok(&["board", "move", "demo.s1", "inprogress"]),
        "pr-body=pushed"
    );
    same(&p);

    let path = p.worktree().join("src/client.rs");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "s1\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    git(&p.worktree(), &["commit", "-qm", "s1"]);
    let sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s1",
        &[&format!("commit={sha}")],
    );
    let pushed = p.ok(&["pr", "push", "demo"]);
    assert!(pushed.ends_with("pr-body=pushed"), "{pushed}");
    let log = gh.log();
    let last = log
        .lines()
        .rev()
        .find(|l| l.starts_with("pr edit 34"))
        .unwrap();
    assert_eq!(last, "pr edit 34 --body-file -", "{log}");
    same(&p);

    serve(
        gh,
        &graphql("34"),
        &threads("docs/specs/modbus/requirements.md"),
    );
    assert_eq!(
        p.ok(&["pr", "feedback", "route", "demo"]),
        "pr=34 threads=1 stages=s0\npr-body=pushed"
    );
    assert_eq!(p.field("demo.s0", "state"), "inprogress");
    same(&p);
}

/// Takes the merge risk section out of the run's `pr.md`.
fn drop_merge_risk(p: &Project) {
    let pr = p.run_dir().join("pr.md");
    let text = std::fs::read_to_string(&pr).unwrap();
    let kept = text.split("## Merge risk").next().unwrap();
    std::fs::write(&pr, kept).unwrap();
}

const NO_MERGE_RISK: &str = "pr-body=refused reason=no-merge-risk hint=add a `## Merge risk` \
     section to pr.md: how to roll the change back and what it could break; \
     the PR keeps its previous body";

/// GW-R-168 — publish refuses a `pr.md` without a merge risk before it marks
/// the PR ready.
#[test]
fn it_publish_refuses_a_pr_without_merge_risk() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(
        &p.root,
        "demo",
        &["pr=34", "branch=feat/demo", "gate4=2026-10-05"],
    );
    git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/demo",
            p.worktree().to_str().unwrap(),
        ],
    );
    serve(&p.gh, &graphql("34"), NO_THREADS);
    drop_merge_risk(&p);
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=no-merge-risk hint=add a `## Merge risk` section \
         to pr.md: how to roll the change back and what it could break\nexit=3"
    );
    assert!(!p.gh.log().contains("pr ready"), "{}", p.gh.log());
}

/// GW-E-066 — a card move, a push and a feedback route succeed without a
/// merge risk, and the PR keeps its body.
#[test]
fn it_body_syncs_keep_the_old_body_without_merge_risk() {
    let p = Project::new();
    through_gate2(&p);
    first_stage(&p);
    publish_and_ci(&p);
    let gh = &p.gh;
    let before = gh.body();
    drop_merge_risk(&p);

    assert_eq!(
        p.ok(&["board", "move", "demo.s1", "inprogress"]),
        NO_MERGE_RISK
    );
    assert_eq!(gh.body(), before);

    let path = p.worktree().join("src/client.rs");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "s1\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    git(&p.worktree(), &["commit", "-qm", "s1"]);
    let sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s1",
        &[&format!("commit={sha}")],
    );
    let pushed = p.ok(&["pr", "push", "demo"]);
    assert!(pushed.ends_with(NO_MERGE_RISK), "{pushed}");
    assert_eq!(gh.body(), before);

    serve(
        gh,
        &graphql("34"),
        &threads("docs/specs/modbus/requirements.md"),
    );
    assert_eq!(
        p.ok(&["pr", "feedback", "route", "demo"]),
        format!("pr=34 threads=1 stages=s0\n{NO_MERGE_RISK}")
    );
    assert_eq!(gh.body(), before);
}

/// A published run with a replan started and its new plan written.
fn published_replan() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    let sha0 = p.land("s0", "docs/specs/modbus/requirements.md");
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["gauntlet=pass", "cov=80%", &format!("sha={sha0}")],
    );
    p.ok(&["board", "move", "demo.s0", "done"]);
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&["gate", "approve", "demo", "gate4"]);
    seed_set(&p.root, "demo", &["pr=34", "branch=feat/demo"]);
    seed_log(&p.root, "2026-10-05T09:00", "demo", &["pr=ready"]);
    p.gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":false,"body":"stale"}"#,
    );
    p.gh.serve(&["pr", "edit", "34", "--body-file", "-"], "");
    p.ok(&["stage", "replan", "demo", "start"]);
    std::fs::write(
        p.run_dir().join("plan.md"),
        PLAN.replace("| s1 | Add backoff | src/client.rs | s0 |\n| s2 | Show status | src/tab.rs, src/view.rs | s1 |", "| s1 | Retry loop | src/retry.rs | s0 |"),
    )
    .unwrap();
    p
}

/// GW-E-026 — a replan approved after publish keeps the full body.
#[test]
fn it_replan_after_publish_keeps_the_full_body() {
    let p = published_replan();
    let approved = p.ok(&["stage", "replan", "demo", "approve", "--stops", "s1"]);
    assert!(approved.contains("pr-body=pushed"), "{approved}");
    assert!(!p.gh.body().starts_with("Draft"), "{}", p.gh.body());
    assert_eq!(p.gh.body().trim_end(), full_body(&p).trim_end());
}

/// GW-E-066 — a replan approval succeeds without a merge risk, and the PR
/// keeps its body.
#[test]
fn it_replan_keeps_the_old_body_without_merge_risk() {
    let p = published_replan();
    drop_merge_risk(&p);
    let approved = p.ok(&["stage", "replan", "demo", "approve", "--stops", "s1"]);
    assert!(approved.contains(NO_MERGE_RISK), "{approved}");
    assert!(!p.gh.log().contains("pr edit 34"), "{}", p.gh.log());
}

/// GW-R-080 — a publish is refused before gate 4, with open threads and with
/// unknown collisions, and for a PR text that names a stage.
#[test]
fn it_publish_refuses_threads_and_stage_refs() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(&p.root, "demo", &["pr=34", "branch=feat/demo"]);
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=gate4 \
         hint=approve gate4 first: ferrule gate approve <slug> gate4\nexit=1"
    );
    seed_set(&p.root, "demo", &["gate4=2026-10-05"]);
    serve(&p.gh, &graphql("34"), &threads("src/x.rs"));
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=threads threads=1 \
         hint=resolve the open threads: ferrule guide show feedback\nexit=1"
    );
    // An unresolved thread on the second page still blocks the publish.
    serve(
        &p.gh,
        &graphql("34"),
        r#"{"data":{"repository":{"pullRequest":{"state":"OPEN","isDraft":true,"reviewThreads":{"pageInfo":{"hasNextPage":true,"endCursor":"C1"},"nodes":[]}}}}}"#,
    );
    let mut second = graphql("34");
    second.splice(8..8, ["-f".to_owned(), "after=C1".to_owned()]);
    serve(&p.gh, &second, &threads("src/x.rs"));
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=threads threads=1 \
         hint=resolve the open threads: ferrule guide show feedback\nexit=1"
    );
    serve(&p.gh, &graphql("34"), NO_THREADS);
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=collisions-unknown hint=main could not be fetched \
         or shares no history with the branch; ask the user to fix the remote, \
         then publish again\nexit=1"
    );
    git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/demo",
            p.worktree().to_str().unwrap(),
        ],
    );
    serve(&p.gh, &graphql("34"), NO_THREADS);
    let pr = p.run_dir().join("pr.md");
    let text = std::fs::read_to_string(&pr)
        .unwrap()
        .replace("retry with backoff", "retry as in s2");
    std::fs::write(&pr, text).unwrap();
    assert_eq!(
        p.ferrule(&["pr", "publish", "demo"]).text(),
        "publish=refused reason=stage-ref stage-ref=s2 \
         hint=reword the source text so it names no stage or agent\nexit=3"
    );
}

/// GW-R-169 — a PR body and an issue body are refused for the name of every
/// agent file ferrule ships.
#[test]
fn it_pr_and_issue_bodies_refuse_every_installed_agent_name() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/install/claude/agents");
    let mut agents: Vec<String> = std::fs::read_dir(shipped)
        .unwrap()
        .map(|e| {
            let file = e.unwrap().file_name().into_string().unwrap();
            file.strip_suffix(".md").unwrap().to_owned()
        })
        .collect();
    agents.sort();
    for known in ["fe-checker", "fe-prober"] {
        assert!(agents.iter().any(|a| a == known), "{agents:?}");
    }
    for (file, command) in [
        ("pr.md", &["pr", "body", "demo", "full"][..]),
        ("issue.md", &["issue", "body", "demo"]),
    ] {
        let path = p.run_dir().join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        p.ok(command);
        for agent in &agents {
            std::fs::write(&path, format!("{text}\nAsk {agent} about it.\n")).unwrap();
            let got = p.ferrule(command).text();
            let want = format!("body=refused reason=stage-ref stage-ref={agent} ");
            assert!(got.starts_with(&want), "{file} {agent}: {got}");
            assert!(got.ends_with("\nexit=3"), "{got}");
        }
        std::fs::write(&path, text).unwrap();
    }
}

#[test]
fn it_push_refuses_an_unverified_head_and_main() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    seed_set(&p.root, "demo", &["branch=main"]);
    assert_eq!(
        p.ferrule(&["pr", "push", "demo"]).text(),
        "push=refused reason=main hint=push from a branch other than main\nexit=1"
    );
    seed_set(&p.root, "demo", &["branch=feat/demo"]);
    git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            p.worktree().to_str().unwrap(),
            "-b",
            "feat/demo",
        ],
    );
    std::fs::write(p.worktree().join("wip.txt"), "wip\n").unwrap();
    assert_eq!(
        p.ferrule(&["pr", "push", "demo"]).text(),
        "push=refused reason=dirty hint=commit the changes through `ferrule stage commit`, \
         then push again\nexit=1"
    );
    std::fs::remove_file(p.worktree().join("wip.txt")).unwrap();
    assert_eq!(
        p.ferrule(&["pr", "push", "demo"]).text(),
        "push=refused reason=sha mismatch=card-commit hint=push a stage's last commit= \
         on the run's branch: ferrule stage verify\nexit=1"
    );
}

#[test]
fn it_replan_swaps_the_uncommitted_stages() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    let gate2 = p.ok(&["gate", "approve", "demo", "gate2"]);
    assert!(gate2.contains("issue=12 "), "adopted: {gate2}");
    assert_eq!(p.field("demo", "gate1"), "2026-10-05", "pending: dated");
    let sha0 = p.land("s0", "docs/specs/modbus/requirements.md");
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["gauntlet=pass", "cov=80%", &format!("sha={sha0}")],
    );
    p.ok(&["board", "move", "demo.s0", "done"]);
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&[
        "board",
        "log",
        "demo.s1",
        "spec-delta",
        "MB-R-170",
        "added",
        "origin=impl",
        "--",
        "a new one",
    ]);

    p.ok(&["gate", "approve", "demo", "gate4"]);
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s1"
    );
    assert_eq!(
        p.field("demo", "gate4"),
        "",
        "approved anew after a re-plan"
    );
    assert!(p.run_dir().join("plan.prev.md").is_file());
    std::fs::write(
        p.run_dir().join("plan.md"),
        PLAN.replace("| s1 | Add backoff | src/client.rs | s0 |\n| s2 | Show status | src/tab.rs, src/view.rs | s1 |", "| s1 | Retry loop | src/retry.rs | s0 |"),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve", "--stops", "s1"]),
        "replan=approved from=s1 stages=1"
    );
    assert_eq!(p.field("demo.s1", "title"), "Retry loop");
    assert_eq!(p.field("demo.s1", "stop"), "yes");
    assert_eq!(
        p.ferrule(&["board", "show", "demo.s2"]).text(),
        "card-show=refused reason=card hint=check the slug with `ferrule board list`\nexit=1"
    );
    let parent = p.ok(&["board", "show", "demo"]);
    assert!(
        parent.contains("spec-delta MB-R-170 added origin=impl retired"),
        "{parent}"
    );
    assert!(parent.contains("replan=approved"), "{parent}");
}

#[test]
fn it_replan_keeps_a_stage_committed_past_an_uncommitted_one() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    seed_log(&p.root, "2026-10-05T09:00", "demo.s2", &["commit=abc1234"]);
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s0"
    );
    // Redefining the committed s2 is refused and changes nothing.
    std::fs::write(p.run_dir().join("plan.md"), PLAN).unwrap();
    assert_eq!(
        p.ferrule(&["stage", "replan", "demo", "approve"]).text(),
        "replan=refused reason=committed stage=s2 \
         hint=s2 is committed and stays; number the new plan's stages around it\nexit=1"
    );
    std::fs::write(
        p.run_dir().join("plan.md"),
        PLAN.replace("| s2 | Show status | src/tab.rs, src/view.rs | s1 |\n", ""),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s0 stages=2"
    );
    assert!(
        p.ok(&["board", "show", "demo.s2"])
            .contains("commit=abc1234")
    );
}

#[test]
fn it_replan_approve_is_refused_twice() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    let sha0 = p.land("s0", "docs/specs/modbus/requirements.md");
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["gauntlet=pass", "cov=80%", &format!("sha={sha0}")],
    );
    p.ok(&["board", "move", "demo.s0", "done"]);
    p.ok(&["stage", "replan", "demo", "start"]);
    p.ok(&["stage", "replan", "demo", "approve"]);
    let sha = p.land("s1", "src/client.rs");
    let refused = p.ferrule(&["stage", "replan", "demo", "approve"]).text();
    assert!(
        refused.starts_with("replan=refused reason=no-replan hint="),
        "{refused}"
    );
    assert_eq!(p.field("demo.s1", "state"), "inreview");
    let s1 = p.ok(&["board", "show", "demo.s1"]);
    assert!(s1.contains(&format!("commit={sha}")), "{s1}");
}

/// A pre-authorized notice leaves the started re-plan open for its approval.
#[test]
fn it_a_pre_authorized_replan_is_approved() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    let started = p.ok(&["stage", "replan", "demo", "start"]);
    assert!(started.contains("replan=started from=s1"), "{started}");
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["replan=pre-authorized"],
    );
    let approved = p.ok(&["stage", "replan", "demo", "approve"]);
    assert!(
        approved.contains("replan=approved from=s1 stages=2"),
        "{approved}"
    );
}

/// A project whose run `demo` has passed gate 2.
fn gate2_approved() -> Project {
    let p = before_gate2();
    p.ok(&["gate", "approve", "demo", "gate2"]);
    p
}

/// A project whose run `demo` waits for gate 2.
fn before_gate2() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p
}

/// Lands stage `sid` touching `file` and moves its card to done.
fn land_done(p: &Project, sid: &str, file: &str) {
    let sha = p.land(sid, file);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["gauntlet=pass", "cov=80%", &format!("sha={sha}")],
    );
    p.ok(&["board", "move", &format!("demo.{sid}"), "done"]);
}

/// `PLAN` without its stage rows.
fn plan_without_rows() -> String {
    PLAN.replace(
        "| s0 | Land spec | docs/specs/modbus/requirements.md | — |\n| s1 | Add backoff | src/client.rs | s0 |\n| s2 | Show status | src/tab.rs, src/view.rs | s1 |\n",
        "",
    )
}

/// `PLAN` with `rows` as its stage rows.
fn plan_of(rows: &[&str]) -> String {
    let mut head = "|---|---|---|---|\n".to_owned();
    for row in rows {
        head.push_str(row);
        head.push('\n');
    }
    plan_without_rows().replace("|---|---|---|---|\n", &head)
}

const ROW_S0: &str = "| s0 | Land spec | docs/specs/modbus/requirements.md | — |";

/// GA-R-291, GA-R-293 — gate 2 names the first stage out of order and writes
/// nothing.
#[test]
fn it_gate2_refuses_unordered_stage_numbers() {
    let p = before_gate2();
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s2 | Show status | src/tab.rs | s0 |",
            "| s1 | Add backoff | src/client.rs | s2 |",
        ]),
    )
    .unwrap();
    let before = p.ok(&["board", "show", "demo"]);
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate2"]).text(),
        "approve=refused reason=stage-order stage=s1 hint=s1 stands below s2 in plan.md's stage \
         table; renumber the stages without a commit so that each number is higher than the one \
         above\nexit=1"
    );
    assert_eq!(p.ok(&["board", "show", "demo"]), before);
    assert_eq!(
        p.ferrule(&["board", "show", "demo.s0"]).text(),
        NO_SUCH_CARD
    );
    assert!(!p.worktree().exists());
}

/// GA-R-292, GA-R-293, GA-R-296, GA-R-297 — a re-plan out of order changes no
/// card and stays open until its numbers rise.
#[test]
fn it_replan_refuses_unordered_stage_numbers_until_renumbered() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s1"
    );
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s3 | Add jitter | src/jitter.rs | s0 |",
            "| s1 | Add backoff | src/client.rs | s3 |",
            "| s2 | Show status | src/tab.rs | s1 |",
        ]),
    )
    .unwrap();
    let cards = ["demo", "demo.s1", "demo.s2"];
    let before = cards.map(|c| p.ok(&["board", "show", c]));
    assert_eq!(
        p.ferrule(&["stage", "replan", "demo", "approve"]).text(),
        "replan=refused reason=stage-order stage=s1 hint=s1 stands below s3 in plan.md's stage \
         table; sort the rows of committed stages by number, leave out those numbered s1 or higher \
         (their cards stay), and renumber the stages without a commit so that each number is higher \
         than the one above\nexit=1"
    );
    assert_eq!(cards.map(|c| p.ok(&["board", "show", c])), before);
    assert_eq!(
        p.ferrule(&["board", "show", "demo.s3"]).text(),
        NO_SUCH_CARD
    );

    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s1 | Add jitter | src/jitter.rs | s0 |",
            "| s2 | Add backoff | src/client.rs | s1 |",
            "| s3 | Show status | src/tab.rs | s2 |",
        ]),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s1 stages=3"
    );
    let out = p.ok(&["run", "reconcile", "demo", "--local"]);
    assert!(out.lines().last().unwrap().ends_with("next=s1"), "{out}");
    let out = p.ok(&["prompt", "render", "demo", "auto", "--stage", "s1"]);
    assert!(out.contains("next: s2 ("), "{out}");
}

/// GA-R-293, GA-R-296, GA-R-297 — a re-plan of stages committed out of number
/// order is approved once their rows are sorted and the higher ones left out.
#[test]
fn it_replan_of_stages_committed_out_of_order_is_approved() {
    let p = before_gate2();
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s1 | Add backoff | src/client.rs | s0 |",
            "| s2 | Show status | src/tab.rs | s0 |",
            "| s3 | Add jitter | src/jitter.rs | s0 |",
        ]),
    )
    .unwrap();
    p.ok(&["gate", "approve", "demo", "gate2"]);
    // The cards hold no table order, so this is a run approved out of order.
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s3 | Add jitter | src/jitter.rs | s0 |",
            "| s1 | Add backoff | src/client.rs | s0 |",
            "| s2 | Show status | src/tab.rs | s0 |",
        ]),
    )
    .unwrap();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    land_done(&p, "s3", "src/jitter.rs");
    land_done(&p, "s1", "src/client.rs");
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s2"
    );
    assert_eq!(
        p.ferrule(&["stage", "replan", "demo", "approve"]).text(),
        "replan=refused reason=stage-order stage=s1 hint=s1 stands below s3 in plan.md's stage \
         table; sort the rows of committed stages by number, leave out those numbered s2 or higher \
         (their cards stay), and renumber the stages without a commit so that each number is higher \
         than the one above\nexit=1"
    );

    let left_out = p.ok(&["board", "show", "demo.s3"]);
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s1 | Add backoff | src/client.rs | s0 |",
            "| s2 | Show status | src/tab.rs | s0 |",
        ]),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s2 stages=1"
    );
    assert_eq!(p.ok(&["board", "show", "demo.s3"]), left_out);
    let out = p.ok(&["run", "reconcile", "demo", "--local"]);
    assert!(out.lines().last().unwrap().ends_with("next=s2"), "{out}");
}

/// GA-E-080 — both approvals take stage numbers with gaps.
#[test]
fn it_approvals_accept_gaps_in_the_stage_numbers() {
    let p = before_gate2();
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s2 | Add backoff | src/client.rs | s0 |",
            "| s5 | Show status | src/tab.rs | s2 |",
        ]),
    )
    .unwrap();
    let out = p.ok(&["gate", "approve", "demo", "gate2"]);
    assert!(out.contains("stages=3"), "{out}");
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s0"
    );
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s0 stages=3"
    );
}

/// GA-E-081 — a run whose cards were approved out of order goes on by number.
#[test]
fn it_a_run_approved_out_of_order_keeps_number_order() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    std::fs::write(
        p.run_dir().join("plan.md"),
        plan_of(&[
            ROW_S0,
            "| s2 | Show status | src/tab.rs | s0 |",
            "| s1 | Add backoff | src/client.rs | s2 |",
        ]),
    )
    .unwrap();
    let out = p.ok(&["prompt", "render", "demo", "auto", "--stage", "s0"]);
    assert!(out.contains("next: s1 ("), "{out}");
    let out = p.ok(&["run", "reconcile", "demo", "--local"]);
    assert!(out.lines().last().unwrap().ends_with("next=s1"), "{out}");
    let out = p.ok(&["prompt", "render", "demo", "auto", "--stage", "s2"]);
    assert!(out.contains("next: gate 4 ("), "{out}");
}

const NO_SUCH_CARD: &str =
    "card-show=refused reason=card hint=check the slug with `ferrule board list`\nexit=1";

/// GA-R-191, GA-R-193, GA-R-194, GA-R-195, GA-E-051 — a re-plan whose table ends before
/// `from` retires the unstarted stage, and a missing or empty table is refused.
#[test]
fn it_replan_drops_the_last_unstarted_stage() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    p.land("s1", "src/client.rs");
    p.ok(&[
        "board",
        "log",
        "demo.s2",
        "spec-delta",
        "MB-R-170",
        "added",
        "origin=impl",
        "--",
        "a new one",
    ]);
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s2"
    );
    let refusal =
        "replan=refused reason=no-stages hint=add the `## Shared` stage table to plan.md\nexit=1";
    std::fs::write(
        p.run_dir().join("plan.md"),
        "# demo — plan (rev 2)\n\n## Stage s0: Land spec\n",
    )
    .unwrap();
    assert_eq!(
        p.ferrule(&["stage", "replan", "demo", "approve"]).text(),
        refusal
    );
    p.ok(&["board", "show", "demo.s2"]);
    std::fs::write(p.run_dir().join("plan.md"), plan_without_rows()).unwrap();
    assert_eq!(
        p.ferrule(&["stage", "replan", "demo", "approve"]).text(),
        refusal
    );
    p.ok(&["board", "show", "demo.s2"]);
    std::fs::write(
        p.run_dir().join("plan.md"),
        PLAN.replace("| s2 | Show status | src/tab.rs, src/view.rs | s1 |\n", ""),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s2 stages=0"
    );
    assert_eq!(
        p.ferrule(&["board", "show", "demo.s2"]).text(),
        NO_SUCH_CARD
    );
    let parent = p.ok(&["board", "show", "demo"]);
    assert!(
        parent.contains("spec-delta MB-R-170 added origin=impl retired"),
        "{parent}"
    );
    assert!(parent.contains("replan=approved"), "{parent}");
    assert!(p.ok(&["board", "show", "demo.s1"]).contains("commit="));
    let body = p.ok(&["pr", "body", "demo", "draft"]);
    assert!(
        body.contains("Retry with backoff in the client task"),
        "{body}"
    );
    assert!(!body.contains("Render reconnecting in the tab"), "{body}");
}

/// GA-R-192 — a card moved by hand to `inreview` with no commit is retired too.
#[test]
fn it_replan_retires_a_card_moved_by_hand() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    land_done(&p, "s1", "src/client.rs");
    p.ok(&["board", "move", "demo.s2", "inprogress"]);
    p.ok(&["board", "move", "demo.s2", "inreview"]);
    let moved = p.ferrule(&["board", "move", "demo.s2", "done"]).text();
    assert!(
        moved.starts_with("card-move=refused reason=commit from=inreview to=done"),
        "{moved}"
    );
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s2"
    );
    std::fs::write(
        p.run_dir().join("plan.md"),
        PLAN.replace("| s2 | Show status | src/tab.rs, src/view.rs | s1 |\n", ""),
    )
    .unwrap();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s2 stages=0"
    );
    assert_eq!(
        p.ferrule(&["board", "show", "demo.s2"]).text(),
        NO_SUCH_CARD
    );
}

/// GA-E-049 — a re-plan that leaves the run with no stage is refused and changes nothing.
#[test]
fn it_replan_refuses_to_drop_every_stage() {
    let p = gate2_approved();
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s0"
    );
    let before = p.ok(&["pr", "body", "demo", "draft"]);
    std::fs::write(p.run_dir().join("plan.md"), plan_without_rows()).unwrap();
    let out = p.ferrule(&["stage", "replan", "demo", "approve"]).text();
    assert!(
        out.starts_with("replan=refused reason=no-stages hint="),
        "{out}"
    );
    assert!(out.contains("ferrule run abandon demo"), "{out}");
    assert!(out.ends_with("exit=1"), "{out}");
    for id in ["demo.s0", "demo.s1", "demo.s2"] {
        p.ok(&["board", "show", id]);
    }
    assert!(!p.ok(&["board", "show", "demo"]).contains("replan=approved"));
    assert_eq!(p.ok(&["pr", "body", "demo", "draft"]), before);
}

/// GA-E-050 — a re-plan at gate 4 whose table adds no stage is approved and retires nothing.
#[test]
fn it_replan_at_gate4_adding_nothing_is_approved() {
    let p = gate2_approved();
    land_done(&p, "s0", "docs/specs/modbus/requirements.md");
    land_done(&p, "s1", "src/client.rs");
    p.land("s2", "src/tab.rs");
    p.ok(&["gate", "approve", "demo", "gate4"]);
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "start"]),
        "replan=started from=s3"
    );
    assert_eq!(
        p.ok(&["stage", "replan", "demo", "approve"]),
        "replan=approved from=s3 stages=0"
    );
    for id in ["demo.s0", "demo.s1"] {
        p.ok(&["board", "show", id]);
    }
    assert!(p.ok(&["board", "show", "demo.s2"]).contains("commit="));
    let parent = p.ok(&["board", "show", "demo"]);
    assert!(parent.contains("replan=approved"), "{parent}");
    assert!(!parent.contains("retired"), "{parent}");
}

/// The key of the links query of issue `n`.
fn links_args(n: &str) -> Vec<String> {
    [
        "api",
        "graphql",
        "-F",
        "owner={owner}",
        "-F",
        "repo={repo}",
        "-F",
        &format!("number={n}"),
        "-f",
        "query=query($owner: String!, $repo: String!, $number: Int!) { repository(owner: $owner, name: $repo) { nameWithOwner issue(number: $number) {",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// What the host answers to the links query of issue `n`: its milestone
/// (number, title, description), its blockers (number, state) and the
/// count of open blockers it hides.
fn serve_milestone_links(
    gh: &FakeGh,
    n: &str,
    milestone: Option<(u64, &str, &str)>,
    blockers: &[(u64, &str)],
    hidden: usize,
) {
    let milestone = milestone.map_or_else(
        || "null".to_owned(),
        |(number, title, description)| milestone_json(number, title, description),
    );
    let nodes: Vec<String> = blockers
        .iter()
        .map(|(b, state)| {
            format!(
                r#"{{"number":{b},"url":"https://github.com/o/r/issues/{b}","state":"{state}","repository":{{"nameWithOwner":"o/r"}}}}"#
            )
        })
        .collect();
    let open = blockers.iter().filter(|(_, st)| *st == "OPEN").count() + hidden;
    let args = links_args(n);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    gh.serve(
        &args,
        &format!(
            r#"{{"data":{{"repository":{{"nameWithOwner":"o/r","issue":{{"state":"OPEN","milestone":{milestone},"labels":{{"nodes":[]}},"parent":null,"blockedBy":{{"nodes":[{}]}},"issueDependenciesSummary":{{"blockedBy":{open}}},"relatesTo":{{"nodes":[]}}}}}}}}}}"#,
            nodes.join(",")
        ),
    );
}

/// The issues of milestone `m`, as `issues_in` lists them.
fn serve_issues_in(gh: &FakeGh, m: u64, numbers: &[u64]) {
    let issues: Vec<String> = numbers
        .iter()
        .map(|n| format!(r#"{{"number":{n},"title":"t{n}"}}"#))
        .collect();
    gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            &format!("repos/{{owner}}/{{repo}}/issues?milestone={m}&state=all&per_page=100"),
        ],
        &format!("[[{}]]", issues.join(",")),
    );
}

/// Issue 71, the second of milestone 4, in a run `sl` waiting to start.
fn slice_project(blockers: &[(u64, &str)], hidden: usize) -> Project {
    let p = Project::new();
    p.gh.serve(
        &["issue", "view", "71", "--json", GH_FIELDS],
        &gh_json(&std::fs::read_to_string(fixtures().join("issue/slice.txt")).unwrap()),
    );
    serve_milestone_links(
        &p.gh,
        "71",
        Some((4, "Load balancing core", "The core brief.")),
        blockers,
        hidden,
    );
    serve_issues_in(&p.gh, 4, &[70, 71, 72]);
    p
}

/// S3, RU-R-017 — an issue in a milestone is a slice run at its rank.
#[test]
fn it_init_an_issue_in_a_milestone_is_a_slice() {
    let p = slice_project(&[], 0);
    assert_eq!(
        p.ok(&["run", "init", "sl", "--issue", "71"]),
        "init=done slug=sl kind=slice milestone=4 slice=2"
    );
    assert_eq!(p.field("sl", "kind"), "slice");
    assert_eq!(p.field("sl", "milestone"), "4");
    assert_eq!(p.field("sl", "slice"), "2");
    assert_eq!(p.field("sl", "epic"), "");
    let epic = std::fs::read_to_string(p.root.join(".ferrule/runs/sl/epic.md")).unwrap();
    assert_eq!(epic, "The core brief.");
}

/// RU-R-018 — the milestone's description is the run's `epic.md`, and no
/// `slice-line.md` is written.
#[test]
fn it_init_a_slice_writes_the_description_to_epic_md() {
    let p = slice_project(&[], 0);
    p.ok(&["run", "init", "sl", "--issue", "71"]);
    let dir = p.root.join(".ferrule/runs/sl");
    assert_eq!(
        std::fs::read_to_string(dir.join("epic.md")).unwrap(),
        "The core brief."
    );
    assert!(!dir.join("slice-line.md").exists());
}

/// RU-E-004 — a milestone ferrule did not make is a slice's only epic
/// context.
#[test]
fn it_init_in_a_milestone_ferrule_did_not_make() {
    let p = slice_project(&[], 0);
    serve_milestone_links(&p.gh, "71", Some((9, "v2.0 release", "Ship it.")), &[], 0);
    serve_issues_in(&p.gh, 9, &[71]);
    assert_eq!(
        p.ok(&["run", "init", "sl", "--issue", "71"]),
        "init=done slug=sl kind=slice milestone=9 slice=1"
    );
    let dir = p.root.join(".ferrule/runs/sl");
    assert_eq!(
        std::fs::read_to_string(dir.join("epic.md")).unwrap(),
        "Ship it."
    );
}

/// S10 — a slice moved by hand to a milestone ignores its old marker: the
/// epic issue is never read and the run is a slice of the milestone.
#[test]
fn it_init_a_hand_moved_slice_ignores_its_marker() {
    let p = slice_project(&[], 0);
    p.ok(&["run", "init", "sl", "--issue", "71"]);
    assert!(!p.gh.log().contains("issue view 70"), "{}", p.gh.log());
    assert_eq!(p.field("sl", "epic"), "");
    assert_eq!(p.field("sl", "kind"), "slice");
    assert_eq!(p.field("sl", "milestone"), "4");
}

/// RU-R-032, RU-E-009 — a blocked slice is refused, naming each open
/// blocker, and a hidden one counts.
#[test]
fn it_init_a_blocked_slice_refuses_and_names_blockers() {
    let p = slice_project(&[(3, "OPEN"), (4, "CLOSED"), (5, "OPEN")], 1);
    let got = p.ferrule(&["run", "init", "sl", "--issue", "71"]).text();
    assert!(
        got.starts_with(
            "init=refused reason=blocked issue=71 blockers=#3,#5 unreadable=1 hint=ask the user"
        ),
        "{got}"
    );
    assert!(
        got.contains("ferrule run init sl --issue 71 --start-blocked"),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
}

/// S12 — a refused blocked start leaves no card and no run directory.
#[test]
fn it_init_a_blocked_slice_refused_leaves_no_card() {
    let p = slice_project(&[(3, "OPEN")], 0);
    p.ferrule(&["run", "init", "sl", "--issue", "71"]).text();
    assert!(
        p.ferrule(&["board", "show", "sl"])
            .text()
            .ends_with("exit=1")
    );
    assert!(!p.root.join(".ferrule/runs/sl").exists());
}

/// RU-R-033, S11 — with `--start-blocked` the blocked slice starts.
#[test]
fn it_init_a_blocked_slice_starts_with_the_flag() {
    let p = slice_project(&[(3, "OPEN")], 0);
    assert_eq!(
        p.ok(&["run", "init", "sl", "--issue", "71", "--start-blocked"]),
        "init=done slug=sl kind=slice milestone=4 slice=2"
    );
    assert_eq!(p.field("sl", "kind"), "slice");
}

/// RU-R-034 — the approval is a `blocked-start` line on the card.
#[test]
fn it_blocked_start_is_recorded_on_the_card() {
    let p = slice_project(&[(3, "OPEN"), (5, "CLOSED")], 2);
    p.ok(&["run", "init", "sl", "--issue", "71", "--start-blocked"]);
    let card = p.ok(&["board", "show", "sl"]);
    assert!(card.contains("blocked-start #3 +2 unreadable"), "{card}");
}

/// RU-R-038 — reconciling a run whose blocked start was approved does not
/// ask again and reads no links.
#[test]
fn it_resume_after_a_blocked_start_does_not_ask_again() {
    let p = slice_project(&[(3, "OPEN")], 0);
    p.ok(&["run", "init", "sl", "--issue", "71", "--start-blocked"]);
    let reads = |log: &str| log.lines().filter(|l| l.contains("number=71")).count();
    let before = reads(&p.gh.log());
    let got = p.ferrule(&["run", "reconcile", "sl"]).text();
    assert!(!got.contains("reason=blocked"), "{got}");
    assert_eq!(reads(&p.gh.log()), before, "{}", p.gh.log());
}

/// RU-E-013 — blockers that cannot be read refuse the start and create
/// no card.
#[test]
fn it_init_refuses_when_blockers_cannot_be_read() {
    let p = slice_project(&[], 0);
    let args = links_args("71");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    p.gh.serve_err(&args, "HTTP 502", 1);
    let got = p.ferrule(&["run", "init", "sl", "--issue", "71"]).text();
    assert!(got.ends_with("exit=1"), "{got}");
    assert!(
        p.ferrule(&["board", "show", "sl"])
            .text()
            .ends_with("exit=1")
    );
    assert!(!p.root.join(".ferrule/runs/sl").exists());
}

/// RU-R-006, RU-R-007 — `run init --issue` records `named-issue` and not
/// `issue`; both fields name the command that owns them.
#[test]
fn it_init_records_the_named_issue() {
    let p = Project::new();
    p.gh.serve(
        &["issue", "view", "7", "--json", GH_FIELDS],
        &gh_json(&std::fs::read_to_string(fixtures().join("issue/plain.txt")).unwrap()),
    );
    serve_graph(&p.gh, "7", &[], None, &[]);
    assert_eq!(
        p.ok(&["run", "init", "demo", "--issue", "7"]),
        "init=done slug=demo"
    );
    assert_eq!(p.field("demo", "named-issue"), "7");
    assert_eq!(p.field("demo", "issue"), "");
    let named = p.ferrule(&["board", "set", "demo", "named-issue=8"]).text();
    assert!(
        named.contains("ferrule run init <slug> --issue <n>"),
        "{named}"
    );
    let issue = p.ferrule(&["board", "set", "demo", "issue=8"]).text();
    assert!(
        issue.contains("ferrule gate approve <slug> gate2 or ferrule issue post <slug>"),
        "{issue}"
    );
}

/// RU-R-007 — gate 2 records the filed issue on the card.
#[test]
fn it_gate2_records_the_filed_issue() {
    let p = Project::new();
    through_gate2(&p);
    assert_eq!(p.field("demo", "issue"), "12");
}

/// RU-E-003 — `run init --request` of a slice issue is a request run: no
/// epic lookup, no slice files.
#[test]
fn it_init_request_of_a_slice_is_no_slice() {
    let p = Project::new();
    p.gh.serve(
        &["issue", "view", "71", "--json", GH_FIELDS],
        &gh_json(&std::fs::read_to_string(fixtures().join("issue/slice.txt")).unwrap()),
    );
    assert_eq!(
        p.ok(&["run", "init", "rq", "--request", "--issue", "71"]),
        "init=done slug=rq"
    );
    assert_eq!(p.field("rq", "kind"), "request");
    assert_eq!(p.field("rq", "epic"), "");
    let dir = p.root.join(".ferrule/runs/rq");
    assert!(!dir.join("slice-line.md").exists());
    assert!(!dir.join("epic.md").exists());
    assert!(!p.gh.log().contains("issue view 70"), "{}", p.gh.log());
}

#[test]
fn it_issue_file_variants() {
    let p = Project::new();
    let gh = &p.gh;
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    assert_eq!(
        p.ferrule(&["issue", "post", "demo", "--split"]).text(),
        "post=refused reason=no-issue \
         hint=file the tracking issue first: ferrule issue post <slug>\nexit=1"
    );
    seed_set(&p.root, "demo", &["issue=12"]);
    assert_eq!(p.ok(&["issue", "post", "demo"]), "issue=12 action=recorded");
    serve(gh, &find("RTU clients reconnect"), "[]");
    gh.serve(
        &[
            "issue",
            "create",
            "--title",
            "RTU clients reconnect",
            "--body-file",
            "-",
            "--label",
            "area:modbus",
        ],
        "https://github.com/o/r/issues/56\n",
    );
    serve_labels(gh, &["area:modbus"]);
    serve_graph(gh, "56", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, SUB_ISSUE, 56, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--split"]),
        "issue=56 action=created"
    );
    assert_eq!(p.field("demo", "split"), "[56]");
    std::fs::write(
        p.run_dir().join("issue-comment.md"),
        "MB-R-161 now retries forever.\n",
    )
    .unwrap();
    gh.serve(&["issue", "comment", "12", "--body-file", "-"], "");
    no_comments(gh, "12");
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--comment"]),
        "issue=12 action=commented"
    );
    assert!(gh.log().contains("issue comment 12 --body-file -"));
    gh.serve(
        &[
            "issue",
            "edit",
            "41",
            "--title",
            "Reconnect dropped Modbus clients",
            "--body-file",
            "-",
        ],
        "",
    );
    adopted_issue(gh, "41");
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--reuse", "41"]),
        "issue=41 action=edited"
    );
    assert_eq!(p.field("demo", "issue"), "41");
    assert_eq!(
        p.ferrule(&["issue", "post", "demo", "--split", "--comment"])
            .text(),
        "exit=2"
    );
}

#[test]
fn it_reconcile_checks_the_host() {
    let p = Project::new();
    let gh = &p.gh;
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(&p.root, "demo", &["issue=12", "pr=34"]);
    seed_log(&p.root, "2026-10-05T09:00", "demo", &["pr=ready"]);
    let closed = "#12 Reconnect dropped Modbus clients [CLOSED]\nhttps://github.com/o/r/issues/12\nby someone\n\nbody\n\n--- 0 comment(s) ---\n";
    gh.serve(
        &["issue", "view", "12", "--json", GH_FIELDS],
        &gh_json(closed),
    );
    gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":true,"body":"x"}"#,
    );
    let out = p.ferrule(&["run", "reconcile", "demo"]).text();
    assert!(out.contains("differ row=issue #12 is not open\n"), "{out}");
    assert!(
        out.contains("differ row=pr #34 is a draft but pr=ready is logged\n"),
        "{out}"
    );
    assert!(out.ends_with("exit=1"), "{out}");
    let local = p.ferrule(&["run", "reconcile", "demo", "--local"]).text();
    assert!(!local.contains("issue #12"), "{local}");
}

#[test]
fn it_card_commit_checks_the_card_and_the_branch() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    seed_set(&p.root, "demo", &["branch=feat/demo"]);
    p.ok(&["board", "new", "demo.s1", "title=Add a"]);
    git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            p.worktree().to_str().unwrap(),
            "-b",
            "feat/demo",
        ],
    );
    std::fs::write(p.worktree().join("a.txt"), "a\n").unwrap();
    git(&p.worktree(), &["add", "a.txt"]);

    let in_wt = |args: &[&str]| {
        p.gh.on(Run::new(args))
            .env("CLAUDE_PROJECT_DIR", &p.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .cwd(p.worktree())
            .text()
    };
    assert_eq!(
        in_wt(&["stage", "commit", "demo.s1", "-m", "Add a"]),
        "commit=refused reason=state state=open hint=move the card to inreview first: `ferrule board move demo.s1 inreview`\nexit=1"
    );
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    let trailer = format!("{}: A <a@b>", ["Co", "Authored", "By"].join("-"));
    let done = in_wt(&["stage", "commit", "demo.s1", "-m", "Add a", "-m", &trailer]);
    let sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    assert_eq!(done, format!("commit=done sha={sha} card=demo.s1\nexit=0"));
    assert_eq!(git(&p.worktree(), &["log", "-1", "--format=%B"]), "Add a");
    assert_eq!(p.field("demo.s1", "log:commit"), sha);

    let on_main = p
        .ferrule(&["stage", "commit", "--no-run", "-m", "x"])
        .text();
    assert_eq!(
        on_main,
        "commit=refused reason=main branch=main hint=commit on the run's branch, not main: `ferrule gate approve <slug> gate2` creates it and its worktree; with --no-run, check out another branch first\nexit=1"
    );
}

/// A run `demo` with stage `demo.s1` in review and its worktree on `feat/demo`.
fn stage_project() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    seed_set(&p.root, "demo", &["branch=feat/demo"]);
    p.ok(&["board", "new", "demo.s1", "title=Add a"]);
    git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            p.worktree().to_str().unwrap(),
            "-b",
            "feat/demo",
        ],
    );
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    p
}

/// `ferrule` run in `cwd` with a git identity.
fn in_dir(p: &Project, cwd: &Path, args: &[&str]) -> String {
    in_dir_env(p, cwd, &[], args)
}

/// [`in_dir`] with more environment variables.
fn in_dir_env(p: &Project, cwd: &Path, env: &[(&str, &Path)], args: &[&str]) -> String {
    let mut run =
        p.gh.on(Run::new(args))
            .env("CLAUDE_PROJECT_DIR", &p.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .cwd(cwd);
    for (k, v) in env {
        run = run.env(k, v);
    }
    run.text()
}

/// The cargo test command of the fixture crate: tests named `t_*` in Rust files.
const CARGO_COMMAND: &str = "[[test.command]]\nrun = [\"cargo\", \"test\", \"--workspace\", \"--\", \"{test}\", \"--include-ignored\"]\nfailed = '^test (?:\\S+::)?{test} \\.\\.\\. FAILED$'\nfiles = [\"**/*.rs\"]\ndeclare = '^\\s*fn (?P<name>t_\\w+)\\('\n";

/// `rust_bare` with the cargo test command configured.
fn rust_project() -> Project {
    let p = rust_bare();
    append_config(&p, CARGO_COMMAND);
    p
}

/// `stage_project` with `stack = "rust"` and a one-crate Cargo workspace in
/// the worktree, no test command configured.
fn rust_bare() -> Project {
    let p = stage_project();
    let toml = p.root.join(".ferrule").join("ferrule.toml");
    let body = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(&toml, format!("stack = \"rust\"\n{body}")).unwrap();
    seed_set(&p.root, "demo.s1", &["files=[src/lib.rs]"]);
    let wt = p.worktree();
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::write(
        wt.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(wt.join(".gitignore"), "Cargo.lock\n").unwrap();
    let test = |name: &str| {
        format!(
            "    #[test]\n    fn {name}() {{\n        assert!(true);\n        assert!(true);\n        assert!(true);\n    }}\n"
        )
    };
    std::fs::write(
        wt.join("src/lib.rs"),
        format!("{}\n{}", test("t_gone"), test("t_changed")),
    )
    .unwrap();
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-q", "-m", "crate"]);
    p
}

/// `ferrule` run in the worktree with cargo building under the project's temp dir.
fn cargo_in(p: &Project, args: &[&str]) -> String {
    let target = p.root.parent().unwrap().join("target");
    in_dir_env(p, &p.worktree(), &[("CARGO_TARGET_DIR", &target)], args)
}

/// Overwrites the worktree's `src/lib.rs` with `tests`.
fn write_tests(p: &Project, tests: &str) {
    std::fs::write(p.worktree().join("src/lib.rs"), tests).unwrap();
}

/// GW-R-068, GW-R-073 — `stage red` logs a `test-red` for the named failing test only, none for a passing one.
#[test]
fn it_stage_red_records_the_named_test() {
    let p = rust_project();
    write_tests(
        &p,
        "    #[test]\n    fn t_fails() {\n        assert_eq!(1, 2);\n    }\n    #[test]\n    fn t_passes() {\n        assert!(true);\n    }\n",
    );
    let got = cargo_in(&p, &["stage", "red", "demo.s1", "t_fails"]);
    assert_eq!(got, "red=recorded tests=t_fails\nexit=0");
    let logged = p.ok(&["board", "show", "demo.s1"]);
    assert!(logged.contains("test=t_fails"), "{logged}");
    assert!(!logged.contains("t_passes"), "{logged}");
}

/// GW-R-073 — `--mutation` records the failure as a mutation proof carrying the whole text.
#[test]
fn it_stage_red_records_a_mutation_proof() {
    let p = rust_project();
    write_tests(
        &p,
        "    #[test]\n    fn t_fails() {\n        assert_eq!(1, 2);\n    }\n",
    );
    let got = cargo_in(
        &p,
        &[
            "stage",
            "red",
            "demo.s1",
            "t_fails",
            "--mutation",
            "flip the sign",
        ],
    );
    assert_eq!(got, "red=recorded tests=t_fails\nexit=0");
    let logged = p.ok(&["board", "show", "demo.s1"]);
    assert!(logged.contains("test=t_fails"), "{logged}");
    assert!(logged.contains("mutation=\"flip the sign\""), "{logged}");
}

/// GW-R-074 — `stage pins` marks a test as pinning existing behaviour, with the text.
#[test]
fn it_stage_pins_records_the_mark() {
    let p = rust_project();
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "pins", "demo.s1", "t_old", "--", "keeps", "CRLF"],
    );
    assert_eq!(got, "pins=recorded test=t_old\nexit=0");
    let logged = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        logged.contains("test-pins test=t_old keeps CRLF"),
        "{logged}"
    );
}

/// GW-E-029, S10 — `stage red` and `stage pins` refuse a project with no test command, Rust included.
#[test]
fn it_stage_red_and_pins_refuse_with_no_command() {
    let p = rust_bare();
    let red = in_dir(&p, &p.worktree(), &["stage", "red", "demo.s1", "t"]);
    assert!(
        red.starts_with("red=refused reason=no-command hint="),
        "{red}"
    );
    assert!(red.contains("[[test.command]]"), "{red}");
    let pins = in_dir(
        &p,
        &p.worktree(),
        &["stage", "pins", "demo.s1", "t", "--", "why"],
    );
    assert!(
        pins.starts_with("pins=refused reason=no-command hint="),
        "{pins}"
    );
    assert!(!p.ok(&["board", "show", "demo.s1"]).contains("test-red"));
}

/// Appends `table` to the project's `ferrule.toml`.
fn append_config(p: &Project, table: &str) {
    let toml = p.root.join(".ferrule").join("ferrule.toml");
    let body = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(&toml, format!("{body}\n{table}")).unwrap();
}

/// GW-R-096, GW-E-033 — a configured wrapper runs an ignored test and the proof lets the commit through.
#[test]
fn it_stage_red_runs_a_configured_wrapper_on_an_ignored_test() {
    let p = rust_bare();
    append_config(
        &p,
        "[[test.command]]\nrun = [\"sh\", \"-c\", \"touch wrapper.ran && DB=up cargo test -- {test} --include-ignored\"]\nfailed = '^test (?:\\S+::)?{test} \\.\\.\\. FAILED$'\nfiles = [\"**/*.rs\"]\ndeclare = '^\\s*fn (?P<name>t_\\w+)\\('\n",
    );
    let mut tests = module_of(&[("t_gone", SAME), ("t_changed", SAME)]);
    tests.push_str(
        "\n    #[test]\n    #[ignore]\n    fn t_db() {\n        assert_eq!(std::env::var(\"DB\").as_deref(), Ok(\"down\"));\n    }\n",
    );
    write_tests(&p, &tests);
    git(&p.worktree(), &["add", "src/lib.rs"]);
    let got = cargo_in(
        &p,
        &["stage", "red", "demo.s1", "t_db", "--mutation", "db flips"],
    );
    assert_eq!(got, "red=recorded tests=t_db\nexit=0");
    assert!(p.worktree().join("wrapper.ran").exists());
    std::fs::remove_file(p.worktree().join("wrapper.ran")).unwrap();
    let c = commit_in(&p, &[]);
    assert!(c.starts_with("commit=done sha="), "{c}");
}

/// GW-R-098 — a command without a failure pattern that exits non-zero records the named test.
#[test]
fn it_stage_red_without_pattern_records_a_failing_command() {
    let p = stage_project();
    append_config(
        &p,
        "[test]\ncommand = [\"sh\", \"-c\", \"exit 1 # {test}\"]\n",
    );
    let got = in_dir(&p, &p.worktree(), &["stage", "red", "demo.s1", "t_x"]);
    assert_eq!(got, "red=recorded tests=t_x\nexit=0");
    assert!(
        p.ok(&["board", "show", "demo.s1"])
            .contains("test-red test=t_x")
    );
}

/// Two prefixed test commands: `cargo:` passes, `vitest:` records its argument and prints a failure line.
const TWO_COMMANDS: &str = r#"[[test.command]]
prefix = "cargo:"
run = ["sh", "-c", "touch cargo.ran; exit 0 # {test}"]

[[test.command]]
prefix = "vitest:"
run = ["sh", "-c", "echo {test} > vitest.arg; echo \"✗ {test}\""]
failed = '^✗ {test}$'
"#;

/// GW-R-096, GW-R-107, S6 — a prefixed name runs its command with the bare name, and its failure pattern decides.
#[test]
fn it_stage_red_runs_the_prefixed_command() {
    let p = stage_project();
    append_config(&p, TWO_COMMANDS);
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "red", "demo.s1", "vitest:adds two numbers"],
    );
    assert_eq!(got, "red=recorded tests=vitest:adds two numbers\nexit=0");
    let arg = std::fs::read_to_string(p.worktree().join("vitest.arg")).unwrap();
    assert_eq!(arg.trim_end(), "adds two numbers");
    assert!(!p.worktree().join("cargo.ran").exists());
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-red test=\"vitest:adds two numbers\""),
        "{card}"
    );
}

/// GW-R-132, GW-R-133, S2 — an escaping command gets the escaped bare name; the card logs the full name.
#[test]
fn it_stage_red_escapes_the_name_for_an_escaping_command() {
    let p = stage_project();
    append_config(
        &p,
        r#"[[test.command]]
prefix = "vt:"
escape = "regex"
run = ["sh", "-c", "printf '%s\n' \"$1\" > vt.arg; exit 1", "sh", "{test}"]
"#,
    );
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "red", "demo.s1", "vt:formats (rounded)"],
    );
    assert_eq!(got, "red=recorded tests=vt:formats (rounded)\nexit=0");
    let arg = std::fs::read_to_string(p.worktree().join("vt.arg")).unwrap();
    assert_eq!(arg.trim_end(), r"formats \(rounded\)");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-red test=\"vt:formats (rounded)\""),
        "{card}"
    );
}

/// GW-E-048, S3 — a command without `escape` gets the name as given.
#[test]
fn it_stage_red_passes_the_name_as_given_without_escape() {
    let p = stage_project();
    append_config(
        &p,
        r#"[[test.command]]
prefix = "py:"
run = ["sh", "-c", "printf '%s\n' \"$1\" > py.arg; exit 1", "sh", "{test|}"]
"#,
    );
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "red", "demo.s1", "py:test_x[a-b]"],
    );
    assert_eq!(got, "red=recorded tests=py:test_x[a-b]\nexit=0");
    let arg = std::fs::read_to_string(p.worktree().join("py.arg")).unwrap();
    assert_eq!(arg.trim_end(), "test_x[a-b]");
}

/// S4 — a join given the one name of `stage red` reads as that name.
#[test]
fn it_stage_red_runs_a_join_with_one_name() {
    let p = stage_project();
    append_config(
        &p,
        r#"[[test.command]]
prefix = "ui:"
run = ["sh", "-c", "echo \"$@\" > ui.args; echo \"✗ $2\"", "sh", "-t", "{test|}"]
failed = '^✗ {test}$'
"#,
    );
    let got = in_dir(&p, &p.worktree(), &["stage", "red", "demo.s1", "ui:A"]);
    assert_eq!(got, "red=recorded tests=ui:A\nexit=0");
    let args = std::fs::read_to_string(p.worktree().join("ui.args")).unwrap();
    assert_eq!(args.trim_end(), "-t A");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(card.contains("test-red test=ui:A"), "{card}");
}

/// GW-R-106, S7 — an unprefixed name is refused with two commands, naming the prefixes, and nothing runs.
#[test]
fn it_stage_red_refuses_an_unprefixed_name_with_two_commands() {
    let p = stage_project();
    append_config(&p, TWO_COMMANDS);
    let got = in_dir(&p, &p.worktree(), &["stage", "red", "demo.s1", "adds_two"]);
    assert!(
        got.starts_with("red=refused reason=prefix prefixes=cargo:,vitest: hint="),
        "{got}"
    );
    assert!(!p.worktree().join("vitest.arg").exists());
    assert!(!p.worktree().join("cargo.ran").exists());
}

/// GW-R-110 — `stage pins` refuses an unprefixed name while prefixes exist and records nothing.
#[test]
fn it_stage_pins_refuses_an_unprefixed_name_with_two_commands() {
    let p = stage_project();
    append_config(&p, TWO_COMMANDS);
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "pins", "demo.s1", "adds_two", "--", "why"],
    );
    assert!(
        got.starts_with("pins=refused reason=prefix prefixes=cargo:,vitest: hint="),
        "{got}"
    );
    assert!(!p.ok(&["board", "show", "demo.s1"]).contains("test-pins"));
}

/// GW-E-037, S8 — a prefix starting another is refused when the config loads, naming both.
#[test]
fn it_config_with_overlapping_prefixes_is_refused() {
    let p = stage_project();
    append_config(
        &p,
        "[[test.command]]\nprefix = \"web:\"\nrun = [\"x\", \"{test}\"]\n\n[[test.command]]\nprefix = \"web:e2e:\"\nrun = [\"y\", \"{test}\"]\n",
    );
    let out = p.ferrule(&["stage", "red", "demo.s1", "t"]).output();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{err}");
    assert!(err.contains("web:") && err.contains("web:e2e:"), "{err}");
}

/// GW-R-104, S9 — a lone unprefixed command takes the name as given.
#[test]
fn it_stage_red_lone_command_takes_the_name_as_given() {
    let p = stage_project();
    append_config(
        &p,
        "[[test.command]]\nrun = [\"sh\", \"-c\", \"echo {test} > lone.arg; exit 1\"]\n",
    );
    let got = in_dir(&p, &p.worktree(), &["stage", "red", "demo.s1", "adds_two"]);
    assert_eq!(got, "red=recorded tests=adds_two\nexit=0");
    let arg = std::fs::read_to_string(p.worktree().join("lone.arg")).unwrap();
    assert_eq!(arg.trim_end(), "adds_two");
}

/// GW-E-017, GW-E-035 — a command without test detection is noted as skipped, with its prefix.
#[test]
fn it_commit_without_detection_skips_with_a_note() {
    let p = stage_project();
    append_config(
        &p,
        "[[test.command]]\nprefix = \"a:\"\nrun = [\"x\", \"{test}\"]\nfiles = [\"*.js\"]\ndeclare = 'fn (?P<name>\\w+)'\n\n[[test.command]]\nprefix = \"b:\"\nrun = [\"y\", \"{test}\"]\n",
    );
    std::fs::write(p.worktree().join("a.txt"), "a\n").unwrap();
    git(&p.worktree(), &["add", "a.txt"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-checks=skipped reason=no-detection prefixes=b:"),
        "{card}"
    );
}

/// GW-R-069, GW-R-108, S11 — a new test of a second command needs a proof under its prefixed name.
#[test]
fn it_stage_commit_refuses_an_unproven_test_of_a_second_command() {
    let p = stage_project();
    append_config(
        &p,
        "[[test.command]]\nprefix = \"cargo:\"\nrun = [\"x\", \"{test}\"]\n\n[[test.command]]\nprefix = \"vitest:\"\nrun = [\"y\", \"{test}\"]\nfiles = [\"web/**/*.test.js\"]\ndeclare = '^test\\(\"(?P<name>[^\"]+)\"'\n",
    );
    std::fs::create_dir(p.worktree().join("web")).unwrap();
    std::fs::write(
        p.worktree().join("web/a.test.js"),
        "test(\"adds two numbers\", () => {\n  expect(1);\n});\n",
    )
    .unwrap();
    git(&p.worktree(), &["add", "web"]);
    let got = commit_in(&p, &[]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=vitest:adds two numbers hint="),
        "{got}"
    );
}

/// A test module's body: each `(name, body)` written as the fixture's tests are.
fn module_of(tests: &[(&str, &str)]) -> String {
    tests
        .iter()
        .map(|(name, body)| format!("    #[test]\n    fn {name}() {{\n        {body}\n    }}\n"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The fixture's test body.
const SAME: &str = "assert!(true);\n        assert!(true);\n        assert!(true);";
/// The fixture's test body with its last line changed.
const ONE_LINE: &str = "assert!(true);\n        assert!(true);\n        assert!(1 < 2);";

/// Stages the worktree's `src/lib.rs` as a module of `tests`.
fn stage_module(p: &Project, tests: &[(&str, &str)]) {
    write_tests(p, &module_of(tests));
    git(&p.worktree(), &["add", "src/lib.rs"]);
}

/// `stage commit demo.s1` with `extra` arguments, in the worktree.
fn commit_in(p: &Project, extra: &[&str]) -> String {
    let mut args = vec!["stage", "commit", "demo.s1", "-m", "x"];
    args.extend(extra);
    in_dir(p, &p.worktree(), &args)
}

fn seed_proof(p: &Project, line: &[&str]) {
    seed_log(&p.root, "2026-10-05T09:00", "demo.s1", line);
}

fn head_of(p: &Project) -> String {
    git(&p.worktree(), &["rev-parse", "HEAD"])
}

/// GW-R-069, S6 — a new test with no proof on the card is refused and nothing is committed.
#[test]
fn it_stage_commit_refuses_an_unproven_new_test() {
    let p = rust_project();
    let head = head_of(&p);
    stage_module(
        &p,
        &[("t_gone", SAME), ("t_changed", SAME), ("t_new", SAME)],
    );
    let got = commit_in(&p, &[]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=t_new hint="),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
    assert_eq!(head_of(&p), head);
}

/// GW-R-069 — a `test-red` failure or a `test-pins` mark on the card lets the new test through.
#[test]
fn it_stage_commit_takes_a_red_or_pins_proof() {
    let p = rust_project();
    stage_module(
        &p,
        &[("t_gone", SAME), ("t_changed", SAME), ("t_new", SAME)],
    );
    let got = commit_in(&p, &[]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=t_new hint="),
        "{got}"
    );
    seed_proof(&p, &["test-red", "test=t_new"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");

    stage_module(
        &p,
        &[
            ("t_gone", SAME),
            ("t_changed", SAME),
            ("t_new", SAME),
            ("t_other", SAME),
        ],
    );
    let got = commit_in(&p, &[]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=t_other hint="),
        "{got}"
    );
    seed_proof(&p, &["test-pins", "test=t_other", "--", "pins it"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");
}

/// GW-R-114 — a test appended inside a test module is new and rewrites the one above it by no line, so no `--replaced` is asked.
#[test]
fn it_stage_commit_sees_a_test_appended_in_a_module_as_new() {
    let p = rust_project();
    write_tests(
        &p,
        &format!("mod tests {{\n{}}}\n", module_of(&[("t_a", SAME)])),
    );
    git(&p.worktree(), &["add", "src/lib.rs"]);
    git(&p.worktree(), &["commit", "-q", "-m", "base"]);
    write_tests(
        &p,
        &format!(
            "mod tests {{\n{}}}\n",
            module_of(&[("t_a", SAME), ("t_b", SAME)])
        ),
    );
    git(&p.worktree(), &["add", "src/lib.rs"]);
    seed_proof(&p, &["test-red", "test=t_b"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");
}

/// GW-R-070 — removed and rewritten tests are listed, and `--replaced` lets them through, logged one by one.
#[test]
fn it_stage_commit_lists_removed_and_rewritten_tests() {
    let p = rust_project();
    stage_module(&p, &[("t_changed", ONE_LINE)]);
    let got = commit_in(&p, &[]);
    assert!(
        got.starts_with("commit=refused reason=test-unreplaced tests=t_gone,t_changed hint="),
        "{got}"
    );
    let got = commit_in(
        &p,
        &[
            "--replaced",
            "t_gone=t_other",
            "--replaced",
            "t_changed=t_changed_v2",
        ],
    );
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-replaced old=t_gone new=t_other"),
        "{card}"
    );
    assert!(
        card.contains("test-replaced old=t_changed new=t_changed_v2"),
        "{card}"
    );
}

/// GW-R-071, S7 — a removed test no `--replaced` names is refused and nothing is committed.
#[test]
fn it_stage_commit_refuses_an_unreplaced_removal() {
    let p = rust_project();
    let head = head_of(&p);
    stage_module(&p, &[("t_changed", SAME)]);
    let got = commit_in(&p, &["--replaced", "t_other=t_x"]);
    assert!(
        got.starts_with("commit=refused reason=test-unreplaced tests=t_gone hint="),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
    assert_eq!(head_of(&p), head);
}

/// GW-R-072 — a rewritten test named as its own replacement still needs a proof.
#[test]
fn it_stage_commit_takes_a_rewritten_test_as_its_own_replacement() {
    let p = rust_project();
    stage_module(&p, &[("t_gone", SAME), ("t_changed", ONE_LINE)]);
    let got = commit_in(&p, &["--replaced", "t_changed=t_changed"]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=t_changed hint="),
        "{got}"
    );
    seed_proof(&p, &["test-red", "test=t_changed"]);
    let got = commit_in(&p, &["--replaced", "t_changed=t_changed"]);
    assert!(got.starts_with("commit=done sha="), "{got}");
}

/// GW-R-076 — the replacement may be any name; it is logged as given.
#[test]
fn it_stage_commit_logs_any_replacement_name() {
    let p = rust_project();
    stage_module(&p, &[("t_changed", SAME)]);
    let got = commit_in(&p, &["--replaced", "t_gone=no_such_test"]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-replaced old=t_gone new=no_such_test"),
        "{card}"
    );
}

/// GW-R-092, S9 — a `--replaced` pair longer than the card-line limit is logged in full, and the notes after it still land.
#[test]
fn it_stage_commit_logs_a_long_replacement_in_full() {
    let p = rust_project();
    stage_module(&p, &[("t_changed", SAME)]);
    std::fs::write(p.worktree().join("notes.txt"), "n\n").unwrap();
    git(&p.worktree(), &["add", "notes.txt"]);
    let long = "t_".to_owned() + &"x".repeat(160);
    let got = commit_in(&p, &["--replaced", &format!("t_gone={long}")]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains(&format!("test-replaced old=t_gone new={long}")),
        "{card}"
    );
    assert!(card.contains("files-outside=notes.txt"), "{card}");
}

/// GW-R-077, S8 — a path outside the card's files list is committed and noted, on commit and on adopt.
#[test]
fn it_stage_commit_notes_files_outside_the_list() {
    let p = rust_project();
    std::fs::write(p.worktree().join("notes.txt"), "n\n").unwrap();
    git(&p.worktree(), &["add", "notes.txt"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(card.contains("files-outside=notes.txt"), "{card}");
    assert!(!card.contains("files-outside=src"), "{card}");

    let p = rust_project();
    let crate_sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    log_commit_of(&p, &crate_sha);
    let head = outside_commit(&p, &["c.txt"], "outside");
    let got = adopt_in(&p, &head);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(card.contains("files-outside=c.txt"), "{card}");
}

/// GW-E-015 — adopting a commit that adds an unproven test, or removes a test with no replacement, is refused and logs no `commit=`.
#[test]
fn it_adopt_checks_new_and_removed_tests() {
    let p = rust_project();
    let crate_sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    log_commit_of(&p, &crate_sha);
    write_tests(
        &p,
        &module_of(&[("t_gone", SAME), ("t_changed", SAME), ("t_new", SAME)]),
    );
    git(&p.worktree(), &["add", "src/lib.rs"]);
    git(&p.worktree(), &["commit", "-q", "-m", "new test"]);
    let head = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    let got = adopt_refused(&p, &head, "reason=test-unproven tests=t_new ");
    assert!(
        !p.ok(&["board", "show", "demo.s1"])
            .contains(&format!("commit={head}"))
    );
    assert!(got.contains("hint="), "{got}");

    git(&p.worktree(), &["reset", "-q", "--hard", "HEAD^"]);
    stage_module(&p, &[("t_changed", SAME)]);
    git(&p.worktree(), &["commit", "-q", "-m", "removal"]);
    let head = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    adopt_refused(&p, &head, "reason=test-unreplaced tests=t_gone ");
}

/// GW-E-016 — a commit without a run does not check tests.
#[test]
fn it_no_run_commit_skips_the_test_checks() {
    let p = rust_project();
    stage_module(&p, &[("t_changed", SAME), ("t_new", SAME)]);
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "commit", "--no-run", "-m", "x"],
    );
    assert!(got.starts_with("commit=done sha="), "{got}");
}

/// GW-E-044, S10 — with no test command the test checks are skipped and the card says so.
#[test]
fn it_commit_with_no_command_skips_the_test_checks_with_a_note() {
    let p = stage_project();
    std::fs::write(p.worktree().join("a.txt"), "a\n").unwrap();
    git(&p.worktree(), &["add", "a.txt"]);
    let got = commit_in(&p, &[]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(
        card.contains("test-checks=skipped reason=no-command"),
        "{card}"
    );
}

/// GW-R-001, GW-R-002, S1 — nothing staged on a dirty tree is refused as such, with the `git add` hint.
#[test]
fn it_commit_refuses_with_nothing_staged_on_a_dirty_tree() {
    let p = stage_project();
    let wt = p.worktree();
    std::fs::create_dir(wt.join("sub")).unwrap();
    std::fs::write(wt.join("sub/keep.txt"), "k\n").unwrap();
    std::fs::write(wt.join("a.txt"), "a\n").unwrap();
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-q", "-m", "base"]);
    let head = git(&wt, &["rev-parse", "--short", "HEAD"]);
    let check = |got: String| {
        let line = format!("commit=refused reason=nothing-staged head={head} hint=");
        assert!(got.starts_with(&line), "{got}");
        assert!(got.contains("git add"), "{got}");
        assert!(got.ends_with("exit=1"), "{got}");
    };

    std::fs::write(wt.join("a.txt"), "changed\n").unwrap();
    let got = in_dir(&p, &wt, &["stage", "commit", "demo.s1", "-m", "x"]);
    check(got);

    git(&wt, &["checkout", "--", "a.txt"]);
    std::fs::write(wt.join("new.txt"), "n\n").unwrap();
    let got = in_dir(&p, &wt, &["stage", "commit", "demo.s1", "-m", "x"]);
    check(got);

    std::fs::remove_file(wt.join("new.txt")).unwrap();
    std::fs::write(wt.join("a.txt"), "changed\n").unwrap();
    let got = in_dir(
        &p,
        &wt.join("sub"),
        &["stage", "commit", "demo.s1", "-m", "x"],
    );
    check(got);
}

/// GW-R-001, GW-R-003, S2 — nothing staged on a clean tree names the head and says the changes may be committed.
#[test]
fn it_commit_refuses_with_nothing_staged_on_a_clean_tree() {
    let p = stage_project();
    let wt = p.worktree();
    std::fs::write(wt.join("a.txt"), "a\n").unwrap();
    git(&wt, &["add", "a.txt"]);
    git(&wt, &["commit", "-q", "-m", "outside"]);
    let head = git(&wt, &["rev-parse", "--short", "HEAD"]);
    let got = in_dir(&p, &wt, &["stage", "commit", "demo.s1", "-m", "x"]);
    let line = format!("commit=refused reason=nothing-staged head={head} hint=");
    assert!(got.starts_with(&line), "{got}");
    assert!(got.contains("may already be committed"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
}

/// GW-R-004, S3 — `--no-run` applies the nothing-staged check.
#[test]
fn it_commit_no_run_refuses_with_nothing_staged() {
    let p = stage_project();
    let wt = p.worktree();
    let head = git(&wt, &["rev-parse", "--short", "HEAD"]);
    let got = in_dir(&p, &wt, &["stage", "commit", "--no-run", "-m", "x"]);
    assert!(
        got.starts_with(&format!(
            "commit=refused reason=nothing-staged head={head} hint="
        )),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
}

/// A hook that refuses a staged change is still `reason=git`, and its hint no longer advises `git add`.
#[cfg(unix)]
#[test]
fn it_commit_reports_reason_git_for_a_refusing_hook() {
    use std::os::unix::fs::PermissionsExt;
    let p = stage_project();
    let wt = p.worktree();
    let hook = p.root.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(wt.join("a.txt"), "a\n").unwrap();
    git(&wt, &["add", "a.txt"]);
    let got = in_dir(&p, &wt, &["stage", "commit", "demo.s1", "-m", "x"]);
    assert!(got.starts_with("commit=refused reason=git hint="), "{got}");
    assert!(!got.contains("git add"), "{got}");
    assert!(got.contains("stderr"), "{got}");
}

/// GW-E-004 — outside a run, a merge in progress whose index equals HEAD is concluded by the commit, not refused.
#[test]
fn it_commit_concludes_a_merge_whose_index_equals_head() {
    let p = stage_project();
    let wt = p.worktree();
    std::fs::write(wt.join("a.txt"), "a\n").unwrap();
    git(&wt, &["add", "a.txt"]);
    git(&wt, &["commit", "-q", "-m", "base"]);
    git(&wt, &["checkout", "-q", "-b", "side"]);
    std::fs::write(wt.join("s.txt"), "s\n").unwrap();
    git(&wt, &["add", "s.txt"]);
    git(&wt, &["commit", "-q", "-m", "side"]);
    git(&wt, &["checkout", "-q", "feat/demo"]);
    std::fs::write(wt.join("b.txt"), "b\n").unwrap();
    git(&wt, &["add", "b.txt"]);
    git(&wt, &["commit", "-q", "-m", "own"]);
    git(
        &wt,
        &["merge", "--no-commit", "--no-ff", "-s", "ours", "side"],
    );
    let quiet = std::process::Command::new("git")
        .args(["diff", "--cached", "--quiet"])
        .current_dir(&wt)
        .status()
        .unwrap();
    assert_eq!(quiet.code(), Some(0));
    assert!(!git(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_empty());

    let got = in_dir(&p, &wt, &["stage", "commit", "--no-run", "-m", "merge"]);
    assert!(got.starts_with("commit=done sha="), "{got}");
    let parents = git(&wt, &["rev-list", "--parents", "-n", "1", "HEAD"]);
    assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
}

/// A commit made outside ferrule cannot be logged as a stage's `commit=` with `board log`.
#[test]
fn it_board_log_refuses_an_outside_commit() {
    let p = stage_project();
    let wt = p.worktree();
    std::fs::write(wt.join("a.txt"), "a\n").unwrap();
    git(&wt, &["add", "a.txt"]);
    git(&wt, &["commit", "-q", "-m", "outside"]);
    let sha = git(&wt, &["rev-parse", "--short", "HEAD"]);
    let before = p.field("demo.s1", "log:commit");
    let got = p
        .ferrule(&["board", "log", "demo.s1", &format!("commit={sha}")])
        .text();
    assert!(got.contains("reason=owner"), "{got}");
    assert_eq!(p.field("demo.s1", "log:commit"), before);
}

/// `stage_project` with a `files` list on the stage card.
fn adopt_project() -> Project {
    let p = stage_project();
    seed_set(&p.root, "demo.s1", &["files=[a.txt, b.txt]"]);
    p
}

/// Commits `files` in the worktree and returns the short sha.
fn outside_commit(p: &Project, files: &[&str], message: &str) -> String {
    let wt = p.worktree();
    for f in files {
        std::fs::write(wt.join(f), format!("{f}\n")).unwrap();
    }
    let mut add = vec!["add"];
    add.extend(files);
    git(&wt, &add);
    git(&wt, &["commit", "-q", "-m", message]);
    git(&wt, &["rev-parse", "--short", "HEAD"])
}

/// Logs `sha` as a `commit=` of `demo.s1`.
fn log_commit_of(p: &Project, sha: &str) {
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s1",
        &[&format!("commit={sha}")],
    );
}

fn adopt_in(p: &Project, sha: &str) -> String {
    in_dir(
        p,
        &p.worktree(),
        &["stage", "commit", "demo.s1", "--adopt", sha],
    )
}

fn assert_adopt_refused(p: &Project, got: &str, line: &str, before: &str) {
    assert!(
        got.starts_with(&format!("commit=refused {line}hint=")),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
    assert_eq!(p.field("demo.s1", "log:commit"), before);
}

/// Adopts `sha`, which must be refused with `line` and log nothing.
fn adopt_refused(p: &Project, sha: &str, line: &str) -> String {
    let before = p.field("demo.s1", "log:commit");
    let got = adopt_in(p, sha);
    assert_adopt_refused(p, &got, line, &before);
    got
}

/// GW-R-030 — adopting HEAD logs it as the card's `commit=` and creates no commit.
#[test]
fn it_adopt_logs_head_without_a_new_commit() {
    let p = adopt_project();
    let wt = p.worktree();
    let sha = outside_commit(&p, &["a.txt"], "outside");
    let full = git(&wt, &["rev-parse", "HEAD"]);
    let log = git(&wt, &["log", "--format=%H"]);
    let got = adopt_in(&p, &sha);
    assert_eq!(got, format!("commit=done sha={sha} card=demo.s1\nexit=0"));
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), full);
    assert_eq!(git(&wt, &["log", "--format=%H"]), log);
    assert_eq!(git(&wt, &["log", "-1", "--format=%B"]), "outside");
    assert_eq!(p.field("demo.s1", "log:commit"), sha);
}

/// GW-R-031, S8 — adopting needs a card in review, a clean worktree and the run's branch.
#[test]
fn it_adopt_refuses_a_wrong_state_dirty_tree_or_branch() {
    let p = adopt_project();
    let sha = outside_commit(&p, &["a.txt"], "outside");
    p.ok(&["board", "new", "demo.s2", "title=Add b"]);
    let got = in_dir(
        &p,
        &p.worktree(),
        &["stage", "commit", "demo.s2", "--adopt", &sha],
    );
    assert!(
        got.starts_with("commit=refused reason=state state=open hint="),
        "{got}"
    );

    std::fs::write(p.worktree().join("a.txt"), "changed\n").unwrap();
    adopt_refused(&p, &sha, "reason=dirty ");
    git(&p.worktree(), &["checkout", "-q", "--", "a.txt"]);

    std::fs::write(p.worktree().join("new.txt"), "n\n").unwrap();
    adopt_refused(&p, &sha, "reason=dirty ");
    std::fs::remove_file(p.worktree().join("new.txt")).unwrap();

    git(&p.worktree(), &["checkout", "-q", "--detach"]);
    adopt_refused(&p, &sha, "reason=branch want=feat/demo ");
    git(&p.worktree(), &["checkout", "-q", "feat/demo"]);

    seed_set(&p.root, "demo", &["branch="]);
    adopt_refused(&p, &sha, "reason=branch want= ");
}

/// GW-R-032, S6 — adopting needs the branch's HEAD.
#[test]
fn it_adopt_refuses_a_sha_that_is_not_head() {
    let p = adopt_project();
    let first = outside_commit(&p, &["a.txt"], "first");
    log_commit_of(&p, &first);
    let head = outside_commit(&p, &["b.txt"], "second");
    let line = format!("reason=not-head head={head} ");
    adopt_refused(&p, &format!("{head}^"), &line);
    adopt_refused(&p, "nosuch", &line);
}

/// GW-R-032, S5, GW-E-003 — a merge commit is not adopted.
#[test]
fn it_adopt_refuses_a_merge_commit() {
    let p = adopt_project();
    let wt = p.worktree();
    git(&wt, &["checkout", "-q", "-b", "side"]);
    outside_commit(&p, &["b.txt"], "side");
    git(&wt, &["checkout", "-q", "feat/demo"]);
    git(&wt, &["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    let head = git(&wt, &["rev-parse", "--short", "HEAD"]);
    adopt_refused(&p, &head, "reason=merge parents=2 ");
}

/// GW-R-033 — a branch point that cannot be found refuses with its own reason instead of naming a commit.
#[test]
fn it_adopt_refuses_when_the_branch_point_is_unknown() {
    let p = adopt_project();
    let wt = p.worktree();
    git(&wt, &["checkout", "-q", "--orphan", "other"]);
    git(&wt, &["rm", "-rfq", "--ignore-unmatch", "."]);
    seed_set(&p.root, "demo", &["branch=other"]);
    outside_commit(&p, &["a.txt"], "first");
    let head = outside_commit(&p, &["b.txt"], "second");
    let got = adopt_refused(&p, &head, "reason=no-merge-base ");
    assert!(!got.contains("unlogged"), "{got}");
}

/// GW-E-011 — a HEAD already logged is not adopted again.
#[test]
fn it_adopt_refuses_a_head_already_logged() {
    let p = adopt_project();
    let sha = outside_commit(&p, &["a.txt"], "outside");
    assert!(adopt_in(&p, &sha).starts_with("commit=done"));
    let got = adopt_in(&p, &sha);
    assert!(
        got.starts_with("commit=refused reason=adopted card=demo.s1 hint="),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
}

/// GW-R-033, S7 — every commit before HEAD must be logged on a card of the run.
#[test]
fn it_adopt_refuses_an_unlogged_earlier_commit() {
    let p = adopt_project();
    let first = outside_commit(&p, &["a.txt"], "first");
    let head = outside_commit(&p, &["b.txt"], "second");
    let line = format!("reason=unlogged sha={first} ");
    adopt_refused(&p, &head, &line);
}

/// GW-R-035, S4 — attribution trailers in the message are refused with an amend hint.
#[test]
fn it_adopt_refuses_attribution_trailers() {
    let p = adopt_project();
    let trailer = format!("{}: A <a@b>", ["Co", "Authored", "By"].join("-"));
    let head = outside_commit(&p, &["a.txt"], &format!("outside\n\n{trailer}"));
    let got = adopt_refused(&p, &head, "reason=trailers ");
    assert!(got.contains("amend"), "{got}");
}

/// GW-R-037 — `--adopt` conflicts with `-m` and `--no-run`; `-m` is required without it.
#[test]
fn it_adopt_conflicts_with_message_and_no_run() {
    let p = adopt_project();
    let wt = p.worktree();
    for (args, want) in [
        (
            &["stage", "commit", "demo.s1", "--adopt", "x", "-m", "y"][..],
            "the argument '--adopt <SHA>' cannot be used with '--message <MESSAGE>'",
        ),
        (
            &["stage", "commit", "--adopt", "x", "--no-run"][..],
            "the argument '--adopt <SHA>' cannot be used with '--no-run'",
        ),
        (
            &["stage", "commit", "demo.s1"][..],
            "the following required arguments were not provided:\n  --message <MESSAGE>",
        ),
    ] {
        let out =
            p.gh.on(Run::new(args))
                .env("CLAUDE_PROJECT_DIR", &p.root)
                .cwd(&wt)
                .output();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(want), "{err}");
        assert_eq!(out.status.code(), Some(2), "{err}");
    }
}

/// A run whose first stage is pushed and done, with the draft PR open: the
/// project and the first push's output.
fn pushed_run() -> (Project, String) {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    p.land("s0", "docs/specs/modbus/requirements.md");
    p.gh.serve(
        &[
            "pr",
            "create",
            "--draft",
            "--head",
            "feat/demo",
            "--base",
            "main",
            "--title",
            "Reconnect dropped Modbus clients",
            "--body-file",
            "-",
        ],
        "https://github.com/o/r/pull/34\n",
    );
    serve(&p.gh, &pr_list("feat/demo"), "[]");
    let first = p.ok(&["pr", "push", "demo"]);
    p.gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":true,"body":"stale"}"#,
    );
    p.gh.serve(&["pr", "edit", "34", "--body-file", "-"], "");
    p.ok(&["board", "move", "demo.s0", "done"]);
    (p, first)
}

/// A diverged run at a new stage commit: the project, the local head and
/// the remote head, both short.
fn diverged_run() -> (Project, String, String) {
    let (p, _) = pushed_run();
    let remote = p.diverge();
    let local = p.land("s1", "src/client.rs");
    (p, local, remote)
}

fn push_text(p: &Project) -> String {
    p.ferrule(&["pr", "push", "demo"]).text()
}

/// Fetches `branch` from origin into the run's worktree and merges
/// `origin/<branch>` with raw git; git's result, unchecked, so a
/// conflicting merge can be asserted by its caller.
fn raw_merge(p: &Project, branch: &str) -> std::process::Output {
    let wt = p.worktree();
    git(&wt, &["fetch", "-q", "origin", branch]);
    git_status(
        &wt,
        &["merge", "-q", "--no-edit", &format!("origin/{branch}")],
    )
}

/// Raw git in `dir` without the success assert: a conflicting rebase exits
/// non-zero.
fn git_status(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// A sibling clone commits `file` on `main` and pushes: the short sha.
fn push_main(p: &Project, file: &str, text: &str) -> String {
    let dir = p.sibling("mover", "main");
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "moved"]);
    git(&dir, &["push", "-q", "origin", "main"]);
    git(&dir, &["rev-parse", "--short", "HEAD"])
}

/// `ferrule run rebase demo <args>` in the run's worktree.
fn rebase(p: &Project, args: &[&str]) -> String {
    rebase_run(p, args).text()
}

fn rebase_run(p: &Project, args: &[&str]) -> Run {
    let mut all = vec!["run", "rebase", "demo"];
    all.extend_from_slice(args);
    p.gh.on(Run::new(all))
        .env("CLAUDE_PROJECT_DIR", &p.root)
        .env("FERRULE_NOW", "2026-10-05T09:00")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_0", "false")
        .cwd(p.worktree())
}

/// A pushed run whose first two stages are done.
fn pushed_s1() -> Project {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let got = push_text(&p);
    assert!(got.starts_with("push=done "), "{got}");
    p.ok(&["board", "move", "demo.s1", "done"]);
    p
}

/// Moves `main` so that it conflicts with stage s1 and starts the rebase.
fn conflicted(p: &Project) {
    push_main(p, "src/client.rs", "base\n");
    let got = rebase(p, &[]);
    assert!(got.starts_with("rebase=conflict paths=1 hint="), "{got}");
    assert!(
        got.contains("GIT_EDITOR=true git rebase --continue"),
        "{got}"
    );
    assert!(got.contains("ferrule run rebase"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
}

fn wt_head(p: &Project) -> String {
    git(&p.worktree(), &["rev-parse", "--short", "HEAD"])
}

/// The log of the run card and both stage cards.
fn cards(p: &Project) -> String {
    ["demo", "demo.s0", "demo.s1"]
        .iter()
        .map(|c| p.ok(&["board", "show", c]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// GW-R-007, GW-R-013 — a diverged branch is refused with both heads and a hint that never forces.
#[test]
fn it_push_refuses_a_diverged_branch() {
    let (p, local, remote) = diverged_run();
    let got = push_text(&p);
    let line = format!("push=refused reason=diverged local={local} remote={remote} hint=");
    assert!(got.starts_with(&line), "{got}");
    assert!(got.contains("outside ferrule"), "{got}");
    assert!(got.contains("rebas"), "{got}");
    assert!(got.contains("ferrule run rebase"), "{got}");
    assert!(got.contains("ferrule run merge"), "{got}");
    assert!(got.contains(&format!("--base {remote}")), "{got}");
    assert!(got.contains(&format!("--onto {remote}")), "{got}");
    assert!(got.contains("never force-push by hand"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
    assert_eq!(p.origin_head("feat/demo"), remote);
}

/// GW-R-154 — the diverged stop's rebase onto the remote head pushes without force.
#[test]
fn it_diverged_rebase_onto_the_remote_head_pushes() {
    let (p, _, remote) = diverged_run();
    assert!(
        push_text(&p).starts_with("push=refused reason=diverged "),
        "refused first"
    );
    let got = rebase(&p, &["--onto", &remote]);
    assert!(got.starts_with("rebase=done "), "{got}");
    assert!(got.contains("mapped=1"), "{got}");
    let head = wt_head(&p);
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={head} checks=fast")),
        "{pushed}"
    );
    assert!(!pushed.contains("forced"), "{pushed}");
    assert!(!pushed.contains("reason=lease"), "{pushed}");
    assert_eq!(p.origin_head("feat/demo"), head);
    let wt = p.worktree();
    assert!(
        git_status(&wt, &["merge-base", "--is-ancestor", &remote, "HEAD"])
            .status
            .success()
    );
}

/// GW-R-156, GA-E-009 — a push whose level selects no step prints `checks=none` and goes on.
#[test]
fn it_push_with_no_push_step_says_checks_none() {
    let (p, _) = pushed_run();
    std::fs::write(
        p.root.join(".ferrule/ferrule.toml"),
        "[[gauntlet.step]]\nname = \"slow\"\ncmd = [\"false\"]\n",
    )
    .unwrap();
    p.land("s1", "src/client.rs");
    let head = wt_head(&p);
    let got = push_text(&p);
    assert!(
        got.starts_with(&format!("push=done sha={head} checks=none")),
        "{got}"
    );
    assert_eq!(p.origin_head("feat/demo"), head);
}

/// GW-R-007 — a branch only behind the remote is diverged too.
#[test]
fn it_push_refuses_a_branch_only_behind_the_remote() {
    let (p, _) = pushed_run();
    let remote = p.diverge();
    let local = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    let got = push_text(&p);
    let line = format!("push=refused reason=diverged local={local} remote={remote} hint=");
    assert!(got.starts_with(&line), "{got}");
}

/// GW-R-036, S1 — an adopted commit gets the push checks and is pushed as a fast-forward.
#[test]
fn it_adopted_commit_pushes_as_a_fast_forward() {
    let (p, _) = pushed_run();
    let wt = p.worktree();
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::write(wt.join("src/client.rs"), "client\n").unwrap();
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-q", "-m", "outside"]);
    let sha = git(&wt, &["rev-parse", "--short", "HEAD"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);

    let refused = p.in_wt(&["stage", "commit", "demo.s1", "-m", "x"]);
    let line = format!("commit=refused reason=nothing-staged head={sha} hint=");
    assert!(refused.starts_with(&line), "{refused}");
    let adopted = p.in_wt(&["stage", "commit", "demo.s1", "--adopt", &sha]);
    assert_eq!(
        adopted,
        format!("commit=done sha={sha} card=demo.s1\nexit=0")
    );
    let diff = p.in_wt(&["run", "diff", "demo", "--path", "src/client.rs"]);
    assert!(diff.contains("src/client.rs"), "{diff}");

    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
    assert!(log.is_file());
    assert_eq!(p.origin_head("feat/demo"), sha);
    assert_eq!(git(&wt, &["log", "-1", "--format=%B"]), "outside");
    assert!(!p.ok(&["board", "show", "demo"]).contains("replan"));
}

/// GW-R-009 — the divergence check runs before the fast checks, so a diverged push runs no fast check.
#[test]
fn it_diverged_push_runs_no_gauntlet() {
    let (p, _, _) = diverged_run();
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=diverged "), "{got}");
    assert!(!log.exists());
}

/// A retry of a diverged push gets the same refusal.
#[test]
fn it_diverged_push_refuses_again_on_retry() {
    let (p, _, _) = diverged_run();
    let first = push_text(&p);
    assert!(
        first.starts_with("push=refused reason=diverged "),
        "{first}"
    );
    assert_eq!(push_text(&p), first);
}

/// GW-R-017, S3 — the diverged refusal's heads feed the blocked stop, which offers no re-plan.
#[test]
fn it_diverged_refusal_feeds_the_blocked_stop() {
    let (p, local, remote) = diverged_run();
    let got = push_text(&p);
    let head = |key: &str| {
        let at = got.find(&format!("{key}=")).unwrap() + key.len() + 1;
        got[at..].split_whitespace().next().unwrap().to_owned()
    };
    let (l, r) = (head("local"), head("remote"));
    assert_eq!((l.as_str(), r.as_str()), (local.as_str(), remote.as_str()));
    let stop = p
        .ferrule(&[
            "prompt", "render", "demo", "blocked", "--local", &l, "--remote", &r,
        ])
        .text();
    assert!(
        stop.contains(&format!("local={local} remote={remote}")),
        "{stop}"
    );
    assert!(!stop.contains("re-plan"), "{stop}");
    assert!(stop.contains("never force-push"), "{stop}");
    assert!(stop.contains("a) rebase through ferrule"), "{stop}");
    assert!(stop.contains("b) merge through ferrule"), "{stop}");
    assert!(
        stop.contains("c) resolved outside ferrule, push again"),
        "{stop}"
    );
    assert!(stop.contains("d) stop"), "{stop}");
}

/// GW-R-152, S3 — merging the refusal's remote head resolves the divergence and the push goes without force.
#[test]
fn it_diverged_merge_of_the_remote_head_pushes() {
    let (p, _, remote) = diverged_run();
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=diverged "), "{got}");
    let got = merge(&p, &["--base", &remote]);
    assert!(got.starts_with("merge=done "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
    assert!(!pushed.contains("forced"), "{pushed}");
}

/// Serves the issue and the PR of `pushed_run` as the host would show them.
fn serve_host(p: &Project) {
    let open = "#12 Reconnect dropped Modbus clients [OPEN]\nhttps://github.com/o/r/issues/12\nby someone\n\nbody\n\n--- 0 comment(s) ---\n";
    p.gh.serve(
        &["issue", "view", "12", "--json", GH_FIELDS],
        &gh_json(open),
    );
    p.gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":true,"body":"x"}"#,
    );
}

/// GW-R-018 — reconcile reports a diverged branch before the host rows.
#[test]
fn it_reconcile_reports_a_diverged_branch() {
    let (p, local, remote) = diverged_run();
    serve_host(&p);
    let out = p.ferrule(&["run", "reconcile", "demo"]).text();
    let row = format!("differ row=diverged feat/demo local={local} remote={remote}\n");
    assert!(out.contains(&row), "{out}");
    let pr = out.find("differ row=pr #").expect(&out);
    assert!(out.find(&row).unwrap() < pr, "{out}");
    assert!(out.ends_with("exit=1"), "{out}");
}

/// GW-R-019 — a remote that cannot be read adds no diverged row.
#[test]
fn it_reconcile_adds_no_row_for_an_unreadable_remote() {
    let (p, _, _) = diverged_run();
    serve_host(&p);
    git(
        &p.root,
        &["remote", "set-url", "origin", "/nonexistent/origin.git"],
    );
    let out = p.ferrule(&["run", "reconcile", "demo"]).text();
    assert!(!out.contains("diverged"), "{out}");
}

/// GW-R-023 — `--local` skips the divergence check.
#[test]
fn it_reconcile_local_skips_the_divergence_check() {
    let (p, _, _) = diverged_run();
    let out = p.ferrule(&["run", "reconcile", "demo", "--local"]).text();
    assert!(!out.contains("diverged"), "{out}");
    assert!(out.contains("reconcile=clean"), "{out}");
}

/// GW-R-021 — the dirty and sha refusals come before the diverged one.
#[test]
fn it_dirty_and_sha_refusals_precede_diverged() {
    let (p, _, _) = diverged_run();
    let wt = p.worktree();
    std::fs::write(wt.join("loose.txt"), "x\n").unwrap();
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=dirty "), "{got}");
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-qm", "outside"]);
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=sha "), "{got}");
}

/// GW-R-010, S6 — a branch missing from the remote is a normal first push.
#[test]
fn it_first_push_runs_the_fast_checks() {
    let (p, first) = pushed_run();
    assert!(first.starts_with("push=done sha="), "{first}");
    assert!(first.contains(" checks=fast pr-body=opened"), "{first}");
    assert!(!first.contains("cached"), "{first}");
    git(
        &p.root,
        &["ls-remote", "--exit-code", "origin", "refs/heads/feat/demo"],
    );
}

/// GW-R-011, S7 — a divergence check that cannot complete lets the fast checks and the push go on.
#[test]
fn it_unreadable_remote_runs_the_gauntlet_and_the_push() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let gone = p.root.parent().unwrap().join("gone.git");
    git(
        &p.root,
        &["remote", "set-url", "origin", gone.to_str().unwrap()],
    );
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=push "), "{got}");
    assert!(log.is_file());
}

/// GW-R-012, S8 — `--no-run` applies the same check and gives the same fields.
#[test]
fn it_push_no_run_refuses_a_diverged_branch() {
    let p = Project::new();
    git(&p.root, &["checkout", "-q", "-b", "feat/x"]);
    git(&p.root, &["push", "-q", "-u", "origin", "feat/x"]);
    let remote = p.diverge_branch("feat/x");
    std::fs::write(p.root.join("mine.txt"), "m\n").unwrap();
    git(&p.root, &["add", "."]);
    git(&p.root, &["commit", "-qm", "mine"]);
    let local = git(&p.root, &["rev-parse", "--short", "HEAD"]);
    let got = p.ferrule(&["pr", "push", "--no-run"]).text();
    let line = format!("push=refused reason=diverged local={local} remote={remote} hint=");
    assert!(got.starts_with(&line), "{got}");
    assert!(!got.contains("reason=push"), "{got}");
    assert_eq!(p.origin_head("feat/x"), remote);
}

/// GW-E-001, GW-E-006 — a remote that moves after the check fails at the push, and the retry is diverged.
#[cfg(unix)]
#[test]
fn it_remote_moving_after_the_check_fails_at_the_push() {
    use std::os::unix::fs::PermissionsExt;
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let sibling = p.sibling("mover", "feat/demo");
    let hook = p.root.join(".git/hooks/pre-push");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\nunset GIT_DIR GIT_WORK_TREE\ncd {dir} || exit 1\necho m >> moved.txt\ngit add moved.txt\ngit -c user.name=t -c user.email=t@t commit -qm moved\ngit push -q origin feat/demo\n",
            dir = sibling.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=push "), "{got}");
    let retry = push_text(&p);
    assert!(
        retry.starts_with("push=refused reason=diverged "),
        "{retry}"
    );
}

/// GW-E-002 — after an outside merge the push refuses with `reason=sha` until the next stage commit.
#[test]
fn it_outside_merge_refuses_until_the_next_stage_commit() {
    let (p, _, _) = diverged_run();
    assert!(raw_merge(&p, "feat/demo").status.success());
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=sha "), "{got}");
    std::fs::write(p.worktree().join("more.txt"), "more\n").unwrap();
    git(&p.worktree(), &["add", "more.txt"]);
    let done = p.in_wt(&["stage", "commit", "demo.s1", "-m", "more"]);
    assert!(done.starts_with("commit=done sha="), "{done}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
}

/// The refusal line's `mismatch=` field: the text up to ` hint=`.
fn mismatch_of(got: &str) -> String {
    let at = got.find("mismatch=").unwrap() + "mismatch=".len();
    got[at..].split(" hint=").next().unwrap().to_owned()
}

/// The sha stop rendered for `why`.
fn sha_stop(p: &Project, why: &str) -> String {
    p.ferrule(&["prompt", "render", "demo", "blocked", "--mismatch", why])
        .text()
}

/// GW-R-083, GW-R-084, GW-R-087, GW-R-089, GW-R-151, S1 — after an outside merge with a stage left the sha stop offers continue, and that stage's commit pushes.
#[test]
fn it_sha_refusal_after_an_outside_merge_offers_continue() {
    let (p, _, _) = diverged_run();
    assert!(raw_merge(&p, "feat/demo").status.success());
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=sha "), "{got}");
    let why = mismatch_of(&got);
    let stop = sha_stop(&p, &why);
    assert!(stop.contains(&format!("mismatch={why}")), "{stop}");
    assert!(stop.contains("a) continue with the next stage"), "{stop}");
    assert!(stop.contains("ferrule run merge demo"), "{stop}");
    assert!(
        stop.contains("b) fixed outside ferrule, push again"),
        "{stop}"
    );
    assert!(stop.contains("c) stop"), "{stop}");
    assert!(!stop.contains("re-plan"), "{stop}");
    assert_eq!(push_text(&p), got);
    std::fs::write(p.worktree().join("src/tab.rs"), "tab\n").unwrap();
    git(&p.worktree(), &["add", "src/tab.rs"]);
    let done = p.in_wt(&["stage", "commit", "demo.s1", "-m", "tab"]);
    assert!(done.starts_with("commit=done sha="), "{done}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
}

/// GW-R-084, GW-R-085, S2 — with no stage left the sha stop offers push again and stop, and push again returns the same refusal.
#[test]
fn it_sha_stop_with_no_stage_left_offers_push_again_and_stop() {
    let (p, _, _) = diverged_run();
    assert!(raw_merge(&p, "feat/demo").status.success());
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=sha "), "{got}");
    seed_log(&p.root, "2026-10-05T09:00", "demo.s2", &["commit=abc1234"]);
    let why = mismatch_of(&got);
    let stop = sha_stop(&p, &why);
    assert!(!stop.contains("a)"), "{stop}");
    assert!(
        stop.contains("b) fixed outside ferrule, push again"),
        "{stop}"
    );
    assert!(stop.contains("c) stop"), "{stop}");
    assert!(
        stop.contains("stays refused until a stage commit"),
        "{stop}"
    );
    let again = push_text(&p);
    assert!(again.starts_with("push=refused reason=sha "), "{again}");
    assert_eq!(sha_stop(&p, &mismatch_of(&again)), stop);
}

/// S3 — a hand commit on a stage commit refuses with `reason=sha` and feeds the sha stop, which offers no re-plan.
#[test]
fn it_hand_commit_refusal_feeds_the_sha_stop() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let wt = p.worktree();
    std::fs::write(wt.join("hand.txt"), "x\n").unwrap();
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-qm", "outside"]);
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=sha "), "{got}");
    let stop = sha_stop(&p, &mismatch_of(&got));
    assert!(
        stop.contains("b) fixed outside ferrule, push again"),
        "{stop}"
    );
    assert!(!stop.contains("re-plan"), "{stop}");
}

#[test]
fn it_pr_open_adopts_the_branch_pr_a_crash_left() {
    let p = Project::new();
    let gh = &p.gh;
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(&p.root, "demo", &["issue=12", "branch=feat/demo"]);
    gh.serve(
        &[
            "pr",
            "create",
            "--draft",
            "--head",
            "feat/demo",
            "--base",
            "main",
            "--title",
            "Reconnect dropped Modbus clients",
            "--body-file",
            "-",
        ],
        "https://github.com/o/r/pull/34\n",
    );
    serve(gh, &pr_list("feat/demo"), "[]");
    assert_eq!(p.ok(&["pr", "open", "demo"]), "pr=34 state=draft");
    // A crash before the card recorded it: the PR exists, the card has
    // none. The rerun adopts the branch's open PR and opens none.
    p.ok(&["board", "set", "demo", "pr="]);
    serve(gh, &pr_list("feat/demo"), r#"[{"number":34}]"#);
    gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        r#"{"state":"OPEN","isDraft":true,"body":"stale"}"#,
    );
    gh.serve(&["pr", "edit", "34", "--body-file", "-"], "");
    assert_eq!(p.ok(&["pr", "open", "demo"]), "pr=34 state=draft");
    assert_eq!(p.field("demo", "pr"), "34");
    let log = gh.log();
    assert_eq!(log.matches("pr create").count(), 1, "{log}");
    assert!(log.contains("pr edit 34 --body-file -"), "{log}");
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches("pr=draft").count(), 1, "{shown}");
}

#[test]
fn it_issue_post_retries_post_only_what_is_missing() {
    let p = Project::new();
    let gh = &p.gh;
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(&p.root, "demo", &["issue=12", "kind=slice", "epic=70"]);

    // A title with qualifier-like words: searched as one phrase, adopted
    // only on an exact match.
    let title = "Add -v and is:closed modes";
    std::fs::write(
        p.run_dir().join("follow-up-2.md"),
        format!("# {title}\n\n## Goal\nx\n"),
    )
    .unwrap();
    serve(
        gh,
        &find(title),
        &format!(r#"[{{"number":50,"title":"{title} too"}},{{"number":51,"title":"{title}"}}]"#),
    );
    serve(gh, &edit_issue("51", title), "");
    adopted_issue(gh, "51");
    serve_links(gh, "12");
    serve_mutation(gh, RELATES, 51, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--follow-up", "2"]),
        "issue=51 action=adopted"
    );
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--follow-up", "2"]),
        "issue=51 action=recorded"
    );
    assert_eq!(gh.log().matches("issue list").count(), 1);

    // The comment fails, nothing is logged: the rerun posts it once, a
    // third run nothing.
    std::fs::write(
        p.run_dir().join("issue-comment.md"),
        "MB-R-161 now retries forever.\n",
    )
    .unwrap();
    no_comments(gh, "12");
    let failed = p.ferrule(&["issue", "post", "demo", "--comment"]).text();
    assert!(failed.ends_with("exit=1"), "{failed}");
    gh.serve(&["issue", "comment", "12", "--body-file", "-"], "");
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--comment"]),
        "issue=12 action=commented"
    );
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--comment"]),
        "issue=12 action=recorded"
    );
    let log = gh.log();
    assert_eq!(log.matches("issue comment 12").count(), 2, "{log}");
    assert!(!log.contains("issue comment 70"), "{log}");
    // A new comment text is posted again.
    std::fs::write(p.run_dir().join("issue-comment.md"), "MB-R-162 too.\n").unwrap();
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--comment"]),
        "issue=12 action=commented"
    );
    assert_eq!(gh.log().matches("issue comment 12").count(), 3);
}

const RELATES: &str = "mutation($issue: ID!, $other: ID!) { addRelatesTo(input: {issueId: $issue, relatedIssueId: $other}) { clientMutationId } }";
const SUB_ISSUE: &str = "mutation($issue: ID!, $other: ID!) { addSubIssue(input: {issueId: $other, subIssueId: $issue}) { clientMutationId } }";
const BLOCK: &str = "mutation($issue: ID!, $other: ID!) { addBlockedBy(input: {issueId: $issue, blockingIssueId: $other}) { clientMutationId } }";
const MILESTONES: &str = "repos/{owner}/{repo}/milestones";

/// The `lb` epic run with its artifacts and `fields` on the card.
fn epic_project(fields: &[&str]) -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "lb"]);
    let dir = p.root.join(".ferrule/runs/lb");
    for e in std::fs::read_dir(fixtures().join("board/artifacts/lb")).unwrap() {
        let e = e.unwrap();
        std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
    }
    let mut all = vec!["kind=epic"];
    all.extend_from_slice(fields);
    seed_set(&p.root, "lb", &all);
    p
}

fn milestone_json(n: u64, title: &str, description: &str) -> String {
    format!(
        r#"{{"number":{n},"title":"{title}","description":{},"state":"open"}}"#,
        serde_json::json!(description)
    )
}

const EPIC: &str = "Load balancing core";

fn serve_list_all(gh: &FakeGh, json: &str) {
    gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            &format!("{MILESTONES}?state=all&per_page=100"),
        ],
        json,
    );
}

fn create_milestone_args() -> [&'static str; 6] {
    ["api", "-X", "POST", MILESTONES, "--input", "-"]
}

fn serve_get_milestone(gh: &FakeGh, n: u64) {
    gh.serve(
        &["api", &format!("{MILESTONES}/{n}")],
        &milestone_json(n, EPIC, "brief"),
    );
}

fn serve_milestone_issues(gh: &FakeGh, open: &str) {
    gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            "repos/{owner}/{repo}/issues?milestone=4&state=open&per_page=100",
        ],
        open,
    );
}

/// The create call of slice issue `title`, answering issue `n`.
fn serve_slice_create(gh: &FakeGh, title: &str, n: u64) {
    gh.serve(
        &[
            "issue",
            "create",
            "--title",
            title,
            "--body-file",
            "-",
            "--milestone",
            EPIC,
        ],
        &format!("https://github.com/o/r/issues/{n}\n"),
    );
}

/// The call writing `mutation` between `issue` and `other`.
fn mutation_args(mutation: &str, issue: u64, other: u64) -> Vec<String> {
    vec![
        "api".into(),
        "graphql".into(),
        "-f".into(),
        format!("issue=I{issue}"),
        "-f".into(),
        format!("other=I{other}"),
        "-f".into(),
        format!("query={mutation}"),
    ]
}

/// The call making `issue` blocked by `blocker`.
fn block_args(issue: u64, blocker: u64) -> Vec<String> {
    mutation_args(BLOCK, issue, blocker)
}

fn serve_mutation(gh: &FakeGh, mutation: &str, issue: u64, other: u64) {
    serve(gh, &mutation_args(mutation, issue, other), "{}");
}

/// Every label of `have` is on the repository: no label is created.
fn serve_labels(gh: &FakeGh, have: &[&str]) {
    let names: Vec<String> = have
        .iter()
        .map(|l| format!(r#"{{"name":"{l}"}}"#))
        .collect();
    gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            "repos/{owner}/{repo}/labels?per_page=100",
        ],
        &format!("[[{}]]", names.join(",")),
    );
}

/// S1, RU-R-013, RU-R-016, RU-R-023 — an epic files a milestone and no issue; its slices go
/// inside it, the second blocked by the first.
#[test]
fn it_epic_files_a_milestone_and_its_slices() {
    let p = epic_project(&[]);
    let gh = &p.gh;
    serve_list_all(gh, "[[]]");
    gh.serve(&create_milestone_args(), &milestone_json(4, EPIC, "brief"));
    assert_eq!(p.ok(&["issue", "post", "lb"]), "milestone=4 action=created");
    assert_eq!(p.field("lb", "milestone"), "4");
    assert_eq!(p.field("lb", "issue"), "");
    assert!(!gh.log().contains("issue create"), "{}", gh.log());

    serve_get_milestone(gh, 4);
    serve_milestone_issues(gh, "[[]]");
    serve_slice_create(gh, "Walking skeleton", 71);
    serve_slice_create(gh, "Batteries", 72);
    serve_graph(gh, "71", &[], None, &[]);
    serve_graph(gh, "72", &[], None, &[]);
    serve_mutation(gh, BLOCK, 72, 71);
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "1"]),
        "issue=71 action=created"
    );
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "2"]),
        "issue=72 action=created"
    );
    assert_eq!(p.field("lb", "slices"), "[71, 72]");
    let log = gh.log();
    assert!(log.contains("--milestone Load balancing core"), "{log}");
    assert!(log.contains("issue=I72 -f other=I71"), "{log}");
}

/// S2, RU-R-019 — an epic on an existing issue closes it with a link to the milestone, edits
/// nothing and keeps the issue on the card.
#[test]
fn it_epic_on_an_issue_closes_it_with_a_link() {
    let p = epic_project(&["named-issue=7"]);
    let gh = &p.gh;
    serve_list_all(gh, "[[]]");
    gh.serve(&create_milestone_args(), &milestone_json(4, EPIC, "brief"));
    serve_graph(gh, "7", &[], None, &[]);
    no_comments(gh, "7");
    gh.serve(
        &[
            "issue",
            "close",
            "7",
            "--comment",
            "Moved to https://github.com/o/r/milestone/4.\n",
        ],
        "",
    );
    assert_eq!(p.ok(&["issue", "post", "lb"]), "milestone=4 action=created");
    assert_eq!(p.field("lb", "issue"), "7");
    let log = gh.log();
    assert!(
        log.contains("issue close 7 --comment Moved to https://github.com/o/r/milestone/4."),
        "{log}"
    );
    assert!(!log.contains("issue edit"), "{log}");
}

/// S9, RU-R-030 — a slice whose blocker write failed is recorded at once, so a rerun inside the
/// host's list lag (the milestone's issue list still empty) writes the blocker and files no
/// second issue.
#[test]
fn it_epic_rerun_after_a_failed_relationship_adds_only_it() {
    let p = epic_project(&["milestone=4"]);
    let gh = &p.gh;
    serve_get_milestone(gh, 4);
    serve_milestone_issues(gh, "[[]]");
    serve_slice_create(gh, "Walking skeleton", 71);
    serve_slice_create(gh, "Batteries", 72);
    serve_graph(gh, "71", &[], None, &[]);
    serve_graph(gh, "72", &[], None, &[]);
    p.ok(&["issue", "post", "lb", "--slice", "1"]);
    let block = block_args(72, 71);
    let block: Vec<&str> = block.iter().map(String::as_str).collect();
    gh.serve_err(&block, "boom", 1);
    let failed = p.ferrule(&["issue", "post", "lb", "--slice", "2"]).text();
    assert!(failed.ends_with("exit=1"), "{failed}");
    assert_eq!(
        p.field("lb", "slices"),
        "[71, 72]",
        "the issue is recorded once created"
    );
    // The milestone's list still answers nothing: only the card knows issue 72.
    gh.clear(&block);
    gh.serve(&block, "{}");
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "2"]),
        "issue=72 action=recorded"
    );
    assert_eq!(p.field("lb", "slices"), "[71, 72]");
    let log = gh.log();
    assert_eq!(
        log.matches("issue create --title Batteries").count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("issue=I72 -f other=I71").count(), 2, "{log}");
    assert!(!log.contains("issue edit"), "{log}");
}

/// RU-E-006 — a closed milestone of the epic's title refuses, writing nothing.
#[test]
fn it_epic_refuses_a_closed_milestone() {
    let p = epic_project(&[]);
    let gh = &p.gh;
    let closed = milestone_json(4, EPIC, "x").replace("\"open\"", "\"closed\"");
    serve_list_all(gh, &format!("[[{closed}]]"));
    let got = p.ferrule(&["issue", "post", "lb"]).text();
    assert!(
        got.starts_with("post=refused reason=milestone-closed milestone=4 hint="),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
    assert_eq!(p.field("lb", "milestone"), "");
}

/// RU-E-010 — a description GitHub answers with a 422 refuses with its length, on a create
/// and on an update.
#[test]
fn it_epic_refuses_a_description_the_host_rejects() {
    let p = epic_project(&[]);
    let gh = &p.gh;
    serve_list_all(gh, "[[]]");
    gh.serve_err(
        &create_milestone_args(),
        "gh: Validation Failed (HTTP 422)",
        1,
    );
    let got = p.ferrule(&["issue", "post", "lb"]).text();
    assert!(
        got.starts_with("post=refused reason=rejected length="),
        "{got}"
    );
    assert!(got.contains("HTTP 422"), "{got}");
    assert!(got.contains("hint="), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
    serve_list_all(gh, &format!("[[{}]]", milestone_json(4, EPIC, "old")));
    gh.serve_err(
        &[
            "api",
            "-X",
            "PATCH",
            &format!("{MILESTONES}/4"),
            "--input",
            "-",
        ],
        "gh: Validation Failed (HTTP 422)",
        1,
    );
    let got = p.ferrule(&["issue", "post", "lb"]).text();
    assert!(
        got.starts_with("post=refused reason=rejected length="),
        "{got}"
    );
}

/// RU-R-022 — slices keep the position they were filed at; a slice whose dependency is not
/// filed refuses and writes nothing.
#[test]
fn it_slices_keep_their_position() {
    let p = epic_project(&["milestone=4"]);
    let gh = &p.gh;
    let slices = p.root.join(".ferrule/runs/lb/slices.md");
    let text = std::fs::read_to_string(&slices).unwrap();
    std::fs::write(
        &slices,
        text.replace("Depends on: 1\n", "Depends on: none\n"),
    )
    .unwrap();
    serve_get_milestone(gh, 4);
    serve_milestone_issues(gh, "[[]]");
    serve_slice_create(gh, "Walking skeleton", 71);
    serve_slice_create(gh, "Batteries", 72);
    serve_graph(gh, "71", &[], None, &[]);
    serve_graph(gh, "72", &[], None, &[]);
    let early = p.ferrule(&["issue", "post", "lb", "--slice", "3"]).text();
    assert!(
        early.starts_with("post=refused reason=no-slice slice=1 "),
        "{early}"
    );
    assert_eq!(p.field("lb", "slices"), "");
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "2"]),
        "issue=72 action=created"
    );
    assert_eq!(p.field("lb", "slices"), "[-, 72]");
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "1"]),
        "issue=71 action=created"
    );
    assert_eq!(p.field("lb", "slices"), "[71, 72]");
    assert_eq!(
        p.ok(&["issue", "post", "lb", "--slice", "2"]),
        "issue=72 action=recorded"
    );
    let epic = p.ok(&["issue", "body", "lb"]);
    assert!(!epic.contains("## Slices"), "{epic}");
    let body3 = p.ok(&["issue", "body", "lb", "--slice", "3"]);
    assert!(!body3.contains("Depends on"), "{body3}");
    assert!(body3.starts_with("# Nested groups\n"), "{body3}");
    let zero = p.ferrule(&["issue", "post", "lb", "--slice", "0"]).output();
    assert_eq!(zero.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&zero.stdout).starts_with("post=refused reason=no-slice slice=0 "),
        "{}",
        String::from_utf8_lossy(&zero.stdout)
    );
    assert_eq!(p.field("lb", "slices"), "[71, 72]");
}

/// The command lists the open milestones, one `#<n> <title>` each.
#[test]
fn it_issue_milestones_lists_open() {
    let p = Project::new();
    p.gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            &format!("{MILESTONES}?state=open&per_page=100"),
        ],
        &format!(
            "[[{},{}]]",
            milestone_json(4, EPIC, "a"),
            milestone_json(5, "Load balancing edge", "b")
        ),
    );
    assert_eq!(
        p.ok(&["issue", "milestones"]),
        "#4 Load balancing core\n#5 Load balancing edge"
    );
}

/// `--view <n>` prints the milestone's description.
#[test]
fn it_issue_milestones_view_prints_the_description() {
    let p = Project::new();
    serve_get_milestone(&p.gh, 4);
    assert_eq!(p.ok(&["issue", "milestones", "--view", "4"]), "brief");
}

/// A tracker without milestones gets the prose form of a body, and a config that does not
/// load is no reason to fail the read.
#[test]
fn it_issue_body_is_prose_without_milestones() {
    let p = epic_project(&[]);
    let settings = p.root.join(".ferrule/ferrule.toml");
    let kept = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, "[backend]\ntracker = \"jira\"\n").unwrap();
    seed_set(&p.root, "lb", &["slices=[71, 72]"]);
    let got = p.ok(&["issue", "body", "lb", "--slice", "2"]);
    assert!(
        got.starts_with("# Load balancing core: Batteries\n"),
        "{got}"
    );
    assert!(got.contains("**Part of epic**"), "{got}");
    std::fs::write(&settings, "[backend\n").unwrap();
    let got = p.ferrule(&["issue", "body", "lb", "--slice", "2"]).text();
    assert!(got.ends_with("exit=0"), "{got}");
    std::fs::write(&settings, kept).unwrap();
}

const JIRA_CREDENTIALS: &str = r#"{"baseUrl":"http://jira.test","email":"a@b.c","apiToken":"t"}"#;

/// Makes Jira the tracker of `p`.
fn use_jira(p: &Project) {
    std::fs::write(
        p.root.join(".ferrule/ferrule.toml"),
        "[backend]\ntracker = \"jira\"\n",
    )
    .unwrap();
}

/// Jira answers for issue `key`, its description the one paragraph of
/// `content`, without comments.
fn serve_jira_issue(gh: &FakeGh, key: &str, content: &serde_json::Value) {
    let blocks = serde_json::json!([{"type": "paragraph", "content": content}]);
    serve_jira_doc(gh, key, &blocks);
}

/// Jira answers for issue `key`, its description the document of `blocks`,
/// without comments.
fn serve_jira_doc(gh: &FakeGh, key: &str, blocks: &serde_json::Value) {
    let issue = serde_json::json!({
        "key": key,
        "fields": {
            "summary": "Retry",
            "status": {"name": "To Do", "statusCategory": {"key": "new"}},
            "reporter": {"displayName": "Ann"},
            "description": {
                "type": "doc",
                "version": 1,
                "content": blocks,
            },
        },
    });
    let base = format!("http://jira.test/rest/api/3/issue/{key}");
    gh.serve_url(
        &format!("{base}?fields=summary,status,reporter,description"),
        &issue.to_string(),
    );
    gh.serve_url(
        &format!("{base}/comment?orderBy=created&startAt=0&maxResults=100"),
        r#"{"comments":[],"total":0}"#,
    );
}

fn jira_text(text: &str) -> serde_json::Value {
    serde_json::json!({"type": "text", "text": text})
}

fn jira_init(p: &Project, slug: &str) -> String {
    p.ferrule(&["run", "init", slug, "--issue", "KEY-2"])
        .env("FERRULE_JIRA_CREDENTIALS", JIRA_CREDENTIALS)
        .text()
}

/// S9, RU-R-079, RU-E-041 — a Jira issue naming its epic by key starts a slice
/// run of that epic, whether the line carries its marks as text or Jira holds
/// them as bold type and returns none.
#[test]
fn it_init_on_a_jira_issue_is_a_slice_of_its_epic() {
    let p = Project::new();
    use_jira(&p);
    serve_jira_issue(&p.gh, "KEY-1", &serde_json::json!([jira_text("The epic.")]));
    let literal = "**Part of epic** KEY-1 · **Slice** 1 of 3 · **Depends on** none";
    let strong = |text: &str| serde_json::json!({"type": "text", "text": text, "marks": [{"type": "strong"}]});
    let bold = serde_json::json!([
        strong("Part of epic"),
        jira_text(" KEY-1 · "),
        strong("Slice"),
        jira_text(" 1 of 3 · "),
        strong("Depends on"),
        jira_text(" none"),
    ]);
    for (slug, content, line) in [
        ("sl", serde_json::json!([jira_text(literal)]), literal),
        (
            "sm",
            bold,
            "Part of epic KEY-1 · Slice 1 of 3 · Depends on none",
        ),
    ] {
        serve_jira_issue(&p.gh, "KEY-2", &content);
        assert_eq!(
            jira_init(&p, slug),
            format!("init=done slug={slug} kind=slice epic=KEY-1\nexit=0")
        );
        assert_eq!(p.field(slug, "kind"), "slice");
        assert_eq!(p.field(slug, "epic"), "KEY-1");
        let path = p
            .root
            .join(".ferrule/runs")
            .join(slug)
            .join("slice-line.md");
        assert_eq!(std::fs::read_to_string(path).unwrap(), format!("{line}\n"));
    }
}

/// RU-E-042 — a link preview that leads to another Jira site names no epic, so
/// the run starts as a plain run.
#[test]
fn it_init_on_a_jira_link_preview_runs_plain() {
    let p = Project::new();
    use_jira(&p);
    serve_jira_issue(
        &p.gh,
        "KEY-2",
        &preview_line("http://other.test/browse/KEY-1"),
    );
    assert_eq!(jira_init(&p, "sl"), "init=done slug=sl\nexit=0");
    let card = p.ok(&["board", "show", "sl"]);
    assert!(!card.contains("kind:"), "{card}");
}

/// A slice line whose epic is a link preview of `url`.
fn preview_line(url: &str) -> serde_json::Value {
    serde_json::json!([
        jira_text("**Part of epic** "),
        {"type": "inlineCard", "attrs": {"url": url}},
        jira_text(" · **Slice** 1 of 3 · **Depends on** none"),
    ])
}

/// RU-R-083 — a link preview of an issue on the same site names the epic.
#[test]
fn it_init_on_a_jira_link_preview_is_a_slice() {
    let p = Project::new();
    use_jira(&p);
    serve_jira_issue(&p.gh, "KEY-1", &serde_json::json!([jira_text("The epic.")]));
    serve_jira_issue(
        &p.gh,
        "KEY-2",
        &preview_line("http://jira.test/browse/KEY-1"),
    );
    assert_eq!(
        jira_init(&p, "sl"),
        "init=done slug=sl kind=slice epic=KEY-1\nexit=0"
    );
    assert_eq!(
        std::fs::read_to_string(p.root.join(".ferrule/runs/sl/slice-line.md")).unwrap(),
        "**Part of epic** KEY-1 · **Slice** 1 of 3 · **Depends on** none\n"
    );
}

fn jira_heading(text: &str) -> serde_json::Value {
    serde_json::json!({"type": "heading", "attrs": {"level": 2}, "content": [jira_text(text)]})
}

fn jira_paragraph(text: &str) -> serde_json::Value {
    serde_json::json!({"type": "paragraph", "content": [jira_text(text)]})
}

/// RU-R-082 — the headings of a Jira epic reach the slice run's `epic.md`.
#[test]
fn it_a_jira_slice_run_holds_its_epics_spec() {
    let p = Project::new();
    use_jira(&p);
    serve_jira_doc(
        &p.gh,
        "KEY-1",
        &serde_json::json!([
            jira_heading("Goal"),
            jira_paragraph("The aim."),
            jira_heading("Requirements"),
            jira_paragraph("The need."),
            jira_heading("Scenarios"),
            jira_paragraph("The flow."),
        ]),
    );
    serve_jira_issue(
        &p.gh,
        "KEY-2",
        &serde_json::json!([jira_text("**Part of epic** KEY-1")]),
    );
    jira_init(&p, "sl");
    let epic = std::fs::read_to_string(p.root.join(".ferrule/runs/sl/epic.md")).unwrap();
    assert!(epic.contains("## Requirements\nThe need."), "{epic}");
    assert!(epic.contains("## Scenarios\nThe flow."), "{epic}");
    assert!(!epic.contains("## Goal"), "{epic}");
}

/// RU-R-085, RU-R-088 — a hand-written Jira issue with a scenarios heading stays the
/// run's request.
#[test]
fn it_init_keeps_the_text_of_a_jira_issue_with_scenarios() {
    let p = Project::new();
    use_jira(&p);
    serve_jira_doc(
        &p.gh,
        "KEY-2",
        &serde_json::json!([
            jira_heading("Goal"),
            jira_paragraph("The aim."),
            jira_heading("Scenarios"),
            jira_paragraph("The flow."),
        ]),
    );
    jira_init(&p, "sl");
    let request = std::fs::read_to_string(p.root.join(".ferrule/runs/sl/request.md")).unwrap();
    for text in ["## Goal", "The aim.", "## Scenarios", "The flow."] {
        assert!(request.contains(text), "{text}: {request}");
    }
    assert!(!p.root.join(".ferrule/runs/sl/issue-spec.md").exists());
}

/// RU-E-043 — Jira returns a numbered scenario item without its bold marks,
/// which still marks ferrule's own body.
#[test]
fn it_init_takes_no_request_from_a_ferrule_issue_on_jira() {
    let p = Project::new();
    use_jira(&p);
    let item = serde_json::json!({"type": "paragraph", "content": [
        {"type": "text", "text": "S1", "marks": [{"type": "strong"}]},
        jira_text(" — Restart"),
    ]});
    serve_jira_doc(
        &p.gh,
        "KEY-2",
        &serde_json::json!([
            jira_heading("Goal"),
            jira_paragraph("The aim."),
            jira_heading("Scenarios"),
            {"type": "bulletList", "content": [{"type": "listItem", "content": [item]}]},
        ]),
    );
    jira_init(&p, "sl");
    let dir = p.root.join(".ferrule/runs/sl");
    assert!(!dir.join("request.md").exists());
    let spec = std::fs::read_to_string(dir.join("issue-spec.md")).unwrap();
    assert!(spec.contains("- S1 — Restart"), "{spec}");
}

/// S10, RU-R-081 — on a Jira epic, a slice's text names the epic by its bare key.
#[test]
fn it_issue_body_names_a_jira_epic_by_its_key() {
    let p = epic_project(&[]);
    use_jira(&p);
    seed_set(&p.root, "lb", &["issue=KEY-1"]);
    let got = p.ok(&["issue", "body", "lb", "--slice", "1"]);
    assert!(
        got.lines()
            .any(|l| l.starts_with("**Part of epic** KEY-1 ·")),
        "{got}"
    );
}

/// The demo run as a slice run of epic 70 on issue 12 and milestone 4.
fn slice_run() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(
        &p.root,
        "demo",
        &["issue=12", "kind=slice", "epic=70", "milestone=4"],
    );
    p
}

fn serve_milestone_issues_of(gh: &FakeGh, m: u64, open: &str) {
    gh.serve(
        &[
            "api",
            "--paginate",
            "--slurp",
            &format!("repos/{{owner}}/{{repo}}/issues?milestone={m}&state=open&per_page=100"),
        ],
        open,
    );
}

fn serve_login(gh: &FakeGh) {
    gh.serve(&["api", "user", "--jq", ".login"], "ann\n");
}

fn patch_args() -> [&'static str; 6] {
    [
        "api",
        "-X",
        "PATCH",
        "repos/{owner}/{repo}/milestones/4",
        "--input",
        "-",
    ]
}

const FOLLOW_GOAL: &str = "## Goal\nBoth Modbus clients retry with the same backoff.\n";
const FOLLOW_TITLE: &str = "Share the backoff helper with the RTU client";

/// The follow-up draft with `lines` above its body.
fn follow_up_draft(p: &Project, lines: &str) {
    std::fs::write(
        p.run_dir().join("follow-up-1.md"),
        format!("# {FOLLOW_TITLE}\n\n{lines}{FOLLOW_GOAL}"),
    )
    .unwrap();
}

/// The create call of the follow-up, filed as issue 40.
fn serve_follow_up_create(gh: &FakeGh, extra: &[&str]) {
    let mut args = vec![
        "issue",
        "create",
        "--title",
        FOLLOW_TITLE,
        "--body-file",
        "-",
    ];
    args.extend_from_slice(extra);
    args.extend(["--label", "area:modbus"]);
    gh.serve(&args, "https://github.com/o/r/issues/40\n");
}

/// S4, RU-R-020, RU-E-005, RU-E-011 — a kept change edits the milestone description once its
/// old text is found, and refuses without a write when it is not.
#[test]
fn it_kept_change_updates_the_milestone() {
    let p = slice_run();
    let gh = &p.gh;
    std::fs::write(p.run_dir().join("issue-comment.md"), "MB-R-161 kept.\n").unwrap();
    std::fs::write(
        p.run_dir().join("milestone-change.md"),
        "Decision: keep retries\nSummary: retries stay\n\n@@ old\nold text\n@@ new\nnew text\n@@ end\n",
    )
    .unwrap();
    gh.serve(&["issue", "comment", "12", "--body-file", "-"], "");
    no_comments(gh, "12");
    serve_links(gh, "12");
    serve_login(gh);
    gh.serve(
        &["api", "repos/{owner}/{repo}/milestones/4"],
        &milestone_json(4, EPIC, "Goal\nsomething else\n"),
    );
    let stale = p.ferrule(&["issue", "post", "demo", "--comment"]).text();
    assert!(
        stale.starts_with("post=refused reason=milestone-stale hint="),
        "{stale}"
    );
    assert!(stale.ends_with("exit=1"), "{stale}");
    assert!(!gh.log().contains("-X PATCH"), "{}", gh.log());
    assert!(!gh.log().contains("issue comment 12"), "{}", gh.log());
    gh.serve(
        &["api", "repos/{owner}/{repo}/milestones/4"],
        &milestone_json(4, EPIC, "Goal\nold text\n"),
    );
    gh.serve(&patch_args(), "{}");
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--comment"]),
        "issue=12 action=commented\nmilestone=4 action=edited"
    );
    let log = gh.log();
    assert_eq!(log.matches("-X PATCH").count(), 1, "{log}");
    assert_eq!(log.matches("issue comment 12").count(), 1, "{log}");
    let at = |s: &str| log.rfind(s).unwrap();
    assert!(at("milestones/4\n") < at("api user"), "{log}");
    assert!(at("api user") < at("-X PATCH"), "{log}");
    assert!(at("-X PATCH") < at("issue comment 12"), "{log}");
}

/// RU-E-034 — a comment post on a slice run without milestone-change.md is refused and posts
/// nothing.
#[test]
fn it_comment_without_milestone_change_posts_nothing() {
    let p = slice_run();
    let gh = &p.gh;
    std::fs::write(p.run_dir().join("issue-comment.md"), "Kept.\n").unwrap();
    no_comments(gh, "12");
    gh.serve(&["issue", "comment", "12", "--body-file", "-"], "");
    let out = p.ferrule(&["issue", "post", "demo", "--comment"]).text();
    assert!(
        out.starts_with("post=refused reason=missing file=milestone-change.md hint="),
        "{out}"
    );
    assert!(out.ends_with("exit=1"), "{out}");
    let log = gh.log();
    assert!(!log.contains("issue comment"), "{log}");
    assert!(!log.contains("-X PATCH"), "{log}");
}

/// S5, RU-R-025, RU-R-026 — a split-off of a slice run is filed in its milestone and made a
/// child of the run's issue.
#[test]
fn it_split_of_a_slice_files_in_its_milestone() {
    let p = slice_run();
    let gh = &p.gh;
    serve_get_milestone(gh, 4);
    serve_milestone_issues(gh, "[[]]");
    serve_labels(gh, &["area:modbus"]);
    gh.serve(
        &[
            "issue",
            "create",
            "--title",
            "RTU clients reconnect",
            "--body-file",
            "-",
            "--milestone",
            EPIC,
            "--label",
            "area:modbus",
        ],
        "https://github.com/o/r/issues/56\n",
    );
    serve_graph(gh, "56", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, SUB_ISSUE, 56, 12);
    serve_login(gh);
    gh.serve(&patch_args(), "{}");
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--split"]),
        "issue=56 action=created"
    );
    assert_eq!(p.field("demo", "split"), "[56]");
    let log = gh.log();
    assert!(log.contains("--milestone Load balancing core"), "{log}");
    assert!(log.contains("issue=I56 -f other=I12"), "{log}");
    assert_eq!(log.matches("-X PATCH").count(), 1, "{log}");
}

/// S6, RU-R-028 — a follow-up whose draft names the run's milestone is filed in it and related
/// to the run's issue.
#[test]
fn it_follow_up_fits_the_runs_milestone() {
    let p = slice_run();
    let gh = &p.gh;
    follow_up_draft(&p, &format!("Milestone: {EPIC}\nAreas: modbus\n"));
    serve_list_all(gh, &format!("[[{}]]", milestone_json(4, EPIC, "brief")));
    serve_milestone_issues(gh, "[[]]");
    serve_labels(gh, &["area:modbus"]);
    serve_follow_up_create(gh, &["--milestone", EPIC]);
    serve_graph(gh, "40", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, RELATES, 40, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--follow-up", "1"]),
        "issue=40 action=created"
    );
    let log = gh.log();
    assert!(log.contains("--milestone Load balancing core"), "{log}");
    assert!(log.contains("issue=I40 -f other=I12"), "{log}");
}

/// S7, RU-R-039 — a follow-up whose draft names another open milestone is filed there.
#[test]
fn it_follow_up_fits_another_milestone() {
    let p = slice_run();
    let gh = &p.gh;
    follow_up_draft(&p, "Milestone: Other work\nAreas: modbus\n");
    let other = milestone_json(5, "Other work", "x");
    serve_list_all(
        gh,
        &format!("[[{},{other}]]", milestone_json(4, EPIC, "brief")),
    );
    serve_milestone_issues_of(gh, 5, "[[]]");
    serve_labels(gh, &["area:modbus"]);
    serve_follow_up_create(gh, &["--milestone", "Other work"]);
    serve_graph(gh, "40", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, RELATES, 40, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--follow-up", "1"]),
        "issue=40 action=created"
    );
    let log = gh.log();
    assert!(log.contains("--milestone Other work"), "{log}");
    assert!(!log.contains("--milestone Load balancing core"), "{log}");
}

/// S8, RU-R-040 — a follow-up that names no milestone is filed in none.
#[test]
fn it_follow_up_fits_no_milestone() {
    let p = slice_run();
    let gh = &p.gh;
    follow_up_draft(&p, "Milestone: none\nAreas: modbus\n");
    serve(gh, &find(FOLLOW_TITLE), "[]");
    serve_labels(gh, &["area:modbus"]);
    serve_follow_up_create(gh, &[]);
    serve_graph(gh, "40", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, RELATES, 40, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--follow-up", "1"]),
        "issue=40 action=created"
    );
    let log = gh.log();
    assert!(!log.contains("--milestone"), "{log}");
    assert!(!log.contains("milestones?state=all"), "{log}");
}

#[test]
fn it_a_mistyped_stop_or_follow_up_list_is_a_usage_error() {
    let p = Project::new();
    for args in [
        &["gate", "approve", "demo", "gate2", "--stops", "s1,3"][..],
        &["stage", "replan", "demo", "approve", "--stops", "s1;s2"],
        &["pr", "publish", "demo", "--follow-ups", "1,x"],
        &["pr", "publish", "demo", "--follow-ups", ""],
    ] {
        let got = p.ferrule(args).text();
        assert!(got.ends_with("exit=2"), "{args:?}: {got}");
    }
}

/// GW-R-039, GW-R-042 — each logged commit is mapped onto the rebased one at its position.
#[test]
fn it_rebase_maps_each_logged_commit_onto_the_moved_base() {
    let p = pushed_s1();
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "fix\n").unwrap();
    git(&wt, &["add", "."]);
    git(&wt, &["commit", "-qm", "fix"]);
    let fix = wt_head(&p);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s1",
        &[&format!("commit={fix}")],
    );
    p.diverge_branch("main");
    git(&wt, &["fetch", "-q", "origin", "main"]);
    let got = rebase(&p, &["--onto", "origin/main"]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("rebase=done head={head} mapped=3\n")),
        "{got}"
    );
    let new: Vec<String> = git(
        &wt,
        &[
            "rev-list",
            "--reverse",
            "--abbrev-commit",
            "origin/main..HEAD",
        ],
    )
    .lines()
    .map(|l| l[..7].to_owned())
    .collect();
    assert_eq!(new.len(), 3, "{new:?}");
    let s0 = p.ok(&["board", "show", "demo.s0"]);
    assert!(s0.contains(&format!("commit={}", new[0])), "{s0}");
    let s1 = p.ok(&["board", "show", "demo.s1"]);
    let at = |sha: &str| s1.find(&format!("commit={sha}")).expect(&s1);
    assert!(at(&new[1]) < at(&new[2]), "{s1}");
    assert!(s1.contains(&format!("commit={fix}")), "{s1}");
    let run = p.ok(&["board", "show", "demo"]);
    assert!(
        run.contains(&format!("rebase={head} base=origin/main from={fix}")),
        "{run}"
    );
}

/// GW-R-056 — without a base the main branch is fetched from origin.
#[test]
fn it_rebase_without_onto_fetches_the_main_branch() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    git(
        &p.worktree(),
        &["merge-base", "--is-ancestor", "origin/main", "HEAD"],
    );
}

/// GW-R-018, GW-R-049 — a mapped rebase reconciles clean and shows no diverged row.
#[test]
fn it_rebased_run_reconciles_clean() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    serve_host(&p);
    let out = p.ferrule(&["run", "reconcile", "demo"]).text();
    assert!(!out.contains("row=diverged"), "{out}");
    assert!(!out.contains("row=gauntlet"), "{out}");
    assert_eq!(
        out,
        "differ row=pr #34 body behind the board\nreconcile=differ n=1 next=s2\nexit=1"
    );
    let local = p.ferrule(&["run", "reconcile", "demo", "--local"]).text();
    assert!(local.contains("reconcile=clean"), "{local}");
}

/// GW-R-040 — an untracked file refuses the rebase.
#[test]
fn it_rebase_refuses_a_dirty_worktree() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let before = wt_head(&p);
    std::fs::write(p.worktree().join("loose.txt"), "x\n").unwrap();
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with("rebase=refused reason=dirty hint="),
        "{got}"
    );
    assert_eq!(wt_head(&p), before);
}

/// GW-R-053 — a stage in progress refuses the rebase.
#[test]
fn it_rebase_refuses_with_a_stage_in_progress() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let before = wt_head(&p);
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with("rebase=refused reason=state card=demo.s1 hint="),
        "{got}"
    );
    assert_eq!(wt_head(&p), before);
}

/// GW-R-041, GW-E-013 — a conflict stops the rebase; the resolved one is mapped on the next run.
#[test]
fn it_rebase_stops_on_a_conflict_and_maps_after_continue() {
    let p = pushed_s1();
    conflicted(&p);
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "resolved\n").unwrap();
    git(&wt, &["add", "src/client.rs"]);
    let cont = git_status(&wt, &["-c", "core.editor=true", "rebase", "--continue"]);
    assert!(cont.status.success(), "{cont:?}");
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with(&format!("rebase=done head={} mapped=2\n", wt_head(&p))),
        "{got}"
    );
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={} checks=fast forced", wt_head(&p))),
        "{pushed}"
    );
}

/// Whether `ferrule hook shell` lets `cmd` run from the run's worktree.
fn hook_allows(p: &Project, cmd: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;
    let wt = p.worktree();
    let payload = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd, "description": "d"},
        "cwd": wt,
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "shell"])
        .current_dir(&wt)
        .env("CLAUDE_PROJECT_DIR", &p.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{cmd}");
    out.stdout.is_empty()
}

/// SG-R-006, SG-R-007, SG-R-008 — the guard opens staging and `--continue` only while a rebase is stopped.
#[test]
fn it_guard_lets_an_agent_finish_a_stopped_rebase() {
    let p = pushed_s1();
    conflicted(&p);
    assert!(hook_allows(&p, "git add src/client.rs"));
    assert!(hook_allows(&p, "GIT_EDITOR=true git rebase --continue"));
    assert!(!hook_allows(&p, "git commit -m x"));
    assert!(!hook_allows(&p, "git rebase origin/main"));
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "resolved\n").unwrap();
    git(&wt, &["add", "src/client.rs"]);
    let cont = git_status(&wt, &["-c", "core.editor=true", "rebase", "--continue"]);
    assert!(cont.status.success(), "{cont:?}");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    assert!(!hook_allows(&p, "git rebase --continue"));
}

/// SG-R-029, SG-R-030 — during a merge only staging and `--abort` pass the guard, and only until it is aborted.
#[test]
fn it_guard_lets_through_only_staging_during_a_merge() {
    let p = pushed_s1();
    merge_conflicted(&p);
    assert!(hook_allows(&p, "git add src/client.rs"));
    assert!(hook_allows(&p, "git merge --abort"));
    assert!(!hook_allows(&p, "git commit -m x"));
    assert!(!hook_allows(&p, "git push"));
    assert!(!hook_allows(&p, "git merge --continue"));
    let wt = p.worktree();
    let abort = git_status(&wt, &["merge", "--abort"]);
    assert!(abort.status.success(), "{abort:?}");
    assert!(hook_allows(&p, "git add src/client.rs"));
    assert!(!hook_allows(&p, "git merge --abort"));
}

/// GW-R-057 — a rebase already in progress refuses another and logs nothing.
#[test]
fn it_rebase_refuses_while_a_rebase_is_in_progress() {
    let p = pushed_s1();
    conflicted(&p);
    let before = cards(&p);
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with("rebase=refused reason=in-progress hint="),
        "{got}"
    );
    for want in [
        "git rebase --continue",
        "git rebase --abort",
        "ferrule run rebase demo",
    ] {
        assert!(got.contains(want), "{want}: {got}");
    }
    assert_eq!(cards(&p), before);
}

/// A raw merge of a moved `origin/main` that conflicts with stage s1's file and stops.
fn merge_conflicted(p: &Project) {
    push_main(p, "src/client.rs", "base\n");
    let wt = p.worktree();
    let got = raw_merge(p, "main");
    assert!(!got.status.success(), "{got:?}");
    assert!(
        git_status(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
            .status
            .success()
    );
}

/// GW-R-146 — a stage commit, with and without `--adopt`, is refused while a merge is in progress.
#[test]
fn it_stage_commit_refuses_during_a_merge() {
    let p = pushed_s1();
    merge_conflicted(&p);
    for args in [
        &["stage", "commit", "demo.s1", "-m", "x"][..],
        &["stage", "commit", "demo.s1", "--adopt", "HEAD"][..],
    ] {
        let got = p.in_wt(args);
        assert!(
            got.starts_with("commit=refused reason=merging hint="),
            "{got}"
        );
    }
}

/// GW-R-057 — a merge in progress refuses a rebase and logs nothing.
#[test]
fn it_rebase_refuses_while_a_merge_is_in_progress() {
    let p = pushed_s1();
    merge_conflicted(&p);
    let before = cards(&p);
    let head = wt_head(&p);
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with("rebase=refused reason=in-progress hint="),
        "{got}"
    );
    assert!(got.contains("git merge --abort"), "{got}");
    assert_eq!(cards(&p), before);
    assert_eq!(wt_head(&p), head);
}

/// GW-R-043 — merge commits are left out of the comparison, so a branch holding a merge maps.
#[test]
fn it_rebase_maps_a_branch_holding_a_merge() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    assert!(raw_merge(&p, "main").status.success());
    p.land("s2", "src/tab.rs");
    push_main(&p, "b.txt", "b\n");
    let got = rebase(&p, &[]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("rebase=done head={head} mapped=3")),
        "{got}"
    );
}

/// GW-R-042, GW-R-050 — a branch rebased by hand is recorded and then force-pushed with a lease.
#[test]
fn it_rebase_records_a_branch_rebased_by_hand() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let wt = p.worktree();
    git(&wt, &["fetch", "-q", "origin", "main"]);
    git(&wt, &["rebase", "-q", "origin/main"]);
    let got = rebase(&p, &[]);
    let head = wt_head(&p);
    assert!(got.starts_with("rebase=done "), "{got}");
    assert!(got.contains("mapped=2"), "{got}");
    let s1 = p.ok(&["board", "show", "demo.s1"]);
    assert!(s1.contains(&format!("commit={head}")), "{s1}");
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={head} checks=fast forced")),
        "{pushed}"
    );
}

/// GW-R-047 — an aborted rebase leaves the branch and the cards as before.
#[test]
fn it_aborted_rebase_logs_nothing() {
    let p = pushed_s1();
    let head = wt_head(&p);
    let before = cards(&p);
    conflicted(&p);
    let abort = git_status(&p.worktree(), &["rebase", "--abort"]);
    assert!(abort.status.success(), "{abort:?}");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
}

/// GW-R-054 — rebasing again once mapped is unchanged and logs nothing.
#[test]
fn it_rebase_again_is_unchanged() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    let before = cards(&p);
    let got = rebase(&p, &[]);
    assert!(
        got.starts_with(&format!("rebase=unchanged head={}\n", wt_head(&p))),
        "{got}"
    );
    assert_eq!(cards(&p), before);
}

/// GW-R-043, GW-E-014 — a dropped or reworded stage commit refuses the mapping.
#[test]
fn it_rebase_refuses_a_dropped_or_reworded_commit() {
    for reword in [false, true] {
        let p = pushed_s1();
        p.diverge_branch("main");
        let wt = p.worktree();
        git(&wt, &["fetch", "-q", "origin", "main"]);
        git(&wt, &["rebase", "-q", "origin/main"]);
        if reword {
            git(&wt, &["commit", "-q", "--amend", "-m", "changed"]);
        } else {
            git(&wt, &["reset", "-q", "--hard", "HEAD^"]);
        }
        let before = cards(&p);
        let got = rebase(&p, &[]);
        let want = if reword {
            "rebase=refused reason=mismatch at=2 "
        } else {
            "rebase=refused reason=count old=2 new=1 hint="
        };
        assert!(got.starts_with(want), "{got}");
        assert_eq!(cards(&p), before);
    }
}

/// GW-R-044 — only committed stages are mapped; a later stage commits on the rebased branch.
#[test]
fn it_rebase_mid_run_maps_only_committed_stages() {
    let (p, _) = pushed_run();
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.contains("mapped=1\n"), "{got}");
    let head = wt_head(&p);
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    let wt = p.worktree();
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::write(wt.join("src/client.rs"), "s1\n").unwrap();
    git(&wt, &["add", "."]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    let done = p.in_wt(&["stage", "commit", "demo.s1", "-m", "s1"]);
    let sha = wt_head(&p);
    assert!(
        done.starts_with(&format!("commit=done sha={sha} card=demo.s1")),
        "{done}"
    );
    assert_eq!(git(&wt, &["rev-parse", "--short", "HEAD^"]), head);
    let verify = p.ferrule(&["stage", "verify", "demo", "s1", &sha]).text();
    assert_eq!(verify, "sha=ok\nexit=0");
}

/// GW-R-046 — the approved reviews and the done stages stay after a rebase.
#[test]
fn it_rebase_keeps_the_approved_reviews() {
    let p = pushed_s1();
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["review=approved", "scope=s1"],
    );
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    let run = p.ok(&["board", "show", "demo"]);
    assert!(run.contains("review=approved scope=s1"), "{run}");
    assert!(p.ok(&["board", "show", "demo.s1"]).contains("done"));
}

/// `ferrule run merge demo <args>` in the run's worktree.
fn merge(p: &Project, args: &[&str]) -> String {
    merge_run(p, args).text()
}

fn merge_run(p: &Project, args: &[&str]) -> Run {
    let mut all = vec!["run", "merge", "demo"];
    all.extend_from_slice(args);
    p.gh.on(Run::new(all))
        .env("CLAUDE_PROJECT_DIR", &p.root)
        .env("FERRULE_NOW", "2026-10-05T09:00")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_0", "false")
        .cwd(p.worktree())
}

/// Moves `main` so that it conflicts with stage s1 and starts the merge
/// through ferrule.
fn merge_conflict(p: &Project) {
    push_main(p, "src/client.rs", "base\n");
    let got = merge(p, &[]);
    assert!(got.starts_with("merge=conflict paths=1 hint="), "{got}");
    assert!(got.contains("ferrule run merge"), "{got}");
    assert!(got.contains("same base"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
}

fn parents(p: &Project) -> usize {
    git(&p.worktree(), &["rev-list", "--parents", "-n", "1", "HEAD"])
        .split_whitespace()
        .count()
        - 1
}

fn is_ancestor(p: &Project, rev: &str) -> bool {
    git_status(&p.worktree(), &["merge-base", "--is-ancestor", rev, "HEAD"])
        .status
        .success()
}

/// GW-R-134, GW-R-135, GW-R-140, GW-R-143 — the fetched base is merged with a merge commit and recorded; commits and approved reviews stay.
#[test]
fn it_merge_brings_the_base_in_with_a_merge_commit() {
    let p = pushed_s1();
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &["review=approved", "scope=s1"],
    );
    let old = wt_head(&p);
    let s0 = p.ok(&["board", "show", "demo.s0"]);
    let s1 = p.ok(&["board", "show", "demo.s1"]);
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("merge=done head={head} base=origin/main")),
        "{got}"
    );
    assert_eq!(parents(&p), 2);
    assert!(is_ancestor(&p, "origin/main"));
    assert!(is_ancestor(&p, &old));
    let run = p.ok(&["board", "show", "demo"]);
    assert!(
        run.contains(&format!("merge={head} base=origin/main from={old}")),
        "{run}"
    );
    assert!(run.contains("review=approved scope=s1"), "{run}");
    assert_eq!(p.ok(&["board", "show", "demo.s0"]), s0);
    assert_eq!(p.ok(&["board", "show", "demo.s1"]), s1);
}

/// GW-R-134 — a named base is merged as given.
#[test]
fn it_merge_takes_a_named_base() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    git(&p.worktree(), &["fetch", "-q", "origin", "main"]);
    let got = merge(&p, &["--base", "origin/main"]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("merge=done head={head} base=origin/main")),
        "{got}"
    );
}

/// GW-R-136 — uncommitted changes refuse the merge.
#[test]
fn it_merge_refuses_a_dirty_worktree() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let before = wt_head(&p);
    std::fs::write(p.worktree().join("loose.txt"), "x\n").unwrap();
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=refused reason=dirty hint="), "{got}");
    assert_eq!(wt_head(&p), before);
}

/// GW-R-137 — a stage in progress refuses the merge.
#[test]
fn it_merge_refuses_with_a_stage_in_progress() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let before = wt_head(&p);
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    let got = merge(&p, &[]);
    assert!(
        got.starts_with("merge=refused reason=state card=demo.s1 hint="),
        "{got}"
    );
    assert_eq!(wt_head(&p), before);
}

/// GW-R-138 — a rebase, a conflicted merge or a merge of a commit the base lacks refuses the merge.
#[test]
fn it_merge_refuses_during_a_rebase_or_a_foreign_merge() {
    let p = pushed_s1();
    conflicted(&p);
    let got = merge(&p, &[]);
    assert!(
        got.starts_with("merge=refused reason=in-progress hint="),
        "{got}"
    );
    assert!(got.contains("git rebase --abort"), "{got}");
    git(&p.worktree(), &["rebase", "--abort"]);

    let p = pushed_s1();
    let wt = p.worktree();
    git(&wt, &["checkout", "-q", "-b", "side"]);
    std::fs::write(wt.join("side.txt"), "s\n").unwrap();
    git(&wt, &["add", "side.txt"]);
    git(&wt, &["commit", "-q", "-m", "side"]);
    git(&wt, &["checkout", "-q", "feat/demo"]);
    git(&wt, &["merge", "--no-commit", "--no-ff", "side"]);
    let head = wt_head(&p);
    let before = cards(&p);
    let got = merge(&p, &[]);
    assert!(
        got.starts_with("merge=refused reason=in-progress hint="),
        "{got}"
    );
    assert!(got.contains("git merge --abort"), "{got}");
    assert!(got.contains("ferrule run merge demo"), "{got}");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);

    let p = pushed_s1();
    merge_conflict(&p);
    let before = cards(&p);
    let got = merge(&p, &[]);
    assert!(
        got.starts_with("merge=refused reason=in-progress hint="),
        "{got}"
    );
    assert!(got.contains("git merge --abort"), "{got}");
    assert!(got.contains("ferrule run merge demo"), "{got}");
    assert_eq!(cards(&p), before);
}

/// GW-R-136, GW-R-139, GW-R-149, GW-E-056 — a resolved conflict is concluded with git's message and recorded.
#[test]
fn it_merge_concludes_a_resolved_conflict() {
    let p = pushed_s1();
    merge_conflict(&p);
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "resolved\n").unwrap();
    git(&wt, &["add", "src/client.rs"]);
    std::fs::write(wt.join("loose.txt"), "x\n").unwrap();
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=refused reason=dirty hint="), "{got}");
    std::fs::remove_file(wt.join("loose.txt")).unwrap();
    let got = merge(&p, &[]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("merge=recorded head={head}")),
        "{got}"
    );
    assert_eq!(parents(&p), 2);
    assert!(git(&wt, &["log", "-1", "--format=%s"]).starts_with("Merge "));
    let run = p.ok(&["board", "show", "demo"]);
    assert!(
        run.contains(&format!("merge={head} base=origin/main")),
        "{run}"
    );
}

/// GW-R-141, GW-E-057 — a merge made by hand is recorded without a new commit.
#[test]
fn it_merge_records_a_merge_made_by_hand() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    assert!(raw_merge(&p, "main").status.success());
    let before = wt_head(&p);
    let got = merge(&p, &[]);
    assert!(
        got.starts_with(&format!("merge=recorded head={before}")),
        "{got}"
    );
    assert_eq!(wt_head(&p), before);
    assert!(
        p.ok(&["board", "show", "demo"])
            .contains(&format!("merge={before} "))
    );
}

/// GW-R-142 — merging again logs nothing and says unchanged.
#[test]
fn it_merge_again_is_unchanged() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    let before = cards(&p);
    let got = merge(&p, &[]);
    let head = wt_head(&p);
    assert!(
        got.starts_with(&format!("merge=unchanged head={head}")),
        "{got}"
    );
    assert_eq!(cards(&p), before);
}

/// GW-R-145 — a merge aborted with git leaves the branch and the cards as before.
#[test]
fn it_aborted_merge_logs_nothing() {
    let p = pushed_s1();
    let head = wt_head(&p);
    let before = cards(&p);
    merge_conflict(&p);
    let abort = git_status(&p.worktree(), &["merge", "--abort"]);
    assert!(abort.status.success(), "{abort:?}");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
}

/// Unrelated histories are a git refusal.
#[test]
fn it_merge_refuses_unrelated_histories() {
    let p = pushed_s1();
    let orphan = p.root.parent().unwrap().join("orphan");
    std::fs::create_dir(&orphan).unwrap();
    git(&orphan, &["init", "-q", "-b", "main"]);
    std::fs::write(orphan.join("o.txt"), "o\n").unwrap();
    git(&orphan, &["add", "."]);
    git(&orphan, &["commit", "-q", "-m", "orphan"]);
    let wt = p.worktree();
    git(&wt, &["fetch", "-q", orphan.to_str().unwrap(), "main"]);
    let before = cards(&p);
    let got = merge(&p, &["--base", "FETCH_HEAD"]);
    assert!(got.starts_with("merge=refused reason=git "), "{got}");
    assert_eq!(cards(&p), before);
}

/// A pushed run with its main branch moved and rebased through ferrule: the
/// project and the head pushed before the rebase.
fn rebased_after_push() -> (Project, String) {
    let p = pushed_s1();
    let pushed = wt_head(&p);
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done "), "{got}");
    (p, pushed)
}

/// GW-R-007, GW-R-050, GW-R-079, S11 — a push after a rebase runs only the fast checks and forces with a lease.
#[test]
fn it_push_after_a_rebase_runs_the_fast_checks_and_forces_with_lease() {
    let (p, _) = rebased_after_push();
    std::fs::write(
        p.root.join(".ferrule/ferrule.toml"),
        "[[gauntlet.step]]\nname = \"check\"\ncmd = [\"true\"]\nat = [\"push\"]\n\n\
         [[gauntlet.step]]\nname = \"slow\"\ncmd = [\"false\"]\n",
    )
    .unwrap();
    let head = wt_head(&p);
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(
        got.starts_with(&format!("push=done sha={head} checks=fast forced")),
        "{got}"
    );
    assert!(!got.contains("cached"), "{got}");
    assert!(log.is_file());
    assert_eq!(p.origin_head("feat/demo"), head);
    let again = push_text(&p);
    assert!(again.starts_with("push=done "), "{again}");
    assert!(!again.contains("forced"), "{again}");
}

/// GW-R-045 — after a recorded rebase no earlier `gauntlet=pass` counts, and
/// `ferrule ci gauntlet` on the clean head logs a pass that does.
#[test]
fn it_gauntlet_after_a_rebase_logs_a_fresh_pass() {
    let p = pushed_s1();
    let head = wt_head(&p);
    let pass = |p: &Project| {
        p.ok(&["run", "status", "demo"])
            .lines()
            .any(|l| l.starts_with("gauntlet=pass"))
    };
    let first = p.ferrule(&["ci", "gauntlet", "demo"]).text();
    assert!(first.starts_with("gauntlet=pass "), "{first}");
    assert!(pass(&p));
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo",
        &[&format!("rebase={head} base=origin/main from={head}")],
    );
    assert!(!pass(&p), "the earlier pass no longer counts");
    let again = p.ferrule(&["ci", "gauntlet", "demo"]).text();
    assert!(again.starts_with("gauntlet=pass "), "{again}");
    assert!(pass(&p), "the new pass counts");
}

/// GW-R-064 — after a mapped rebase the status shows no gauntlet result until a later gauntlet line is logged.
#[test]
fn it_run_status_shows_no_gauntlet_result_from_before_a_rebase() {
    let p = pushed_s1();
    let has = |p: &Project, line: &str| {
        p.ok(&["run", "status", "demo"])
            .lines()
            .any(|l| l.starts_with(line))
    };
    let first = p.ferrule(&["ci", "gauntlet", "demo"]).text();
    assert!(first.starts_with("gauntlet=pass "), "{first}");
    assert!(has(&p, "gauntlet=pass"));
    p.diverge_branch("main");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=done"), "{got}");
    let st = p.ok(&["run", "status", "demo"]);
    assert!(st.lines().any(|l| l == "gauntlet=-"), "{st}");
    let got = push_text(&p);
    assert!(got.starts_with("push=done"), "{got}");
    assert!(!has(&p, "gauntlet=pass"), "a push logs no gauntlet line");
    let later = p.ferrule(&["ci", "gauntlet", "demo"]).text();
    assert!(later.starts_with("gauntlet=pass "), "{later}");
    assert!(has(&p, "gauntlet=pass"));
}

/// GW-R-078 — a push runs the push-level steps only: a step with no level
/// that would fail does not run, and the push logs `pushed=` and no `gauntlet=`.
#[test]
fn it_push_runs_only_the_push_level_steps() {
    let (p, _) = pushed_run();
    std::fs::write(
        p.root.join(".ferrule/ferrule.toml"),
        "[[gauntlet.step]]\nname = \"quick\"\ncmd = [\"true\"]\nat = [\"push\"]\n\n\
         [[gauntlet.step]]\nname = \"slow\"\ncmd = [\"false\"]\n",
    )
    .unwrap();
    let sha = p.land("s1", "src/client.rs");
    let got = push_text(&p);
    assert!(
        got.starts_with(&format!("push=done sha={sha} checks=fast ")),
        "{got}"
    );
    let log = std::fs::read_to_string(p.run_dir().join("gauntlet.log")).unwrap();
    assert!(
        log.contains("### quick:") && !log.contains("### slow:"),
        "{log}"
    );
    let card = p.ok(&["board", "show", "demo"]);
    assert!(card.contains(&format!("pushed={sha}")), "{card}");
    assert!(!card.contains("gauntlet="), "{card}");
}

/// A pushed commit verifies its stage with no `gauntlet=pass` on
/// the card.
#[test]
fn it_pushed_commit_lets_the_stage_move_to_done() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let got = push_text(&p);
    assert!(got.starts_with("push=done "), "{got}");
    p.ok(&["board", "move", "demo.s1", "done"]);
    assert!(!p.ok(&["board", "show", "demo"]).contains("gauntlet=pass"));
}

/// Reopens `demo.s1` after a rebase: its last `commit=` is the rebased twin.
fn reopened_after_rebase() -> Project {
    let (p, _) = rebased_after_push();
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    p
}

/// A pushed run whose head is `demo.s2`'s commit above `demo.s1`'s, which
/// is still in review and was never pushed on its own.
fn inner_in_review() -> Project {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    std::fs::write(p.worktree().join("src/server.rs"), "s2\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    git(&p.worktree(), &["commit", "-qm", "s2"]);
    let sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s2",
        &[&format!("commit={sha}")],
    );
    assert!(push_text(&p).starts_with("push=done "));
    p
}

/// S1, GW-R-102 — an inner stage commit under the pushed head moves to done.
#[test]
fn it_inner_stage_commit_moves_to_done() {
    let p = inner_in_review();
    p.ok(&["board", "move", "demo.s1", "done"]);
    assert!(p.ok(&["board", "show", "demo.s1"]).contains("moved=done"));
}

/// S2 — a reopened stage moves to done once a push after the rebase holds its twin.
#[test]
fn it_reopened_stage_after_rebase_moves_to_done() {
    let p = inner_in_review();
    p.diverge_branch("main");
    assert!(rebase(&p, &[]).starts_with("rebase=done "));
    p.ok(&["board", "move", "demo.s1", "inprogress"]);
    p.ok(&["board", "move", "demo.s1", "inreview"]);
    let got = push_text(&p);
    assert!(got.starts_with("push=done "), "{got}");
    p.ok(&["board", "move", "demo.s1", "done"]);
}

/// S3 — a stuck stage moves to done with no new log line besides `moved=done`.
#[test]
fn it_stuck_stage_moves_to_done_without_a_new_push() {
    let p = inner_in_review();
    let run = p.ok(&["board", "show", "demo"]);
    let before = p.ok(&["board", "show", "demo.s1"]);
    p.ok(&["board", "move", "demo.s1", "done"]);
    assert_eq!(p.ok(&["board", "show", "demo"]), run);
    let after = p.ok(&["board", "show", "demo.s1"]);
    let log = |t: &str| t.rsplit("---\n").next().unwrap().to_owned();
    assert_eq!(
        log(&after),
        format!("{}\n2026-10-05T09:00 moved=done", log(&before)),
        "{after}"
    );
}

/// S4, GW-R-101 — an unpushed stage commit is refused with its sha.
#[test]
fn it_unpushed_stage_commit_is_refused_with_its_sha() {
    let (p, _) = pushed_run();
    let sha = p.land("s1", "src/client.rs");
    let got = p.ferrule(&["board", "move", "demo.s1", "done"]).text();
    assert!(
        got.starts_with(&format!(
            "card-move=refused reason=unverified from=inreview to=done commit={sha} hint="
        )),
        "{got}"
    );
    assert!(got.contains("ferrule pr push"), "{got}");
}

/// S5 — a push before a rebase does not verify the stage.
#[test]
fn it_push_before_a_rebase_does_not_verify() {
    let p = reopened_after_rebase();
    let got = p.ferrule(&["board", "move", "demo.s1", "done"]).text();
    assert!(
        got.starts_with("card-move=refused reason=unverified "),
        "{got}"
    );
}

/// GW-R-051 — a remote moved by someone else refuses the force-push before the gauntlet.
#[test]
fn it_push_after_a_rebase_refuses_a_remote_moved_by_someone_else() {
    let (p, pushed) = rebased_after_push();
    let dir = p.sibling("someone", "feat/demo");
    std::fs::write(dir.join("theirs.txt"), "x\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "theirs"]);
    git(&dir, &["push", "-q", "origin", "feat/demo"]);
    let other = p.origin_head("feat/demo");
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(
        got.starts_with(&format!(
            "push=refused reason=lease remote={other} pushed={pushed} hint="
        )),
        "{got}"
    );
    assert_eq!(p.origin_head("feat/demo"), other);
    assert!(!log.exists());
}

/// GW-R-051 — a branch deleted on origin refuses the force-push before the gauntlet.
#[test]
fn it_push_after_a_rebase_refuses_a_branch_deleted_on_origin() {
    let (p, pushed) = rebased_after_push();
    git(&p.origin(), &["branch", "-D", "feat/demo"]);
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(
        got.starts_with(&format!(
            "push=refused reason=lease remote=none pushed={pushed} hint="
        )),
        "{got}"
    );
    assert!(!log.exists());
    let heads = git(&p.origin(), &["branch", "--list", "feat/demo"]);
    assert!(heads.is_empty(), "{heads}");
}

/// GW-R-062 — a remote check that cannot complete lets the fast checks and the push go on.
#[test]
fn it_push_after_a_rebase_goes_on_when_the_remote_is_unreadable() {
    let (p, _) = rebased_after_push();
    let gone = p.root.parent().unwrap().join("gone.git");
    git(
        &p.root,
        &["remote", "set-url", "origin", gone.to_str().unwrap()],
    );
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=push "), "{got}");
    assert!(log.is_file());
}

/// GW-R-055 — `--no-run` never force-pushes.
#[test]
fn it_push_no_run_never_forces() {
    let (p, _) = rebased_after_push();
    let before = p.origin_head("feat/demo");
    let got = p.in_wt(&["pr", "push", "--no-run"]);
    assert!(got.starts_with("push=refused reason=diverged "), "{got}");
    assert_eq!(p.origin_head("feat/demo"), before);
}

/// GW-R-048, GW-R-061 — a rebase in progress refuses the push and the commit, adopted or not.
#[test]
fn it_push_and_commit_refuse_while_a_rebase_is_in_progress() {
    let p = pushed_s1();
    conflicted(&p);
    let got = push_text(&p);
    assert!(
        got.starts_with("push=refused reason=rebasing hint="),
        "{got}"
    );
    for args in [
        &["stage", "commit", "demo.s1", "-m", "x"][..],
        &["stage", "commit", "demo.s1", "--adopt", "HEAD"],
    ] {
        let got = p.in_wt(args);
        assert!(
            got.starts_with("commit=refused reason=rebasing hint="),
            "{args:?}: {got}"
        );
    }
}

/// What `ferrule hook shell` decides about `cmd` run from the project root.
fn shell_hook(p: &Project, cmd: &str) -> &'static str {
    use std::io::Write;
    use std::process::Stdio;
    let payload = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd, "description": "d"},
        "cwd": p.root,
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "shell"])
        .current_dir(&p.root)
        .env("CLAUDE_PROJECT_DIR", &p.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{cmd}");
    if out.stdout.is_empty() {
        return "allow";
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    if v["hookSpecificOutput"]["permissionDecision"] == "deny" {
        "deny"
    } else {
        "allow"
    }
}

/// GA-R-062 — gate 2 records `--live-repo` as the card's `live-repo`.
#[test]
fn it_gate2_records_the_live_repo() {
    let p = Project::new();
    through_gate2(&p);
    p.ok(&["gate", "approve", "demo", "gate2", "--live-repo", "o/r"]);
    assert_eq!(p.field("demo", "live-repo"), "o/r");
}

/// GA-E-005 — a `--live-repo` that is no `<owner>/<name>` is a usage error.
#[test]
fn it_gate2_refuses_a_malformed_live_repo() {
    let p = Project::new();
    through_gate2(&p);
    let out = p
        .ferrule(&["gate", "approve", "demo", "gate2", "--live-repo", "nope"])
        .output();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("<owner>/<name>"), "{err}");
    assert_eq!(p.field("demo", "live-repo"), "");
}

/// A plan with tier and risk columns: s1 and s2 as given, s0 own.
fn tier_plan(s1: &str, s2: &str) -> String {
    format!(
        "# demo — plan (rev 1)\n\n## Shared\n\
         | Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n\
         | s0 | Land spec | docs/specs/modbus/requirements.md | — | own | — |\n\
         | s1 | Add backoff | src/client.rs | s0 | {s1} |\n\
         | s2 | Show status | src/tab.rs | s1 | {s2} |\n\n## Stage s0: Land spec\n"
    )
}

/// A run ready for gate 2 with `plan` and no stop in its summary.
fn gate2_ready(p: &Project, plan: &str) {
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    std::fs::remove_file(p.run_dir().join("plan.summary.md")).unwrap();
    std::fs::write(p.run_dir().join("plan.md"), plan).unwrap();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
}

fn tiers(p: &Project) -> Vec<String> {
    ["s0", "s1", "s2"]
        .iter()
        .map(|s| p.field(&format!("demo.{s}"), "tier"))
        .collect()
}

/// GA-R-070, S1 — the plan's tiers and `--tiers` overrides land as each
/// stage card's `tier:` field.
#[test]
fn it_gate2_sets_each_stage_tier() {
    let p = Project::new();
    gate2_ready(&p, &tier_plan("batched | —", "batched | —"));
    p.ok(&["gate", "approve", "demo", "gate2", "--tiers", "s2=skipped"]);
    assert_eq!(tiers(&p), ["own", "batched", "skipped"]);
}

/// GA-R-203, GA-R-204 — a plan of 40 stages lists them all in the PR body, with one
/// summary row per stage and with rows that group stages.
#[test]
fn it_a_plan_of_forty_stages_lists_them_all() {
    use std::fmt::Write as _;

    let title = |n: u32| {
        if n == 0 {
            "Land spec".to_owned()
        } else {
            format!("Part {n}")
        }
    };
    let mut plan = String::from(
        "# demo — plan (rev 1)\n\n## Shared\n\
         | Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n",
    );
    let head = "# demo — plan summary (rev 1)\n\nDecide: 40 stages.\n\n\
                | Stage | What | Pins | Files | Stop |\n|---|---|---|---|---|\n";
    let mut rows = head.to_owned();
    for n in 0..40 {
        let blocked = if n == 0 {
            "—".to_owned()
        } else {
            format!("s{}", n - 1)
        };
        let stop = if n == 7 { "yes — new type" } else { "—" };
        let _ = writeln!(
            plan,
            "| s{n} | {} | src/part.rs | {blocked} | own | — |",
            title(n)
        );
        let _ = writeln!(rows, "| s{n} | {} | — | 1 | {stop} |", title(n));
    }
    plan.push_str("\n## Stage s0: Land spec\n");
    let grouped = format!(
        "{head}| s0 | Land spec | — | 1 | — |\n| s1–s30 | The parts | — | 30 | — |\n\
         | s31–s39 | … | — | 9 | — |\n"
    );
    for (summary, one_per_stage) in [(&rows, true), (&grouped, false)] {
        let p = Project::new();
        gate2_ready(&p, &plan);
        let file = p.run_dir().join("plan.summary.md");
        std::fs::write(&file, summary).unwrap();
        if one_per_stage {
            let shown = p.ok(&["prompt", "show", "--no-lines", file.to_str().unwrap()]);
            assert!(shown.contains("plan.summary.md"), "{shown}");
            let reviewed = ["plan-review=clean", "round=1"];
            seed_log(&p.root, "2026-10-05T09:00", "demo", &reviewed);
            let stop = p.ok(&["prompt", "render", "demo", "gate2"]);
            assert!(stop.contains("create 40 stage cards"), "{stop}");
        }
        p.ok(&["gate", "approve", "demo", "gate2"]);
        if one_per_stage {
            assert_eq!(p.field("demo.s7", "stop"), "yes");
        }
        let body = p.ok(&["pr", "body", "demo", "draft"]);
        let listed: Vec<&str> = body.lines().filter(|l| l.contains("<!-- s")).collect();
        assert_eq!(listed.len(), 40, "{body}");
        for (n, line) in (0..).zip(listed) {
            assert!(line.contains(&format!("] {} ", title(n))), "{line}");
        }
        let full = p.ok(&["pr", "body", "demo", "full"]);
        assert!(full.contains(" · 40 stages ·"), "{full}");
    }
}

/// GA-R-071, S2 — a skipped stage with a risk is refused, by the plan or by
/// an override, before anything is written.
#[test]
fn it_gate2_refuses_skipped_on_a_risky_stage() {
    let by_plan = Project::new();
    gate2_ready(&by_plan, &tier_plan("skipped | host-writes", "own | —"));
    let got = by_plan
        .ferrule(&["gate", "approve", "demo", "gate2"])
        .text();
    assert!(
        got.starts_with("approve=refused reason=tier stage=s1 risk=host-writes hint="),
        "{got}"
    );
    let by_override = Project::new();
    gate2_ready(
        &by_override,
        &tier_plan("own | —", "batched | persisted-state"),
    );
    let got = by_override
        .ferrule(&["gate", "approve", "demo", "gate2", "--tiers", "s2=skipped"])
        .text();
    assert!(
        got.starts_with("approve=refused reason=tier stage=s2 risk=persisted-state hint="),
        "{got}"
    );
    for p in [&by_plan, &by_override] {
        let log = p.gh.log();
        assert!(
            !log.contains("issue edit") && !log.contains("issue create"),
            "{log}"
        );
        assert!(!p.worktree().exists());
        assert_eq!(p.field("demo", "gate2"), "");
        assert!(!p.ok(&["board", "list"]).contains("demo.s1"));
    }
}

/// GA-E-014 — a Risk word that names no risk is refused, naming the stage
/// and the word, before anything is written.
#[test]
fn it_gate2_refuses_an_unknown_risk_word() {
    let p = Project::new();
    gate2_ready(&p, &tier_plan("skipped | host_writes", "own | —"));
    let got = p.ferrule(&["gate", "approve", "demo", "gate2"]).text();
    assert!(
        got.starts_with(
            "approve=refused reason=tier stage=s1 risk=host_writes hint=fix s1's Risk cell"
        ),
        "{got}"
    );
    assert!(!p.worktree().exists());
    assert_eq!(p.field("demo", "gate2"), "");

    let own = Project::new();
    gate2_ready(&own, &tier_plan("own | host_writes", "own | —"));
    let got = own.ferrule(&["gate", "approve", "demo", "gate2"]).text();
    assert!(
        got.starts_with(
            "approve=refused reason=tier stage=s1 risk=host_writes hint=fix s1's Risk cell"
        ),
        "{got}"
    );
    assert!(!own.worktree().exists());
    assert_eq!(own.field("demo", "gate2"), "");
}

/// GA-R-081 — a slice run takes its stages' tiers from its own plan.
#[test]
fn it_slice_run_takes_tiers_from_its_plan() {
    let p = Project::new();
    gate2_ready(&p, &tier_plan("skipped | —", "batched | —"));
    seed_set(
        &p.root,
        "demo",
        &["kind=slice", "epic=70", "milestone=4", "slice=2"],
    );
    p.ok(&["gate", "approve", "demo", "gate2"]);
    assert_eq!(tiers(&p), ["own", "skipped", "batched"]);
}

/// GA-R-089 — a stage marked to stop, by the summary's Stop column or by
/// `--stops`, takes the own tier over a batched plan row.
#[test]
fn it_gate2_stop_makes_a_stage_own() {
    let p = Project::new();
    gate2_ready(&p, &tier_plan("batched | —", "batched | —"));
    std::fs::copy(
        fixtures().join("board/artifacts/demo/plan.summary.md"),
        p.run_dir().join("plan.summary.md"),
    )
    .unwrap();
    p.ok(&["gate", "approve", "demo", "gate2", "--stops", "s2"]);
    assert_eq!(p.field("demo.s1", "stop"), "yes");
    assert_eq!(p.field("demo.s2", "stop"), "yes");
    assert_eq!(tiers(&p), ["own", "own", "own"]);
}

/// GA-E-006 — a plan table without tier and risk columns reads as own.
#[test]
fn it_gate2_four_column_table_reads_as_own() {
    let p = Project::new();
    gate2_ready(&p, PLAN);
    p.ok(&["gate", "approve", "demo", "gate2"]);
    assert_eq!(tiers(&p), ["own", "own", "own"]);
}

/// RU-E-018 — `live-repo` is set by gate 2 only; `board set` refuses it.
#[test]
fn it_board_set_refuses_the_live_repo() {
    let p = Project::new();
    through_gate2(&p);
    let got = p.ferrule(&["board", "set", "demo", "live-repo=x"]).text();
    assert!(
        got.contains("ferrule gate approve <slug> gate2 --live-repo <owner/name>"),
        "{got}"
    );
    assert_eq!(p.field("demo", "live-repo"), "");
}

/// S16, RU-R-043, RU-R-044 — `gh api` writes reach the named repository only
/// while the live check is open: gate approve, live-check start and end, and
/// the hook binary.
#[test]
fn it_live_check_contains_gh_api_writes() {
    let p = Project::new();
    through_gate2(&p);
    p.ok(&["gate", "approve", "demo", "gate2", "--live-repo", "o/r"]);
    for n in 1..=2 {
        seed_log(
            &p.root,
            "2026-10-05T09:00",
            &format!("demo.s{n}"),
            &["commit=abc1234"],
        );
    }
    let own = "gh api -X POST repos/o/r/issues -f title=x";
    let other = "gh api -X POST repos/o/other/issues -f title=x";
    assert_eq!(shell_hook(&p, own), "deny");

    assert_eq!(
        p.ok(&["run", "live-check", "demo", "start"]),
        "live-check=open repo=o/r"
    );
    assert_eq!(shell_hook(&p, own), "allow");
    assert_eq!(shell_hook(&p, other), "deny");

    assert_eq!(
        p.ok(&["run", "live-check", "demo", "end"]),
        "live-check=closed"
    );
    assert_eq!(shell_hook(&p, own), "deny");
}

/// RU-E-019 — a run with no `live-repo` cannot start a live check.
#[test]
fn it_live_check_start_refuses_a_run_with_no_repository() {
    let p = Project::new();
    through_gate2(&p);
    for n in 1..=2 {
        seed_log(
            &p.root,
            "2026-10-05T09:00",
            &format!("demo.s{n}"),
            &["commit=abc1234"],
        );
    }
    let got = p.ferrule(&["run", "live-check", "demo", "start"]).text();
    assert!(
        got.starts_with("live-check=refused reason=no-repo hint="),
        "{got}"
    );
    assert_eq!(shell_hook(&p, "gh api -X POST repos/o/r/issues"), "deny");
}

/// RU-R-072 — the preflight prints the login `gh` is logged in as.
#[test]
fn it_preflight_names_the_gh_login() {
    let p = Project::new();
    p.gh.serve(&["auth", "status"], "");
    p.gh.serve(&["api", "user", "--jq", ".login"], "octo\n");
    assert_eq!(p.ok(&["run", "preflight"]), "preflight=ok gh=octo");
}

/// RU-E-035 — a `gh` that is not logged in is refused, naming the login command.
#[test]
fn it_preflight_refuses_a_logged_out_gh() {
    let p = Project::new();
    p.gh.serve_err(
        &["auth", "status"],
        "You are not logged into any GitHub hosts. To log in, run: gh auth login",
        1,
    );
    assert_eq!(
        p.ferrule(&["run", "preflight"]).text(),
        "preflight=refused reason=gh-login hint=run gh auth login, then start again\nexit=1"
    );
}

/// RU-E-036 — a `gh` that fails for another reason is refused with its error.
#[test]
fn it_preflight_refuses_an_unknown_gh_state() {
    let p = Project::new();
    p.gh.serve_err(&["auth", "status"], "error connecting to api.github.com", 1);
    let got = p.ferrule(&["run", "preflight"]).text();
    assert!(
        got.starts_with(
            "preflight=refused reason=gh-unknown detail=\"error connecting to api.github.com\" hint="
        ),
        "{got}"
    );
    assert!(got.ends_with("exit=1"), "{got}");
}

/// RU-E-037 — a repository not on GitHub gets no `gh` check.
#[test]
fn it_preflight_skips_gh_off_github() {
    let p = Project::new();
    let toml = p.root.join(".ferrule/ferrule.toml");
    let body = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(&toml, format!("{body}\n[backend]\nhost = \"bitbucket\"\n")).unwrap();
    assert_eq!(
        p.ok(&["run", "preflight"]),
        "preflight=ok gh=skipped host=bitbucket"
    );
    assert!(!p.gh.log().contains("auth status"), "{}", p.gh.log());
}

/// RU-E-038 — a live check does not start while a code stage has no logged commit.
#[test]
fn it_live_check_start_refuses_an_open_stage() {
    let p = Project::new();
    through_gate2(&p);
    p.ok(&["gate", "approve", "demo", "gate2", "--live-repo", "o/r"]);
    seed_log(&p.root, "2026-10-05T09:00", "demo.s1", &["commit=abc1234"]);
    let got = p.ferrule(&["run", "live-check", "demo", "start"]).text();
    assert!(
        got.starts_with("live-check=refused reason=open-stage stage=s2 hint="),
        "{got}"
    );
    assert_eq!(shell_hook(&p, "gh api -X POST repos/o/r/issues"), "deny");
}

/// A brief of `n` new entries, replacing the fixture's.
fn brief(p: &Project, n: usize) {
    let text = "## R1 — new · requirements\nEntry.\n\n".repeat(n);
    std::fs::write(
        p.run_dir().join("spec-diff.md"),
        format!("# demo — spec diff (rev 5)\n\n{text}"),
    )
    .unwrap();
}

/// GA-R-119 — `gate approve` has no `--lane` flag.
#[test]
fn it_gate_approve_has_no_lane_flag() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate1", "--lane", "full"])
            .text(),
        "exit=2"
    );
}

/// GA-R-132, GA-E-023 — `gate approve` has no `delta` gate.
#[test]
fn it_gate_approve_has_no_delta_gate() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "delta"]).text(),
        "exit=2"
    );
}

/// GA-R-143 — `gate approve` has no `gate3` gate; the card is unchanged.
#[test]
fn it_gate_approve_has_no_gate3_gate() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    let before = p.ferrule(&["board", "show", "demo"]).text();
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate3"]).text(),
        "exit=2"
    );
    assert_eq!(p.ferrule(&["board", "show", "demo"]).text(), before);
}

/// GA-R-129 — `arch --plan-stop` records `plan-stop: yes`; any other gate
/// takes it as a usage error.
#[test]
fn it_arch_plan_stop_records_field() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    assert_eq!(
        p.ferrule(&["gate", "approve", "demo", "gate1", "--plan-stop"])
            .text(),
        "exit=2"
    );
    assert_eq!(p.field("demo", "plan-stop"), "");
    p.ok(&["gate", "approve", "demo", "arch", "--plan-stop"]);
    assert_eq!(p.field("demo", "plan-stop"), "yes");
}

/// RU-R-075 — an approval logs `approved=<gate>` on the run card, a
/// repeated one too.
#[test]
fn it_gate_approve_logs_approved() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["gate", "approve", "demo", "gate1"]);
    p.ok(&["gate", "approve", "demo", "arch"]);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(shown.contains(" approved=gate1\n"), "{shown}");
    assert_eq!(shown.matches(" approved=arch").count(), 2, "{shown}");
}

/// A design check's result file for the demo run, stamped for the fixture's
/// current revisions.
fn check_file(p: &Project, file: &str, findings: &[&str]) {
    check_file_at(p, file, findings, 1);
}

/// A design check's result file stamped with `architecture.md` revision `rev`.
fn check_file_at(p: &Project, file: &str, findings: &[&str], rev: u32) {
    use std::fmt::Write as _;
    let items = findings.iter().fold(String::new(), |mut s, f| {
        let _ = writeln!(s, "- {f}");
        s
    });
    std::fs::write(
        p.run_dir().join(file),
        format!(
            "# demo — check\nChecked: spec-diff.md rev 5, architecture.md rev {rev}\n## Paraphrase\nx\nFindings:\n{items}"
        ),
    )
    .unwrap();
}

/// Both result files of a check run on `architecture.md` revision `rev`.
fn check_run(p: &Project, rev: u32, comprehension: Option<&[&str]>, zoom_out: Option<&[&str]>) {
    for (file, f) in [
        ("check-comprehension.md", comprehension),
        ("check-zoom-out.md", zoom_out),
    ] {
        match f {
            Some(f) => check_file_at(p, file, f, rev),
            None => {
                let _ = std::fs::remove_file(p.run_dir().join(file));
            }
        }
    }
}

/// The architect's revision: `architecture.md` moves to `(rev n)`.
fn revise(p: &Project, n: u32) {
    let doc = p.run_dir().join("architecture.md");
    let text = std::fs::read_to_string(&doc).unwrap();
    std::fs::write(
        &doc,
        text.replacen(&format!("(rev {})", n - 1), &format!("(rev {n})"), 1),
    )
    .unwrap();
}

/// A project at the architecture stop with the check loop started.
fn loop_project() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["gate", "approve", "demo", "gate1"]);
    p.ok(&["gate", "ready", "demo", "arch"]);
    p
}

fn next_checks(p: &Project) -> String {
    p.ok(&["gate", "next", "demo", "checks", "status=done"])
}

fn both_checks(p: &Project) {
    check_file(p, "check-comprehension.md", &["a", "b"]);
    check_file(p, "check-zoom-out.md", &["z"]);
}

/// GA-R-165 — approving the architecture stop logs one `design-check` event
/// per check, before `approved=arch`.
#[test]
fn it_arch_approve_logs_one_design_check_per_check() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["gate", "approve", "demo", "gate1"]);
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    let c = shown
        .find(" design-check scope=comprehension findings=2 changed=0")
        .unwrap_or_else(|| panic!("{shown}"));
    let z = shown
        .find(" design-check scope=zoom-out findings=1 changed=0")
        .unwrap_or_else(|| panic!("{shown}"));
    let a = shown.find(" approved=arch").unwrap();
    assert!(c < a && z < a, "{shown}");
}

/// GA-R-165 — the epic stop logs the events too.
#[test]
fn it_epic_approve_logs_design_checks() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "kind=epic"]);
    p.ok(&["gate", "approve", "demo", "gate1"]);
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "epic"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches(" design-check scope=").count(), 2, "{shown}");
}

/// GA-R-170 — the approval removes both result files.
#[test]
fn it_approve_removes_check_result_files() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    assert!(!p.run_dir().join("check-comprehension.md").exists());
    assert!(!p.run_dir().join("check-zoom-out.md").exists());
}

/// GA-R-167 — a check without a result logs no event.
#[test]
fn it_approve_without_one_result_logs_only_the_other() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    check_file(&p, "check-zoom-out.md", &["z"]);
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("- comprehension: did not run"), "{arch}");
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(
        shown.matches(" design-check scope=zoom-out").count(),
        1,
        "{shown}"
    );
    assert!(!shown.contains("scope=comprehension"), "{shown}");
}

/// GA-E-038 — a repeated approval logs no further event.
#[test]
fn it_repeated_arch_approve_logs_no_design_check() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches(" design-check scope=").count(), 2, "{shown}");
}

/// GA-E-032 — a stop shown again after a rerun logs only the last showing.
#[test]
fn it_resumed_stop_logs_only_the_last_showing() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    check_file(&p, "check-comprehension.md", &["a"]);
    check_file(&p, "check-comprehension.md", &["a", "b", "c"]);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches(" design-check scope=").count(), 1, "{shown}");
    assert!(
        shown.contains("scope=comprehension findings=3 changed=0"),
        "{shown}"
    );
}

/// GA-R-165 — the combined early stop's approval logs the events.
#[test]
fn it_combined_stop_approve_logs_design_checks() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    brief(&p, 2);
    std::fs::write(
        p.run_dir().join("review.verdict.md"),
        "Verdict: clean — ready for approval\n",
    )
    .unwrap();
    p.ok(&["gate", "next", "demo", "gate1", "status=ready"]);
    both_checks(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert_eq!(shown.matches(" design-check scope=").count(), 2, "{shown}");
}

/// A run at gate 1 with both checks' results: comprehension C1-C2, zoom-out Z1.
fn change_project() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["gate", "approve", "demo", "gate1"]);
    both_checks(&p);
    p
}

fn design_lines(p: &Project) -> usize {
    p.ok(&["board", "show", "demo"])
        .matches(" design-check scope=")
        .count()
}

/// GA-R-168, GA-R-166 — a `change` answer naming findings logs both checks
/// with the named count and leaves `arch` unset.
#[test]
fn it_gate_change_counts_named_findings() {
    let p = change_project();
    let got = p.ok(&[
        "gate", "change", "demo", "arch", "--", "change", "C2", "and", "Z1",
    ]);
    assert!(
        got.contains("change=done gate=arch comprehension=2/1 zoom-out=1/1"),
        "{got}"
    );
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("design-check scope=comprehension findings=2 changed=1"),
        "{shown}"
    );
    assert!(
        shown.contains("design-check scope=zoom-out findings=1 changed=1"),
        "{shown}"
    );
    assert_eq!(p.field("demo", "arch"), "");
}

/// GA-E-031, GA-E-030 — an answer naming no finding logs `changed=0`.
#[test]
fn it_gate_change_without_named_finding_logs_zero() {
    let p = change_project();
    let got = p.ok(&["gate", "change", "demo", "arch", "--", "rename the module"]);
    assert!(got.contains("comprehension=2/0 zoom-out=1/0"), "{got}");
}

/// GA-E-033, GA-E-034, GA-E-035, GA-E-036 — finding IDs match as
/// case-insensitive whole words, once each, shown only.
#[test]
fn it_gate_change_matches_ids_as_words() {
    let p = change_project();
    let got = p.ok(&["gate", "change", "demo", "arch", "--", "c2, (z1) C20 C2 C9"]);
    assert!(got.contains("comprehension=2/1 zoom-out=1/1"), "{got}");
}

/// GA-R-171 — `change` keeps both result files and ends each logged one
/// with the `Logged: change` line.
#[test]
fn it_gate_change_keeps_check_result_files() {
    let p = change_project();
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    for file in ["check-comprehension.md", "check-zoom-out.md"] {
        let text = std::fs::read_to_string(p.run_dir().join(file)).unwrap();
        assert_eq!(text.lines().last(), Some("Logged: change"), "{text}");
    }
}

/// GA-E-039 — a marked result logs no further event on a second `change`
/// or on `approve`.
#[test]
fn it_second_answer_logs_a_marked_result_once() {
    let p = change_project();
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    let before = design_lines(&p);
    assert_eq!(before, 2);
    let got = p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    assert!(
        got.contains("comprehension=logged zoom-out=logged"),
        "{got}"
    );
    assert_eq!(design_lines(&p), before);
    p.ok(&["gate", "approve", "demo", "arch"]);
    assert_eq!(design_lines(&p), before);
}

/// GA-R-173, S2 — `change` prints the relay line naming the result files
/// present, or `none`.
#[test]
fn it_gate_change_relays_the_check_result_paths() {
    let p = change_project();
    let got = p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    assert!(
        got.contains(
            "do: relay to the architect: C1 · check results: .ferrule/runs/demo/check-comprehension.md, .ferrule/runs/demo/check-zoom-out.md"
        ),
        "{got}"
    );
    let p = change_project();
    std::fs::remove_file(p.run_dir().join("check-comprehension.md")).unwrap();
    std::fs::remove_file(p.run_dir().join("check-zoom-out.md")).unwrap();
    let got = p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    assert!(got.contains("· check results: none"), "{got}");
}

/// GA-R-174, S1 — `ready` removes both result files `change` kept; an absent
/// file is no error; an unknown gate is a usage error.
#[test]
fn it_gate_ready_removes_check_result_files() {
    let p = change_project();
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    assert!(p.run_dir().join("check-comprehension.md").exists());
    assert!(p.run_dir().join("check-zoom-out.md").exists());
    let got = p.ok(&["gate", "ready", "demo", "arch"]);
    assert!(
        got.contains("ready=done gate=arch removed=2 run=1"),
        "{got}"
    );
    assert!(!p.run_dir().join("check-comprehension.md").exists());
    assert!(!p.run_dir().join("check-zoom-out.md").exists());
    let got = p.ok(&["gate", "ready", "demo", "arch"]);
    assert!(got.contains("removed=0"), "{got}");
    let out = p.ferrule(&["gate", "ready", "demo", "gate2"]).output();
    assert_eq!(out.status.code(), Some(2));
}

/// Writes `check-loop.md` into the run directory.
fn loop_file(p: &Project, text: &str) {
    std::fs::write(p.run_dir().join("check-loop.md"), text).unwrap();
}

const PASSED_BACK: &str = "Run: 1\nPassed back: 1\nResults: comprehension 2, zoom-out 1\nPassed:\n- C1 a\n- C2 b\n- Z1 z\nFixed: comprehension 0, zoom-out 0\nNeeds user:\n";

/// GA-R-183 — `ready` after a pass-back logs one round event per check with a
/// result and advances the loop.
#[test]
fn it_gate_ready_after_a_pass_back_logs_round_events() {
    let p = change_project();
    loop_file(&p, PASSED_BACK);
    let got = p.ok(&["gate", "ready", "demo", "arch", "--fixed", "C1,Z1"]);
    assert!(
        got.contains("ready=done gate=arch removed=2 run=2"),
        "{got}"
    );
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("design-check scope=comprehension findings=2 fixed=1 round=1"),
        "{shown}"
    );
    assert!(
        shown.contains("design-check scope=zoom-out findings=1 fixed=1 round=1"),
        "{shown}"
    );
    let text = std::fs::read_to_string(p.run_dir().join("check-loop.md")).unwrap();
    assert!(text.contains("Run: 2\nPassed back: -\n"), "{text}");
    assert!(
        text.contains("Fixed: comprehension 1, zoom-out 1\n"),
        "{text}"
    );
}

/// GA-R-178 — a finding the architect names neither fixed nor marked counts as
/// not fixed.
#[test]
fn it_gate_ready_counts_an_unnamed_finding_as_not_fixed() {
    let p = change_project();
    loop_file(&p, PASSED_BACK);
    p.ok(&["gate", "ready", "demo", "arch", "--fixed", "C1"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("design-check scope=comprehension findings=2 fixed=1 round=1"),
        "{shown}"
    );
    assert!(
        shown.contains("design-check scope=zoom-out findings=1 fixed=0 round=1"),
        "{shown}"
    );
}

/// GA-R-178 — a malformed finding ID is a usage error that removes nothing and
/// logs nothing.
#[test]
fn it_gate_ready_refuses_a_malformed_finding_id() {
    let p = change_project();
    loop_file(&p, PASSED_BACK);
    let before = design_lines(&p);
    let out = p
        .ferrule(&["gate", "ready", "demo", "arch", "--fixed", "C01"])
        .output();
    assert_eq!(out.status.code(), Some(2));
    assert!(p.run_dir().join("check-comprehension.md").exists());
    assert_eq!(design_lines(&p), before);
    let out = p
        .ferrule(&["gate", "ready", "demo", "arch", "--needs-user", "X1"])
        .output();
    assert_eq!(out.status.code(), Some(2));
}

/// GA-R-180 — a `ready` without a pending pass-back restarts the loop at run 1
/// and ignores the flags.
#[test]
fn it_gate_ready_without_a_pass_back_restarts_the_loop() {
    let p = change_project();
    loop_file(
        &p,
        "Run: 2\nPassed back: -\nResults: comprehension -, zoom-out -\nPassed:\nFixed: comprehension 1, zoom-out 0\nNeeds user:\n",
    );
    let before = design_lines(&p);
    let got = p.ok(&["gate", "ready", "demo", "arch", "--fixed", "C1"]);
    assert!(got.contains("run=1"), "{got}");
    assert_eq!(design_lines(&p), before);
    let text = std::fs::read_to_string(p.run_dir().join("check-loop.md")).unwrap();
    assert!(text.contains("Run: 1\n"), "{text}");
    assert!(
        text.contains("Fixed: comprehension 0, zoom-out 0\n"),
        "{text}"
    );
}

/// GA-R-167 — a check without a result in the passed-back run logs no round
/// event.
#[test]
fn it_gate_ready_logs_no_round_event_for_a_check_without_result() {
    let p = change_project();
    loop_file(
        &p,
        "Run: 1\nPassed back: 1\nResults: comprehension -, zoom-out 1\nPassed:\n- Z1 z\nFixed: comprehension 0, zoom-out 0\nNeeds user:\n",
    );
    let before = design_lines(&p);
    p.ok(&["gate", "ready", "demo", "arch", "--fixed", "C1,Z1"]);
    assert_eq!(design_lines(&p), before + 1);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("scope=zoom-out findings=1 fixed=1 round=1"),
        "{shown}"
    );
}

/// A finding named in `--needs-user` is copied from the passed list into the
/// loop file.
#[test]
fn it_gate_ready_copies_needs_user_findings() {
    let p = change_project();
    loop_file(&p, PASSED_BACK);
    p.ok(&["gate", "ready", "demo", "arch", "--needs-user", "Z1,C9"]);
    let text = std::fs::read_to_string(p.run_dir().join("check-loop.md")).unwrap();
    assert!(text.contains("Needs user:\n- Z z\n"), "{text}");
    assert!(!text.contains("- C "), "{text}");
}

/// GA-R-175 — `ready` refuses what `change` refuses and removes nothing.
#[test]
fn it_gate_ready_refusals() {
    let p = change_project();
    let refused = |args: &[&str], reason: &str| {
        let out = p.ferrule(args).output();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            text.contains(&format!("ready=refused reason={reason}")),
            "{text}"
        );
        assert!(p.run_dir().join("check-comprehension.md").exists());
        assert!(p.run_dir().join("check-zoom-out.md").exists());
    };
    refused(&["gate", "ready", "ghost", "arch"], "card");
    refused(&["gate", "ready", "demo", "epic"], "order");
    p.ok(&["board", "set", "demo", "kind=epic"]);
    p.ok(&["board", "move", "demo", "inreview"]);
    refused(&["gate", "ready", "demo", "epic"], "state");
    let p = change_project();
    p.ok(&["gate", "approve", "demo", "arch"]);
    both_checks(&p);
    let out = p.ferrule(&["gate", "ready", "demo", "arch"]).output();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ready=refused reason=answered"), "{text}");
    assert!(p.run_dir().join("check-comprehension.md").exists());
    assert!(p.run_dir().join("check-zoom-out.md").exists());
}

/// S4 — after `ready`, a rerun that wrote one result leaves the other check
/// as did not run, and approve logs just the one.
#[test]
fn it_failed_rerun_shows_no_stale_findings() {
    let p = change_project();
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    p.ok(&["gate", "ready", "demo", "arch"]);
    check_file(&p, "check-comprehension.md", &["n"]);
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("- zoom-out: did not run"), "{arch}");
    assert!(!arch.contains("- Z1"), "{arch}");
    let before = design_lines(&p);
    p.ok(&["gate", "approve", "demo", "arch"]);
    assert_eq!(design_lines(&p), before + 1);
}

/// S5 — the epic stop keeps the results on `change` until `ready`.
#[test]
fn it_epic_stop_keeps_check_results_until_ready() {
    let p = change_project();
    p.ok(&["board", "set", "demo", "kind=epic"]);
    p.ok(&["gate", "change", "demo", "epic", "--", "x"]);
    assert!(p.run_dir().join("check-comprehension.md").exists());
    assert!(p.run_dir().join("check-zoom-out.md").exists());
    let got = p.ok(&["gate", "ready", "demo", "epic"]);
    assert!(got.contains("removed=2"), "{got}");
}

/// GA-R-166, GA-R-174, S3 — after a revision the stop shows the new results; an approve
/// logs them with `changed=0`.
#[test]
fn it_gate_change_after_revision_shows_new_results() {
    let p = change_project();
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    p.ok(&["gate", "ready", "demo", "arch"]);
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("- comprehension: did not run"), "{arch}");
    assert!(arch.contains("- zoom-out: did not run"), "{arch}");
    let doc = p.run_dir().join("architecture.md");
    let text = std::fs::read_to_string(&doc).unwrap();
    assert!(text.contains("(rev 1)"), "{text}");
    std::fs::write(&doc, text.replacen("(rev 1)", "(rev 2)", 1)).unwrap();
    for (file, items) in [
        ("check-comprehension.md", vec!["a", "b", "c"]),
        ("check-zoom-out.md", vec!["z", "y"]),
    ] {
        check_file(&p, file, &items);
        let path = p.run_dir().join(file);
        let t = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            t.replace("architecture.md rev 1", "architecture.md rev 2"),
        )
        .unwrap();
    }
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("- comprehension: 3 findings"), "{arch}");
    p.ok(&["gate", "approve", "demo", "arch"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("scope=comprehension findings=3 changed=0"),
        "{shown}"
    );
    assert!(
        shown.contains("scope=zoom-out findings=2 changed=0"),
        "{shown}"
    );
}

/// GA-E-037 — a stop already answered refuses and logs nothing.
#[test]
fn it_gate_change_refuses_an_answered_stop() {
    let p = change_project();
    p.ok(&["gate", "approve", "demo", "arch"]);
    let before = design_lines(&p);
    both_checks(&p);
    let out = p
        .ferrule(&["gate", "change", "demo", "arch", "--", "C1"])
        .output();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("change=refused reason=answered"), "{text}");
    assert_eq!(design_lines(&p), before);
}

/// GA-R-168 — refusals: no card, epic order, state.
#[test]
fn it_gate_change_refusals() {
    let p = change_project();
    let refused = |args: &[&str], reason: &str| {
        let out = p.ferrule(args).output();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            text.contains(&format!("change=refused reason={reason}")),
            "{text}"
        );
    };
    refused(&["gate", "change", "ghost", "arch", "--", "x"], "card");
    refused(&["gate", "change", "demo", "epic", "--", "x"], "order");
    p.ok(&["board", "set", "demo", "kind=epic"]);
    p.ok(&["board", "move", "demo", "inreview"]);
    refused(&["gate", "change", "demo", "epic", "--", "x"], "state");
}

/// GA-R-168 — an unknown gate or a missing answer is a usage error.
#[test]
fn it_gate_change_usage_errors() {
    let p = change_project();
    for args in [
        &["gate", "change", "demo", "gate2", "--", "x"][..],
        &["gate", "change", "demo", "arch"][..],
    ] {
        let out = p.ferrule(args).output();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

/// S12 — a brief of 2 entries has one combined early stop: gate 1 goes to
/// the architect, the architecture stop approves the brief, gate 2 is a notice.
#[test]
fn it_small_brief_one_combined_stop() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    brief(&p, 2);
    std::fs::write(
        p.run_dir().join("review.verdict.md"),
        "Verdict: clean — ready for approval\n",
    )
    .unwrap();
    let gate1 = p.ok(&["gate", "next", "demo", "gate1", "status=ready"]);
    assert!(gate1.contains("next=arch"), "{gate1}");
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("- approve the brief"), "{arch}");
    p.ok(&["gate", "approve", "demo", "arch"]);
    assert_eq!(p.field("demo", "gate1"), "2026-10-05");
    assert_eq!(p.field("demo", "arch"), "2026-10-05");
    let gate2 = p.ok(&["gate", "next", "demo", "gate2", "status=new"]);
    assert!(gate2.contains("next=notice"), "{gate2}");
}

/// S502 — a card saved with `lane: fast` resumes by the brief's size, and no
/// stop names a lane.
#[test]
fn it_saved_lane_resumes_by_size() {
    let p = Project::new();
    let saved = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(saved.path().join("open")).unwrap();
    std::fs::write(
        saved.path().join("open/demo.md"),
        "---\nid: demo\nlane: fast\n---\n",
    )
    .unwrap();
    p.ok(&["board", "import", saved.path().to_str().unwrap()]);
    assert_eq!(p.field("demo", "lane"), "");
    std::fs::create_dir_all(p.run_dir()).unwrap();
    p.artifacts();
    brief(&p, 4);
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    p.ok(&["gate", "approve", "demo", "arch"]);
    let gate2 = p.ok(&["gate", "next", "demo", "gate2", "status=new"]);
    assert!(gate2.contains("next=stop reason=size"), "{gate2}");
    let prompt = p.ok(&["prompt", "render", "demo", "gate2"]);
    assert!(
        !arch.contains("lane") && !prompt.contains("lane"),
        "{arch}{prompt}"
    );
}

/// GA-R-129, S504 — a brief of 3 entries with the plan stop asked for keeps
/// gate 2's stop.
#[test]
fn it_small_brief_plan_stop() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    brief(&p, 3);
    p.ok(&["gate", "approve", "demo", "arch", "--plan-stop"]);
    let gate2 = p.ok(&["gate", "next", "demo", "gate2", "status=new"]);
    assert!(gate2.contains("next=stop reason=plan-stop"), "{gate2}");
}

/// S1 — the findings of the first check run go back to the architect; after
/// the revision a clean run ends the loop and the stop shows the counts.
#[test]
fn it_check_loop_fixes_findings_before_the_stop() {
    let p = loop_project();
    check_run(&p, 1, Some(&["a", "b"]), Some(&["z"]));
    let got = next_checks(&p);
    assert!(got.contains("next=pass-back run=1"), "{got}");
    revise(&p, 2);
    let got = p.ok(&[
        "gate",
        "ready",
        "demo",
        "arch",
        "--fixed",
        "C1,Z1",
        "--needs-user",
        "-",
    ]);
    assert!(got.contains("run=2"), "{got}");
    check_run(&p, 2, Some(&[]), Some(&[]));
    let got = next_checks(&p);
    assert!(got.contains("next=stop"), "{got}");
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(
        arch.contains("- comprehension: none found")
            && arch.contains(".ferrule/runs/demo/check-comprehension.md · runs 2, fixed 1\n"),
        "{arch}"
    );
    assert!(
        arch.contains(".ferrule/runs/demo/check-zoom-out.md · runs 2, fixed 1\n"),
        "{arch}"
    );
    assert!(!arch.contains("cap reached"), "{arch}");
}

/// S2 — the third run with findings ends the loop; the stop shows the
/// findings in full and the cap on both check lines.
#[test]
fn it_check_loop_stops_at_the_cap_with_findings() {
    let p = loop_project();
    for rev in 1..=3 {
        check_run(&p, rev, Some(&["a", "b"]), Some(&["z"]));
        let got = next_checks(&p);
        if rev < 3 {
            assert!(got.contains(&format!("next=pass-back run={rev}")), "{got}");
            revise(&p, rev + 1);
            p.ok(&["gate", "ready", "demo", "arch"]);
        } else {
            assert!(got.contains("next=stop"), "{got}");
        }
    }
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(
        arch.contains("check-comprehension.md · runs 3, fixed 0 · cap reached\n"),
        "{arch}"
    );
    assert!(
        arch.contains("check-zoom-out.md · runs 3, fixed 0 · cap reached\n"),
        "{arch}"
    );
    for f in ["- C1 a", "- C2 b", "- Z1 z"] {
        assert!(arch.contains(f), "{arch}");
    }
}

/// S3, GA-R-179 — a finding the architect marked for the user is shown at
/// the stop although the next run did not report it.
#[test]
fn it_check_loop_shows_a_marked_finding_at_the_stop() {
    let p = loop_project();
    check_run(&p, 1, Some(&["a"]), Some(&["z"]));
    next_checks(&p);
    revise(&p, 2);
    p.ok(&[
        "gate",
        "ready",
        "demo",
        "arch",
        "--fixed",
        "C1",
        "--needs-user",
        "Z1",
    ]);
    check_run(&p, 2, Some(&[]), Some(&[]));
    let got = next_checks(&p);
    assert!(got.contains("next=stop"), "{got}");
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(arch.contains("\n- Z1 (needs user) z\n"), "{arch}");
}

/// S4, GA-R-157 — a check without a result in a run is run again; once both
/// report, the stop no longer says `did not run`.
#[test]
fn it_check_loop_reruns_a_check_without_result() {
    let p = loop_project();
    check_run(&p, 1, None, Some(&["z"]));
    let got = next_checks(&p);
    assert!(got.contains("next=pass-back run=1"), "{got}");
    revise(&p, 2);
    p.ok(&["gate", "ready", "demo", "arch", "--fixed", "Z1"]);
    check_run(&p, 2, Some(&[]), Some(&[]));
    let got = next_checks(&p);
    assert!(got.contains("next=stop"), "{got}");
    let arch = p.ok(&["prompt", "render", "demo", "arch"]);
    assert!(!arch.contains("did not run"), "{arch}");
}

/// S5 — a `change` answer and its `ready` restart the loop at run 1.
#[test]
fn it_check_loop_restarts_after_a_change() {
    let p = loop_project();
    loop_file(
        &p,
        "Run: 3\nPassed back: -\nResults: comprehension -, zoom-out -\nPassed:\nFixed: comprehension 1, zoom-out 2\nNeeds user:\n- C m\n",
    );
    check_run(&p, 1, Some(&["a"]), Some(&[]));
    p.ok(&["gate", "change", "demo", "arch", "--", "C1"]);
    let got = p.ok(&["gate", "ready", "demo", "arch"]);
    assert!(got.contains("run=1"), "{got}");
    let text = std::fs::read_to_string(p.run_dir().join("check-loop.md")).unwrap();
    assert!(text.contains("Run: 1\n"), "{text}");
    assert!(
        text.contains("Fixed: comprehension 0, zoom-out 0\nNeeds user:\n"),
        "{text}"
    );
    assert!(!text.contains("- C m"), "{text}");
}

/// GA-R-166 — a `change` answer counts the marked findings and can name them.
#[test]
fn it_gate_change_counts_marked_findings() {
    let p = change_project();
    loop_file(
        &p,
        "Run: 2\nPassed back: -\nResults: comprehension -, zoom-out -\nPassed:\nFixed: comprehension 0, zoom-out 0\nNeeds user:\n- C m\n",
    );
    p.ok(&["gate", "change", "demo", "arch", "--", "fix C3"]);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(
        shown.contains("design-check scope=comprehension findings=3 changed=1"),
        "{shown}"
    );
    assert!(
        shown.contains("design-check scope=zoom-out findings=1 changed=0"),
        "{shown}"
    );
}

fn put(dir: &Path, path: &str, text: &str) {
    let full = dir.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn staged(wt: &Path) -> String {
    git(wt, &["diff", "--cached", "--name-only"])
}

/// GW-R-123, S3 — `--add` paths are staged before the commit, with a card and with `--no-run`.
#[test]
fn it_stage_commit_stages_its_add_paths() {
    let p = stage_project();
    let wt = p.worktree();
    put(&wt, "a.txt", "a\n");
    put(&wt, "sub/b.txt", "b\n");
    let got = in_dir(
        &p,
        &wt,
        &[
            "stage",
            "commit",
            "demo.s1",
            "-m",
            "x",
            "--add",
            "a.txt",
            "sub/b.txt",
        ],
    );
    assert!(
        got.starts_with("commit=") && got.ends_with("exit=0"),
        "{got}"
    );
    let shown = git(&wt, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(shown, "a.txt\nsub/b.txt");

    put(&wt, "c.txt", "c\n");
    let got = in_dir(
        &p,
        &wt,
        &["stage", "commit", "--no-run", "--add", "c.txt", "-m", "y"],
    );
    assert!(
        got.starts_with("commit=done") && got.ends_with("exit=0"),
        "{got}"
    );
    assert_eq!(
        git(&wt, &["show", "--name-only", "--format=", "HEAD"]),
        "c.txt"
    );
}

/// GW-R-124 — the first path git cannot stage is named, and nothing is staged or committed.
#[test]
fn it_stage_commit_refuses_an_unstageable_add_path() {
    let p = stage_project();
    let wt = p.worktree();
    put(&wt, ".gitignore", "ign.txt\n");
    git(&wt, &["add", ".gitignore"]);
    git(&wt, &["commit", "-q", "-m", "ignore"]);
    let head = git(&wt, &["rev-parse", "HEAD"]);
    put(&wt, "a.txt", "a\n");
    put(&wt, "ign.txt", "i\n");
    for (paths, bad) in [
        (
            &["a.txt", "missing.txt", "../outside.txt"][..],
            "missing.txt",
        ),
        (&["a.txt", "ign.txt"][..], "ign.txt"),
    ] {
        let mut args = vec!["stage", "commit", "demo.s1", "-m", "x", "--add"];
        args.extend(paths);
        let got = in_dir(&p, &wt, &args);
        let line = format!("commit=refused reason=add path={bad} hint=");
        assert!(got.starts_with(&line), "{got}");
        assert!(got.ends_with("exit=1"), "{got}");
        assert_eq!(staged(&wt), "");
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]), head);
    }
}

/// GW-R-125 — `--add` conflicts with `--adopt`.
#[test]
fn it_stage_commit_add_conflicts_with_adopt() {
    let p = stage_project();
    let wt = p.worktree();
    put(&wt, "a.txt", "a\n");
    let out = p
        .ferrule(&[
            "stage", "commit", "demo.s1", "--adopt", "HEAD", "--add", "a.txt",
        ])
        .cwd(&wt)
        .output();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot be used with"), "{err}");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(staged(&wt), "");
}

/// GW-R-126 — a refusal of main, card, state or branch stages none of the `--add` paths.
#[test]
fn it_stage_commit_early_refusal_stages_no_add_path() {
    let p = stage_project();
    let wt = p.worktree();
    put(&wt, "a.txt", "a\n");
    put(&p.root, "a.txt", "a\n");
    p.ok(&["board", "new", "demo.s2", "title=B"]);
    let cases: [(&Path, &[&str], &str); 3] = [
        (
            &wt,
            &["stage", "commit", "demo.s9", "-m", "x", "--add", "a.txt"],
            "reason=card",
        ),
        (
            &wt,
            &["stage", "commit", "demo.s2", "-m", "x", "--add", "a.txt"],
            "reason=state",
        ),
        (
            &p.root,
            &["stage", "commit", "--no-run", "--add", "a.txt", "-m", "x"],
            "reason=main",
        ),
    ];
    for (cwd, args, reason) in cases {
        let got = in_dir(&p, cwd, args);
        assert!(
            got.starts_with(&format!("commit=refused {reason}")),
            "{args:?}: {got}"
        );
        assert_eq!(staged(&wt), "", "{reason}");
        assert_eq!(
            git(&p.root, &["diff", "--cached", "--name-only"]),
            "",
            "{reason}"
        );
    }
    git(&wt, &["checkout", "-q", "--detach"]);
    let got = in_dir(
        &p,
        &wt,
        &["stage", "commit", "demo.s1", "-m", "x", "--add", "a.txt"],
    );
    assert!(got.starts_with("commit=refused reason=branch"), "{got}");
    assert_eq!(staged(&wt), "");
    git(&wt, &["checkout", "-q", "feat/demo"]);
}

/// GW-R-126 — a refusal for a rebase in progress stages none of the `--add` paths.
#[test]
fn it_stage_commit_rebasing_stages_no_add_path() {
    let p = pushed_s1();
    conflicted(&p);
    let wt = p.worktree();
    put(&wt, "extra.txt", "e\n");
    let got = p.in_wt(&[
        "stage",
        "commit",
        "demo.s1",
        "-m",
        "x",
        "--add",
        "extra.txt",
    ]);
    assert!(
        got.starts_with("commit=refused reason=rebasing hint="),
        "{got}"
    );
    assert_eq!(
        git(&wt, &["diff", "--cached", "--name-only", "--", "extra.txt"]),
        ""
    );
}

/// GW-E-046 — a refusal after staging leaves the `--add` paths staged and HEAD unchanged.
#[test]
fn it_stage_commit_refused_after_staging_leaves_add_paths_staged() {
    let p = rust_project();
    let head = head_of(&p);
    write_tests(
        &p,
        &module_of(&[("t_gone", SAME), ("t_changed", SAME), ("t_new", SAME)]),
    );
    let got = commit_in(&p, &["--add", "src/lib.rs"]);
    assert!(
        got.starts_with("commit=refused reason=test-unproven tests=t_new"),
        "{got}"
    );
    assert_eq!(staged(&p.worktree()), "src/lib.rs");
    assert_eq!(head_of(&p), head);

    let p = rust_project();
    let head = head_of(&p);
    write_tests(&p, &module_of(&[("t_changed", SAME)]));
    let got = commit_in(&p, &["--replaced", "t_other=t_x", "--add", "src/lib.rs"]);
    assert!(
        got.starts_with("commit=refused reason=test-unreplaced tests=t_gone"),
        "{got}"
    );
    assert_eq!(staged(&p.worktree()), "src/lib.rs");
    assert_eq!(head_of(&p), head);
}

/// Resolves the conflict `merge_conflict` stopped on and stages it.
fn resolve_conflict(p: &Project) {
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "resolved\n").unwrap();
    git(&wt, &["add", "src/client.rs"]);
}

/// GW-R-144, GW-R-050, S1 — a run whose base was merged through ferrule pushes the merge head without force.
#[test]
fn it_merged_run_pushes_without_force() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    let head = wt_head(&p);
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={head} checks=fast")),
        "{pushed}"
    );
    assert!(!pushed.contains("forced"), "{pushed}");
    assert_eq!(p.origin_head("feat/demo"), head);
}

/// GW-R-050 — a rebase followed by a merge still pushes with force.
#[test]
fn it_push_after_a_rebase_and_a_merge_still_forces() {
    let (p, _) = rebased_after_push();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
    assert!(pushed.contains("forced"), "{pushed}");
}

/// GW-R-149, GW-R-144, S2 — a conflict resolved and staged is concluded, recorded and pushed.
#[test]
fn it_resolved_merge_conflict_pushes() {
    let p = pushed_s1();
    merge_conflict(&p);
    resolve_conflict(&p);
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=recorded "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
}

/// GW-R-141, GW-R-144, GW-E-002, S4 — a merge made by hand refuses the push until the merge command records it.
#[test]
fn it_hand_merge_recorded_then_pushed() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    assert!(raw_merge(&p, "main").status.success());
    let refused = push_text(&p);
    assert!(refused.starts_with("push=refused reason=sha "), "{refused}");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=recorded "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
}

/// S6 — a stage committed on top of a merge pushes.
#[test]
fn it_stage_commit_after_a_merge_pushes() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    let merged = wt_head(&p);
    p.ok(&["board", "move", "demo.s2", "inprogress"]);
    std::fs::write(p.worktree().join("src/tab.rs"), "tab\n").unwrap();
    p.ok(&["board", "move", "demo.s2", "inreview"]);
    let done = p.in_wt(&[
        "stage",
        "commit",
        "demo.s2",
        "--add",
        "src/tab.rs",
        "-m",
        "tab",
    ]);
    assert!(done.starts_with("commit=done sha="), "{done}");
    assert_eq!(
        git(&p.worktree(), &["rev-parse", "--short", "HEAD^1"]),
        merged
    );
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
}

/// GW-R-102 — a stage pushed before a merge still verifies done after it.
#[test]
fn it_merge_keeps_earlier_pushes_verifying() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    p.ok(&["board", "move", "demo.s1", "done"]);
}

/// GW-R-049 — reconcile after a recorded merge and its push is clean.
#[test]
fn it_merged_run_reconciles_clean() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done "), "{pushed}");
    let got = p.ok(&["run", "reconcile", "demo", "--local"]);
    assert!(got.contains("reconcile=clean"), "{got}");
}

/// GW-E-058 — a hand commit on top of a hand merge stays refused.
#[test]
fn it_hand_commit_on_a_hand_merge_stays_refused() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    assert!(raw_merge(&p, "main").status.success());
    let wt = p.worktree();
    std::fs::write(wt.join("hand.txt"), "x\n").unwrap();
    git(&wt, &["add", "hand.txt"]);
    git(&wt, &["commit", "-qm", "outside"]);
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=unchanged "), "{got}");
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=refused reason=sha "), "{pushed}");
}

/// GW-E-059 — adopting a commit made after a recorded merge is refused as unlogged.
#[test]
fn it_adopt_on_a_recorded_merge_is_unlogged() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=done "), "{got}");
    p.ok(&["board", "move", "demo.s2", "inprogress"]);
    p.ok(&["board", "move", "demo.s2", "inreview"]);
    let wt = p.worktree();
    std::fs::write(wt.join("src/tab.rs"), "tab\n").unwrap();
    git(&wt, &["add", "src/tab.rs"]);
    git(&wt, &["commit", "-qm", "tab"]);
    let got = p.in_wt(&["stage", "commit", "demo.s2", "--adopt", "HEAD"]);
    assert!(got.starts_with("commit=refused reason=unlogged "), "{got}");
}

/// GW-E-061 — a rebase after a merge that resolved a conflict conflicts again.
#[test]
fn it_rebase_after_a_resolved_merge_conflicts_again() {
    let p = pushed_s1();
    merge_conflict(&p);
    resolve_conflict(&p);
    let got = merge(&p, &[]);
    assert!(got.starts_with("merge=recorded "), "{got}");
    push_main(&p, "b.txt", "b\n");
    let got = rebase(&p, &[]);
    assert!(got.starts_with("rebase=conflict "), "{got}");
}

/// Stdout and stderr of a run, then its exit code: an internal error goes to
/// stderr.
fn all_text(run: Run) -> String {
    let out = run.output();
    format!(
        "{}{}exit={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
        out.status.code().expect("exit code")
    )
}

/// `ferrule stage commit <args>` in the run's worktree, stderr included.
fn commit_all(p: &Project, args: &[&str]) -> String {
    let mut all = vec!["stage", "commit"];
    all.extend_from_slice(args);
    all_text(
        p.gh.on(Run::new(all))
            .env("CLAUDE_PROJECT_DIR", &p.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .cwd(p.worktree()),
    )
}

/// The internal error of a log line of `event` the board rejects.
fn assert_rejected(got: &str, event: &str, reason: &str) {
    assert!(got.ends_with("exit=4"), "{got}");
    assert!(got.contains("the log refused its own line"), "{got}");
    assert!(got.contains(&format!("event={event}")), "{got}");
    assert!(got.contains(&format!("reason={reason}")), "{got}");
    assert!(!got.contains("reason=card"), "{got}");
}

/// Tags `rev` in the run's worktree with a name of `len` characters.
fn long_tag(p: &Project, rev: &str, len: usize) -> String {
    let tag = "t".repeat(len);
    git(&p.worktree(), &["tag", &tag, rev]);
    tag
}

/// Fetches `main` into the run's worktree and returns the name of the fetched
/// branch, `origin/main`.
fn fetched_main(p: &Project) -> &'static str {
    git(&p.worktree(), &["fetch", "-q", "origin", "main"]);
    "origin/main"
}

/// Writes `script` as the hook `name` of the main checkout.
fn hook(p: &Project, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = p.root.join(".git/hooks");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A nested path longer than a log line.
fn long_path() -> (String, String) {
    let dir = format!("{}/{}", "a".repeat(60), "b".repeat(60));
    let file = format!("{dir}/{}.txt", "c".repeat(60));
    (dir, file)
}

/// GW-R-157, BO-R-029, S3 — a merge whose log line would be rejected starts
/// no merge and logs nothing.
#[test]
fn it_merge_with_a_rejected_line_changes_nothing() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    let tag = long_tag(&p, fetched_main(&p), 130);
    let (head, before) = (wt_head(&p), cards(&p));
    let got = all_text(merge_run(&p, &["--base", &tag]));
    assert_rejected(&got, "merge", "length");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
}

/// GW-R-157 — a resolved merge whose log line would be rejected is not
/// committed and stays in progress.
#[test]
fn it_resolved_merge_with_a_rejected_line_stays_in_progress() {
    let p = pushed_s1();
    merge_conflict(&p);
    let wt = p.worktree();
    std::fs::write(wt.join("src/client.rs"), "resolved\n").unwrap();
    git(&wt, &["add", "src/client.rs"]);
    let tag = long_tag(&p, "origin/main", 130);
    let (head, before) = (wt_head(&p), cards(&p));
    let got = all_text(merge_run(&p, &["--base", &tag]));
    assert_rejected(&got, "merge", "length");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
    git(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);
}

/// GW-R-158, BO-R-029, S4 — a rebase whose log line would be rejected is not
/// started and logs nothing.
#[test]
fn it_rebase_with_a_rejected_line_changes_nothing() {
    let p = pushed_s1();
    p.diverge_branch("main");
    let tag = long_tag(&p, fetched_main(&p), 130);
    let (head, before) = (wt_head(&p), cards(&p));
    let got = all_text(rebase_run(&p, &["--onto", &tag]));
    assert_rejected(&got, "rebase", "length");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
}

/// S6 — a run that has no card is still refused as one.
#[test]
fn it_merge_refuses_a_run_without_a_card() {
    let p = pushed_s1();
    let got = in_dir(&p, &p.worktree(), &["run", "merge", "nope"]);
    assert!(got.starts_with("merge=refused reason=card"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
}

/// GW-R-159, BO-R-029, S8 — a stage commit with a line the board would
/// reject commits and logs nothing.
#[test]
fn it_stage_commit_with_a_rejected_line_commits_nothing() {
    let p = rust_project();
    let (dir, file) = long_path();
    std::fs::create_dir_all(p.worktree().join(dir)).unwrap();
    std::fs::write(p.worktree().join(&file), "n\n").unwrap();
    git(&p.worktree(), &["add", &file]);
    let (head, before) = (head_of(&p), p.ok(&["board", "show", "demo.s1"]));
    let got = commit_all(&p, &["demo.s1", "-m", "x"]);
    assert_rejected(&got, "files-outside", "length");
    assert_eq!(head_of(&p), head);
    assert_eq!(p.ok(&["board", "show", "demo.s1"]), before);
    assert_eq!(
        git(&p.worktree(), &["diff", "--cached", "--name-only"]),
        file
    );
}

/// GW-R-159 — a stage commit on a run card, which takes no `commit=`,
/// commits nothing.
#[test]
fn it_stage_commit_on_a_run_card_commits_nothing() {
    let p = rust_project();
    seed_set(&p.root, "demo", &["gate2=2026-10-05"]);
    p.ok(&["board", "move", "demo", "inprogress"]);
    p.ok(&["board", "move", "demo", "inreview"]);
    std::fs::write(p.worktree().join("notes.txt"), "n\n").unwrap();
    git(&p.worktree(), &["add", "notes.txt"]);
    let (head, before) = (head_of(&p), p.ok(&["board", "show", "demo"]));
    let got = commit_all(&p, &["demo", "-m", "x"]);
    assert_rejected(&got, "commit", "scope");
    assert_eq!(head_of(&p), head);
    assert_eq!(p.ok(&["board", "show", "demo"]), before);
}

/// GW-R-160 — adopting a commit with a line the board rejects logs none of
/// its lines.
#[test]
fn it_adopt_with_a_rejected_line_logs_nothing() {
    let p = rust_project();
    let crate_sha = git(&p.worktree(), &["rev-parse", "--short", "HEAD"]);
    log_commit_of(&p, &crate_sha);
    let (dir, file) = long_path();
    std::fs::create_dir_all(p.worktree().join(dir)).unwrap();
    let head = outside_commit(&p, &[&file], "outside");
    let before = p.ok(&["board", "show", "demo.s1"]);
    let got = commit_all(&p, &["demo.s1", "--adopt", &head]);
    assert_rejected(&got, "files-outside", "length");
    assert_eq!(p.ok(&["board", "show", "demo.s1"]), before);
}

/// GW-E-062 — a line rejected after the commit is made answers
/// `card-log=failed`.
#[test]
fn it_stage_commit_reports_a_line_rejected_after_the_commit() {
    let p = rust_project();
    let bin = env!("CARGO_BIN_EXE_ferrule");
    hook(
        &p,
        "pre-commit",
        &format!("\"{bin}\" board move demo.s1 inprogress >/dev/null"),
    );
    std::fs::write(p.worktree().join("notes.txt"), "n\n").unwrap();
    git(&p.worktree(), &["add", "notes.txt"]);
    let head = head_of(&p);
    let got = commit_all(&p, &["demo.s1", "-m", "x"]);
    assert!(got.contains("card-log=failed"), "{got}");
    assert!(got.ends_with("exit=1"), "{got}");
    assert_ne!(head_of(&p), head);
}

/// GW-E-063 — a merge line at the limit is rejected after the merge when git
/// then abbreviates the new head to more characters.
#[test]
fn it_merge_with_a_longer_head_can_fail_after_the_merge() {
    let p = pushed_s1();
    push_main(&p, "a.txt", "a\n");
    // Timestamp, space, `merge=<h> base=<tag> from=<h>`: 160 characters.
    let len = 160 - 35 - 2 * wt_head(&p).len();
    let tag = long_tag(&p, fetched_main(&p), len);
    hook(&p, "pre-merge-commit", "git config core.abbrev 40");
    let got = all_text(merge_run(&p, &["--base", &tag]));
    assert_rejected(&got, "merge", "length");
    assert_eq!(parents(&p), 2);
}

/// GW-E-064 — the rebase line is checked even when the rebase would leave
/// nothing to log.
#[test]
fn it_rebase_checks_the_line_even_when_nothing_changes() {
    let p = pushed_s1();
    let tag = long_tag(&p, fetched_main(&p), 130);
    let (head, before) = (wt_head(&p), cards(&p));
    let got = all_text(rebase_run(&p, &["--onto", &tag]));
    assert_rejected(&got, "rebase", "length");
    assert_eq!(wt_head(&p), head);
    assert_eq!(cards(&p), before);
}

/// The run's output, its exit code and what it wrote to stderr.
fn failed(run: Run) -> (String, Option<i32>, String) {
    let out = run.output();
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// RU-R-092, RU-R-093 — `ci wait` that cannot write `ci.log` ends with exit
/// 4, names the file and blames no host.
#[test]
fn it_ci_wait_names_an_unwritable_log() {
    let (p, _) = pushed_run();
    p.gh.serve(&["pr", "checks", "34", "--watch"], "build\tpass\t1s\tu\n");
    std::fs::create_dir(p.run_dir().join("ci.log")).unwrap();
    let (out, code, err) = failed(p.ferrule(&["ci", "wait", "demo"]));
    assert_eq!(code, Some(4), "{out}{err}");
    assert!(err.contains("ci.log"), "{err}");
    for text in [out, err] {
        assert!(!text.contains("reason=host"), "{text}");
        assert!(!text.contains("login and network"), "{text}");
    }
}

/// RU-R-092, RU-R-093 — `pr feedback route` that cannot write the feedback
/// file ends with exit 4, names it and logs no `feedback=`.
#[test]
fn it_feedback_route_names_an_unwritable_file() {
    let (p, _) = pushed_run();
    serve(&p.gh, &graphql("34"), &threads("src/client.rs"));
    std::fs::create_dir(p.run_dir().join("pr-feedback.md")).unwrap();
    let (out, code, err) = failed(p.ferrule(&["pr", "feedback", "route", "demo"]));
    assert_eq!(code, Some(4), "{out}{err}");
    assert!(err.contains("pr-feedback.md"), "{err}");
    assert!(!out.contains("reason=host"), "{out}");
    assert!(!p.ok(&["board", "show", "demo"]).contains("feedback="));
}

/// RU-R-092, RU-R-094 — push-level checks that cannot run end `pr push` with
/// exit 4, name the checks and push nothing.
#[test]
fn it_push_names_checks_that_cannot_run() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    let log = p.run_dir().join("gauntlet.log");
    let _ = std::fs::remove_file(&log);
    std::fs::create_dir(&log).unwrap();
    let head = p.origin_head("feat/demo");
    let (out, code, err) = failed(p.ferrule(&["pr", "push", "demo"]));
    assert_eq!(code, Some(4), "{out}{err}");
    assert!(err.contains("push-level checks"), "{err}");
    assert!(!out.contains("reason=host"), "{out}");
    assert_eq!(p.origin_head("feat/demo"), head);
}

/// RU-R-093 — `stage replan start` that cannot write its snapshot names it.
#[test]
fn it_replan_names_an_unwritable_snapshot() {
    let (p, _) = pushed_run();
    std::fs::create_dir(p.run_dir().join("plan.prev.md.tmp")).unwrap();
    let (out, code, err) = failed(p.ferrule(&["stage", "replan", "demo", "start"]));
    assert_eq!(code, Some(4), "{out}{err}");
    assert!(err.contains("plan.prev.md.tmp"), "{err}");
}

/// A run without a worktree of its own: `feat/demo` checked out in the root,
/// one stage in review with its commit in the card. Answers the commit.
fn rooted_run(p: &Project, stage_fields: &[&str]) -> String {
    git(&p.root, &["checkout", "-q", "-b", "feat/demo"]);
    seed_card(
        &p.root,
        "demo",
        "inprogress",
        &["worktree=", "branch=feat/demo"],
    );
    seed_card(&p.root, "demo.s1", "inreview", stage_fields);
    std::fs::create_dir_all(p.root.join("src")).unwrap();
    std::fs::write(p.root.join("src/client.rs"), "s1\n").unwrap();
    git(&p.root, &["add", "."]);
    git(&p.root, &["commit", "-qm", "s1"]);
    let sha = git(&p.root, &["rev-parse", "--short", "HEAD"]);
    seed_log(
        &p.root,
        "2026-10-05T09:00",
        "demo.s1",
        &[&format!("commit={sha}")],
    );
    sha
}

/// GW-R-163 — the commit is found in the project root when the run has no
/// worktree.
#[test]
fn it_verify_works_without_a_worktree() {
    let p = Project::new();
    let sha = rooted_run(&p, &[]);
    let got = p.ferrule(&["stage", "verify", "demo", "s1", &sha]).text();
    assert_eq!(got, "sha=ok\nexit=0");
}

/// GA-R-207 — the stage's spec change is read from the project root when the
/// run has no worktree.
#[test]
fn it_tier_works_without_a_worktree() {
    let p = Project::new();
    rooted_run(&p, &["tier=batched"]);
    std::fs::write(
        p.root.join("docs/specs/modbus/requirements.md"),
        "**MB-R-001** — The client connects again.\n",
    )
    .unwrap();
    let got = p.ferrule(&["stage", "tier", "demo", "s1"]).text();
    assert!(got.starts_with("tier=own "), "{got}");
    assert!(got.contains("promoted=spec-change"), "{got}");
    assert!(got.ends_with("exit=0"), "{got}");
}

/// Runs `ferrule` expecting a file error: exit 4 with `file` named on stderr.
fn fails_on_file(p: &Project, args: &[&str], file: &Path) {
    let out = p.ferrule(args).output();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{err}");
    assert!(err.contains(file.to_str().unwrap()), "{err}");
}

/// GA-E-055, RU-R-093 — a result file that cannot be removed leaves no event, so the
/// rerun logs each once.
#[test]
fn it_gate_ready_logs_once_after_a_result_file_failure() {
    let p = loop_project();
    both_checks(&p);
    next_checks(&p);
    let file = p.run_dir().join("check-zoom-out.md");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    fails_on_file(&p, &["gate", "ready", "demo", "arch"], &file);
    assert_eq!(design_lines(&p), 0);
    std::fs::remove_dir(&file).unwrap();
    p.ok(&["gate", "ready", "demo", "arch"]);
    assert_eq!(design_lines(&p), 2);
}

/// GA-E-055, RU-R-093 — a loop file that cannot be replaced stays as it is and no event
/// is logged.
#[test]
fn it_gate_ready_keeps_the_loop_file_when_it_cannot_be_replaced() {
    let p = loop_project();
    both_checks(&p);
    next_checks(&p);
    let file = p.run_dir().join("check-loop.md");
    let before = std::fs::read_to_string(&file).unwrap();
    let tmp = p.run_dir().join("check-loop.md.tmp");
    std::fs::create_dir(&tmp).unwrap();
    fails_on_file(&p, &["gate", "ready", "demo", "arch"], &file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert_eq!(design_lines(&p), 0);
    std::fs::remove_dir(&tmp).unwrap();
    let got = p.ok(&["gate", "ready", "demo", "arch"]);
    assert!(got.contains("run=2"), "{got}");
    assert_eq!(design_lines(&p), 2);
}

/// GA-E-056, RU-R-093 — a result file that cannot be marked leaves its event out, so
/// the rerun logs it once.
#[cfg(unix)]
#[test]
fn it_gate_change_logs_once_after_a_file_failure() {
    use std::os::unix::fs::PermissionsExt;
    let p = change_project();
    let file = p.run_dir().join("check-zoom-out.md");
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o444);
    if std::fs::OpenOptions::new().append(true).open(&file).is_ok() {
        return;
    }
    let args = ["gate", "change", "demo", "arch", "--", "change", "C2"];
    fails_on_file(&p, &args, &file);
    assert_eq!(design_lines(&p), 1);
    assert!(
        p.ok(&["board", "show", "demo"])
            .contains("design-check scope=comprehension")
    );
    mode(0o644);
    p.ok(&args);
    assert_eq!(design_lines(&p), 2);
}

/// GA-E-038, RU-R-093 — the approval stays when a result file cannot be removed, and
/// the repeated approval removes the files without a further event.
#[test]
fn it_approve_keeps_the_approval_when_a_check_file_stays() {
    let p = change_project();
    let file = p.run_dir().join("check-zoom-out.md");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let args = ["gate", "approve", "demo", "arch"];
    fails_on_file(&p, &args, &file);
    let shown = p.ok(&["board", "show", "demo"]);
    assert!(shown.contains("arch: 2026-10-05"), "{shown}");
    let logged = design_lines(&p);
    std::fs::remove_dir(&file).unwrap();
    check_file(&p, "check-zoom-out.md", &["z"]);
    p.ok(&args);
    assert_eq!(design_lines(&p), logged);
    assert!(!file.exists());
    assert!(!p.run_dir().join("check-comprehension.md").exists());
}

/// The `pushed=` lines on the run's cards.
fn pushed_lines(p: &Project) -> usize {
    ["demo", "demo.s0", "demo.s1"]
        .iter()
        .map(|c| p.ok(&["board", "show", c]).matches("pushed=").count())
        .sum()
}

const OFF_BRANCH: &str = "push=refused reason=off-branch want=feat/demo hint=check out feat/demo in \
     the run's worktree, then push again\nexit=1";

/// GW-R-164 — the head is the stage's verified commit, but the branch holds
/// a newer one.
#[test]
fn it_push_refuses_a_detached_worktree() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    std::fs::write(p.worktree().join("src/more.rs"), "more\n").unwrap();
    git(&p.worktree(), &["add", "."]);
    git(&p.worktree(), &["commit", "-qm", "more"]);
    git(&p.worktree(), &["checkout", "-q", "--detach", "HEAD~1"]);
    let origin = p.origin_head("feat/demo");
    let pushed = pushed_lines(&p);
    assert!(pushed > 0);
    assert_eq!(push_text(&p), OFF_BRANCH);
    assert_eq!(p.origin_head("feat/demo"), origin);
    assert_eq!(pushed_lines(&p), pushed);
}

/// GW-R-164 — the refusal comes before the one for a dirty worktree.
#[test]
fn it_push_refuses_another_branch() {
    let (p, _) = pushed_run();
    git(&p.worktree(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(p.worktree().join("loose.txt"), "loose\n").unwrap();
    let origin = p.origin_head("feat/demo");
    let pushed = pushed_lines(&p);
    assert_eq!(push_text(&p), OFF_BRANCH);
    assert_eq!(p.origin_head("feat/demo"), origin);
    assert_eq!(pushed_lines(&p), pushed);
}

/// A worktree that is gone has no branch to compare.
#[test]
fn it_push_without_a_worktree_says_dirty() {
    let (p, _) = pushed_run();
    std::fs::remove_dir_all(p.worktree()).unwrap();
    let got = push_text(&p);
    assert!(got.starts_with("push=refused reason=dirty hint="), "{got}");
}

/// GA-R-286 — the commands of the split guide, in its order: a split noted
/// before the tracking issue waits, is filed after the plan's approval and
/// no longer holds gate 4.
#[test]
fn it_a_waiting_split_is_filed_after_the_plan() {
    let p = Project::new();
    let gh = &p.gh;
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    p.ok(&[
        "board",
        "log",
        "demo",
        "split=noted",
        "--",
        "RTU clients reconnect",
    ]);
    let waits = p.ferrule(&["issue", "post", "demo", "--split"]).text();
    assert!(waits.starts_with("post=refused reason=no-issue"), "{waits}");
    assert_eq!(p.field("demo", "issue"), "");

    serve(
        gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    let held = p.ferrule(&["prompt", "render", "demo", "gate4"]).text();
    assert!(
        held.starts_with("render=refused reason=step step=split "),
        "{held}"
    );

    serve(gh, &find("RTU clients reconnect"), "[]");
    gh.serve(
        &[
            "issue",
            "create",
            "--title",
            "RTU clients reconnect",
            "--body-file",
            "-",
            "--label",
            "area:modbus",
        ],
        "https://github.com/o/r/issues/56\n",
    );
    serve_labels(gh, &["area:modbus"]);
    serve_graph(gh, "56", &[], None, &[]);
    serve_links(gh, "12");
    serve_mutation(gh, SUB_ISSUE, 56, 12);
    assert_eq!(
        p.ok(&["issue", "post", "demo", "--split"]),
        "issue=56 action=created"
    );
    let next = p.ferrule(&["prompt", "render", "demo", "gate4"]).text();
    assert!(
        next.starts_with("render=refused reason=step step=branch-review "),
        "{next}"
    );
}

/// GW-E-068, GW-E-069 — a replan approval stands when the config cannot be
/// read: it prints `pr-body=failed`, exits 0 and names the file on stderr.
#[test]
fn it_a_replan_approval_stands_with_an_unreadable_config() {
    let p = published_replan();
    std::fs::write(p.root.join(".ferrule/ferrule.toml"), "not toml [").unwrap();
    let out = p
        .ferrule(&["stage", "replan", "demo", "approve", "--stops", "s1"])
        .output();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.starts_with("replan=approved ") && text.ends_with("\npr-body=failed\n"),
        "{text}"
    );
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.starts_with("pr body: ") && error.contains("ferrule.toml"),
        "{error}"
    );
    assert_eq!(p.field("demo.s1", "stop"), "yes");
}

/// GitHub's limit on a PR body, in bytes.
const BODY_LIMIT: usize = 262_144;

/// 3,000 long decisions: more than a PR body may hold.
fn many_decisions(p: &Project) {
    use std::fmt::Write as _;

    let mut text = "# demo — decisions\n".to_owned();
    for i in 0..3000 {
        let _ = writeln!(
            text,
            "- keep choice {i:04} {} (user) [design] · planner",
            "x".repeat(100)
        );
    }
    std::fs::write(p.run_dir().join("decisions.md"), text).unwrap();
}

/// Puts a line of 270,000 characters under `heading` of the run's `file`.
fn lengthen(p: &Project, file: &str, heading: &str) {
    let path = p.run_dir().join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let heading = format!("{heading}\n");
    assert!(text.contains(&heading), "{text}");
    let long = format!("{heading}{}\n", "x".repeat(270_000));
    std::fs::write(path, text.replacen(&heading, &long, 1)).unwrap();
}

/// What `gh` serves for a publish of PR 34, and gate 4's approval.
fn ready_to_publish(p: &Project) {
    p.ok(&["board", "move", "demo.s0", "done"]);
    serve(&p.gh, &graphql("34"), NO_THREADS);
    p.gh.serve(&["pr", "ready", "34"], "");
    p.gh.serve(
        &[
            "pr",
            "edit",
            "34",
            "--body-file",
            "-",
            "--title",
            "Reconnect dropped Modbus clients",
        ],
        "",
    );
    p.ok(&["gate", "approve", "demo", "gate4"]);
}

/// GW-R-171, GW-R-175, GW-R-178, GW-R-180 — a push shortens a draft body over the
/// host's limit, and a reconcile takes the shortened one as current.
#[test]
fn it_push_shortens_a_large_draft_body() {
    let (p, _) = pushed_run();
    many_decisions(&p);
    p.land("s1", "src/client.rs");
    p.gh.limit_body(BODY_LIMIT);
    let pushed = push_text(&p);
    assert!(pushed.contains("pr-body=pushed"), "{pushed}");
    assert!(pushed.ends_with("exit=0"), "{pushed}");
    let body = p.gh.body();
    assert!(body.len() <= BODY_LIMIT, "{}", body.len());
    assert!(
        body.contains(
            "lines are left out. Read them with `ferrule pr body demo draft` \
             on the machine of the run."
        ),
        "the line of the cut is missing"
    );
    p.gh.serve(
        &["pr", "view", "34", "--json", "state,isDraft,body"],
        &serde_json::json!({"state": "OPEN", "isDraft": true, "body": body}).to_string(),
    );
    let reconciled = p.ferrule(&["run", "reconcile", "demo"]).text();
    assert!(
        !reconciled.contains("body behind the board"),
        "{reconciled}"
    );
}

/// GW-R-171, GW-R-179 — publish shortens the full body and keeps the merge
/// risk and the closing line.
#[test]
fn it_publish_shortens_the_full_body() {
    let (p, _) = pushed_run();
    many_decisions(&p);
    ready_to_publish(&p);
    p.gh.limit_body(BODY_LIMIT);
    let published = p.ok(&["pr", "publish", "demo", "--follow-ups", "none"]);
    assert_eq!(published, "publish=done pr=34 follow-ups=none");
    let body = p.gh.body();
    assert!(body.len() <= BODY_LIMIT, "{}", body.len());
    assert!(
        body.contains(
            "## Merge risk\n- roll back: easy, revert the PR\n- could break: nothing known"
        ),
        "the merge risk is cut"
    );
    assert!(body.trim_end().ends_with("Closes #12"), "no closing line");
    assert!(p.gh.log().contains("pr ready 34"), "{}", p.gh.log());
}

/// GW-E-071, GW-E-072 — a board move stands when the body stays too large,
/// and nothing is sent.
#[test]
fn it_board_move_reports_a_too_large_body() {
    let (p, _) = pushed_run();
    lengthen(&p, "issue.md", "## Goal");
    let sent = p.gh.log().matches("pr edit").count();
    let moved = p
        .ferrule(&["board", "move", "demo.s1", "inprogress"])
        .text();
    assert!(
        moved.contains("pr-body=failed reason=too-large size="),
        "{moved}"
    );
    assert!(moved.contains(" limit=262144 hint="), "{moved}");
    assert!(moved.ends_with("exit=0"), "{moved}");
    let card = p.ok(&["board", "show", "demo.s1"]);
    assert!(card.contains("state: inprogress"), "{card}");
    assert_eq!(
        p.gh.log().matches("pr edit").count(),
        sent,
        "the body was sent"
    );
}

/// GW-E-071, GW-E-073 — publish refuses a body that stays too large and leaves the PR
/// a draft.
#[test]
fn it_publish_refuses_a_too_large_body() {
    let (p, _) = pushed_run();
    ready_to_publish(&p);
    lengthen(&p, "pr.md", "## Merge risk");
    let sent = p.gh.log().matches("pr edit").count();
    let refused = p.ferrule(&["pr", "publish", "demo"]).text();
    assert!(
        refused.starts_with("publish=refused reason=too-large size="),
        "{refused}"
    );
    assert!(refused.ends_with("exit=1"), "{refused}");
    assert!(!p.gh.log().contains("pr ready"), "the PR was marked ready");
    assert_eq!(
        p.gh.log().matches("pr edit").count(),
        sent,
        "the body was sent"
    );
}

/// GW-E-082 — `pr open` refuses a body that stays too large and opens no PR.
#[test]
fn it_open_refuses_a_too_large_body() {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    seed_set(&p.root, "demo", &["branch=feat/demo"]);
    lengthen(&p, "issue.md", "## Goal");
    let refused = p.ferrule(&["pr", "open", "demo"]).text();
    assert!(
        refused.starts_with("open=refused reason=too-large size="),
        "{refused}"
    );
    assert!(refused.ends_with("exit=1"), "{refused}");
    assert!(!p.gh.log().contains("pr create"), "a PR was opened");
}

/// GW-E-071, GW-E-075 — routing the PR's threads and approving a re-plan succeed and
/// report the body that stays too large.
#[test]
fn it_route_and_replan_report_a_too_large_body() {
    let (p, _) = pushed_run();
    lengthen(&p, "issue.md", "## Goal");
    serve(
        &p.gh,
        &graphql("34"),
        &threads("docs/specs/modbus/requirements.md"),
    );
    let routed = p.ok(&["pr", "feedback", "route", "demo"]);
    assert!(
        routed.contains("pr-body=failed reason=too-large"),
        "{routed}"
    );

    let p = published_replan();
    lengthen(&p, "pr.md", "## Merge risk");
    let approved = p.ok(&["stage", "replan", "demo", "approve", "--stops", "s1"]);
    assert!(
        approved.contains("pr-body=failed reason=too-large"),
        "{approved}"
    );
    assert!(!p.gh.log().contains("pr edit 34"), "the body was sent");
}

/// The edit of PR 34's body that `gh` serves.
const EDIT_34: [&str; 5] = ["pr", "edit", "34", "--body-file", "-"];

/// The creation of the run's draft PR that `gh` serves.
const CREATE_PR: [&str; 11] = [
    "pr",
    "create",
    "--draft",
    "--head",
    "feat/demo",
    "--base",
    "main",
    "--title",
    "Reconnect dropped Modbus clients",
    "--body-file",
    "-",
];

const HOST_ERROR: &str = "HTTP 422: Validation Failed";

/// The run `demo` with gate 2 approved, its first stage landed and no PR.
fn unpushed_run() -> Project {
    let p = Project::new();
    p.ok(&["run", "init", "demo"]);
    p.artifacts();
    p.ok(&["board", "set", "demo", "arch=skipped"]);
    serve(
        &p.gh,
        &find("Reconnect dropped Modbus clients"),
        r#"[{"number":12,"title":"Reconnect dropped Modbus clients"}]"#,
    );
    serve(
        &p.gh,
        &edit_issue("12", "Reconnect dropped Modbus clients"),
        "",
    );
    adopted_issue(&p.gh, "12");
    p.ok(&["gate", "approve", "demo", "gate2"]);
    p.land("s0", "docs/specs/modbus/requirements.md");
    serve(&p.gh, &pr_list("feat/demo"), "[]");
    p
}

/// The branch's head on the origin, short.
fn origin_head(p: &Project) -> String {
    git(&p.origin(), &["rev-parse", "--short", "feat/demo"])
        .trim()
        .to_owned()
}

/// Makes the decisions name a stage, which a PR body must not.
fn name_a_stage(p: &Project) {
    std::fs::write(
        p.run_dir().join("decisions.md"),
        "# demo — decisions\n- retry in s2 only (user) [design] · planner\n",
    )
    .unwrap();
}

/// GW-R-181, GW-E-071 — a push of a body that stays too large pushes the
/// branch, sends no body and fails.
#[test]
fn it_push_reports_a_too_large_body() {
    let (p, _) = pushed_run();
    let sha = p.land("s1", "src/client.rs");
    lengthen(&p, "issue.md", "## Goal");
    let sent = p.gh.log().matches("pr edit").count();
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={sha} ")),
        "{pushed}"
    );
    assert!(
        pushed.contains("pr-body=failed reason=too-large size="),
        "{pushed}"
    );
    assert!(pushed.contains(" limit=262144 hint="), "{pushed}");
    assert!(pushed.ends_with("exit=1"), "{pushed}");
    assert_eq!(origin_head(&p), sha);
    assert_eq!(p.gh.log().matches("pr edit").count(), sent, "sent a body");
}

/// GW-R-181 — an update the host refuses fails the push, which stands.
#[test]
fn it_push_reports_a_refused_update() {
    let (p, _) = pushed_run();
    let sha = p.land("s1", "src/client.rs");
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let pushed = push_text(&p);
    assert!(
        pushed.starts_with(&format!("push=done sha={sha} ")),
        "{pushed}"
    );
    assert!(pushed.contains("pr-body=failed reason=host"), "{pushed}");
    assert!(pushed.ends_with("exit=1"), "{pushed}");
    assert_eq!(origin_head(&p), sha);
}

/// GW-R-181, GW-R-182 — the next push updates the PR, with no new commit.
#[test]
fn it_next_push_retries_the_update() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let failed = push_text(&p);
    assert!(failed.contains("pr-body=failed"), "{failed}");
    assert!(failed.ends_with("exit=1"), "{failed}");
    p.gh.clear(&EDIT_34);
    p.gh.serve(&EDIT_34, "");
    let pushed = push_text(&p);
    assert!(pushed.contains("pr-body=pushed"), "{pushed}");
    assert!(pushed.ends_with("exit=0"), "{pushed}");
}

/// GW-R-181, GW-R-182 — a first push that cannot open the PR fails, and the
/// next one opens it.
#[test]
fn it_first_push_retries_to_open_the_pr() {
    let p = unpushed_run();
    p.gh.serve_err(&CREATE_PR, HOST_ERROR, 1);
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
    assert!(pushed.contains("pr-body=failed reason=host"), "{pushed}");
    assert!(pushed.ends_with("exit=1"), "{pushed}");
    let card = p.ok(&["board", "show", "demo"]);
    assert!(!card.contains("\npr: "), "{card}");
    p.gh.clear(&CREATE_PR);
    p.gh.serve(&CREATE_PR, "https://github.com/o/r/pull/34\n");
    let pushed = push_text(&p);
    assert!(pushed.contains("pr-body=opened pr=34"), "{pushed}");
    assert!(pushed.ends_with("exit=0"), "{pushed}");
}

/// GW-E-077 — a push on Bitbucket stands and says the PR is not supported.
#[test]
fn it_push_to_bitbucket_says_unsupported() {
    for pr in [false, true] {
        let p = unpushed_run();
        let toml = p.root.join(".ferrule/ferrule.toml");
        let text = std::fs::read_to_string(&toml).unwrap();
        std::fs::write(&toml, format!("{text}\n[backend]\nhost = \"bitbucket\"\n")).unwrap();
        if pr {
            seed_set(&p.root, "demo", &["pr=34"]);
        }
        let pushed = push_text(&p);
        assert!(pushed.starts_with("push=done sha="), "{pushed}");
        assert!(
            pushed.contains("pr-body=unsupported host=Bitbucket hint="),
            "{pushed}"
        );
        assert!(pushed.ends_with("exit=0"), "{pushed}");
    }
}

/// GW-E-078 — a first push with a refused text pushes and opens no PR.
#[test]
fn it_first_push_opens_no_pr_for_a_refused_text() {
    let p = unpushed_run();
    name_a_stage(&p);
    let pushed = push_text(&p);
    assert!(pushed.starts_with("push=done sha="), "{pushed}");
    assert!(
        pushed.contains("pr-body=refused reason=stage-ref stage-ref=s2"),
        "{pushed}"
    );
    assert!(pushed.ends_with("exit=0"), "{pushed}");
    assert!(!p.gh.log().contains("pr create"), "a PR was opened");
}

/// GW-E-079 — a later push with a refused text keeps the PR's body.
#[test]
fn it_later_push_keeps_the_body_for_a_refused_text() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    name_a_stage(&p);
    let sent = p.gh.log().matches("pr edit").count();
    let pushed = push_text(&p);
    assert!(
        pushed.contains("pr-body=refused reason=stage-ref stage-ref=s2"),
        "{pushed}"
    );
    assert!(
        pushed.contains("the PR keeps its previous body"),
        "{pushed}"
    );
    assert!(pushed.ends_with("exit=0"), "{pushed}");
    assert_eq!(p.gh.log().matches("pr edit").count(), sent, "sent a body");
}

/// GW-E-080 — a board move and a re-plan approval stand when the host
/// refuses the update.
#[test]
fn it_move_and_replan_stand_when_the_host_refuses() {
    let (p, _) = pushed_run();
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let moved = p
        .ferrule(&["board", "move", "demo.s1", "inprogress"])
        .text();
    assert!(moved.ends_with("pr-body=failed\nexit=0"), "{moved}");

    let p = published_replan();
    p.gh.clear(&EDIT_34);
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let approved = p
        .ferrule(&["stage", "replan", "demo", "approve", "--stops", "s1"])
        .text();
    assert!(approved.ends_with("pr-body=failed\nexit=0"), "{approved}");
}

/// GW-E-081 — a route whose update the host refuses names the refusal, and
/// the stage has moved.
#[test]
fn it_route_names_the_hosts_refusal() {
    let (p, _) = pushed_run();
    serve(
        &p.gh,
        &graphql("34"),
        &threads("docs/specs/modbus/requirements.md"),
    );
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let routed = p.ferrule(&["pr", "feedback", "route", "demo"]).text();
    assert!(routed.contains("route=refused reason=host"), "{routed}");
    assert!(routed.ends_with("exit=1"), "{routed}");
    let card = p.ok(&["board", "show", "demo.s0"]);
    assert!(card.contains("state: inprogress"), "{card}");
}

/// GW-R-181, GW-R-183, GW-R-184 — the `reason=` of a failed push renders its
/// stop.
#[test]
fn it_failed_pr_update_feeds_its_stop() {
    let (p, _) = pushed_run();
    p.land("s1", "src/client.rs");
    p.gh.serve_err(&EDIT_34, HOST_ERROR, 1);
    let pushed = push_text(&p);
    assert!(pushed.ends_with("exit=1"), "{pushed}");
    let reason = pushed
        .split_once("pr-body=failed reason=")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("{pushed}"));
    let stop = p.ok(&["prompt", "render", "demo", "blocked", "--pr-body", reason]);
    assert!(stop.contains("reason=host"), "{stop}");
    for option in [
        "- a) push again",
        "- b) continue, the next push tries again",
        "- c) stop",
    ] {
        assert!(stop.contains(option), "{stop}");
    }
}

/// `ferrule ci wait demo` with a `ci_wait` of 1 second on checks that
/// outlast it, `listed` being what `gh` wrote: the command's output. It must
/// not wait for the pipes that the process `gh` started keeps open.
fn wait_past_the_limit(p: &Project, listed: &str) -> String {
    append_config(p, "[thresholds]\nci_wait = \"1s\"\n");
    p.gh.serve_hanging(&["pr", "checks", "34", "--watch"], listed);
    let start = std::time::Instant::now();
    let out = p.ferrule(&["ci", "wait", "demo"]).text();
    let took = start.elapsed();
    assert!(took.as_secs() < 15, "{took:?}: {out}");
    out
}

/// RU-R-109, RU-R-110, RU-R-111 — checks that outlast `ci_wait` are still
/// running, and nothing is logged.
#[test]
fn it_ci_wait_says_the_checks_still_run() {
    let (p, _) = pushed_run();
    assert_eq!(
        wait_past_the_limit(&p, "build\tpending\t0\tu\n"),
        "ci=refused reason=running waited=1s hint=the checks are still running. \
         Run `ferrule ci wait <slug>` again, or raise `ci_wait` in ferrule.toml\nexit=1"
    );
    let card = p.ok(&["board", "show", "demo"]);
    assert!(!card.contains("ci="), "{card}");
}

/// RU-E-059 — a wait that ends before the host listed a check blames a host
/// that did not answer.
#[test]
fn it_ci_wait_blames_a_silent_host() {
    let (p, _) = pushed_run();
    let got = wait_past_the_limit(&p, "");
    for want in [
        "ci=refused reason=host",
        "gave no result within 1s",
        "the host did not answer",
    ] {
        assert!(got.contains(want), "{want}: {got}");
    }
}
