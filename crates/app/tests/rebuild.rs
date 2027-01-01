//! `run rebuild`: a lost board recreated from a fake `gh`'s issue and
//! draft PR and a branch on a real origin.

mod golden;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use golden::{FakeGh, GH_FIELDS, Run, check, fixtures, gh_json};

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

/// A checkout whose origin holds main with a spec and branch `docs/rb`
/// with two commits changing it; the branch is not checked out locally.
struct Repo {
    _dir: tempfile::TempDir,
    root: PathBuf,
    sha0: String,
    sha1: String,
    gh: FakeGh,
}

impl Repo {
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
        let specs = root.join("docs/specs/modbus");
        std::fs::create_dir_all(&specs).unwrap();
        std::fs::write(
            specs.join("requirements.md"),
            "## Client\n\n**MB-R-001** — The client connects.\n",
        )
        .unwrap();
        git(&root, &["checkout", "-q", "-b", "main"]);
        git(&root, &["add", "docs"]);
        git(&root, &["commit", "-qm", "spec"]);
        git(&root, &["push", "-q", "origin", "main"]);
        git(&root, &["checkout", "-q", "-b", "docs/rb"]);
        std::fs::write(
            specs.join("requirements.md"),
            "## Client\n\n**MB-R-001** — The client connects over TCP.\n",
        )
        .unwrap();
        git(&root, &["commit", "-qam", "change"]);
        let sha0 = git(&root, &["rev-parse", "--short", "HEAD"]);
        std::fs::write(
            specs.join("requirements.md"),
            "## Client\n\n**MB-R-001** — The client connects over TCP.\n**MB-R-002** — The client polls.\n",
        )
        .unwrap();
        std::fs::write(
            specs.join("edge-cases.md"),
            "## Client\n\n| ID | Condition | Behavior |\n|---|---|---|\n| **MB-E-001** | Slow server | poll skipped |\n",
        )
        .unwrap();
        git(&root, &["add", "docs"]);
        git(&root, &["commit", "-qm", "more"]);
        let sha1 = git(&root, &["rev-parse", "--short", "HEAD"]);
        git(&root, &["push", "-q", "origin", "docs/rb"]);
        git(&root, &["checkout", "-q", "main"]);
        git(&root, &["branch", "-qD", "docs/rb"]);
        let repo = Repo {
            _dir: dir,
            root,
            sha0,
            sha1,
            gh: FakeGh::new(),
        };
        repo.serve_pr("pr/rebuild.txt", None);
        repo.serve_issue(true);
        repo.gh.serve(
            &["api", "repos/{owner}/{repo}/pulls/22", "--jq", ".head.ref"],
            "docs/rb\n",
        );
        repo
    }

    fn serve_pr(&self, name: &str, sha0: Option<&str>) {
        let text = std::fs::read_to_string(fixtures().join(name))
            .unwrap()
            .replace("SHA0", sha0.unwrap_or(&self.sha0))
            .replace("SHA1", &self.sha1);
        self.gh
            .serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
    }

    fn serve_issue(&self, present: bool) {
        let text = std::fs::read_to_string(fixtures().join("issue/rebuild.txt")).unwrap();
        let json = if present {
            gh_json(&text)
        } else {
            String::new()
        };
        let key = ["issue", "view", "21", "--json", GH_FIELDS];
        if present {
            self.gh.clear(&key);
            self.gh.serve(&key, &json);
        } else {
            self.gh.serve_err(
                &key,
                "GraphQL: Could not resolve to an issue or pull request with the number of 21. (repository.issue)\n",
                1,
            );
        }
    }

    fn ferrule(&self, args: &[&str]) -> Run {
        self.gh
            .on(Run::new(args))
            .env("CLAUDE_PROJECT_DIR", &self.root)
            .env("FERRULE_NOW", "2026-10-05T09:00")
            .cwd(&self.root)
    }

    fn rebuild(&self) -> String {
        self.ferrule(&["run", "rebuild", "21", "22"]).text()
    }

    /// Cards and artifacts gone; the worktree stays.
    fn clear(&self) {
        for id in ["rb.s2", "rb.s1", "rb.s0"] {
            self.sql(&format!("DELETE FROM cards WHERE id = '{id}'"));
        }
        self.sql("DELETE FROM cards WHERE id = 'rb'");
        let _ = std::fs::remove_dir_all(self.root.join(".ferrule/runs/rb"));
    }

    fn sql(&self, q: &str) {
        let db = self.root.join(".ferrule/state.db");
        if db.exists() {
            let c = rusqlite::Connection::open(db).unwrap();
            c.execute(q, []).unwrap();
        }
    }

    fn files(&self) -> String {
        let mut out = String::new();
        for id in ["rb", "rb.s0", "rb.s1", "rb.s2"] {
            let shown = self.ferrule(&["board", "show", id]).text();
            let _ = writeln!(
                out,
                "==> card {id} <==\n{}",
                shown.trim_end_matches("exit=0").trim_end()
            );
        }
        for f in [
            "issue.md",
            "spec-diff.md",
            "plan.summary.md",
            "architecture.summary.md",
            "architecture.md",
        ] {
            let text = std::fs::read_to_string(self.root.join(".ferrule/runs/rb").join(f)).unwrap();
            let _ = write!(out, "==> {f} <==\n{text}");
        }
        out.replace(&self.sha0, "SHA0").replace(&self.sha1, "SHA1")
    }
}

#[test]
fn it_rebuild_recreates_the_board() {
    let r = Repo::new();
    check("run-rebuild-done", &r.rebuild());
    check("run-rebuild-files", &format!("{}exit=0", r.files()));
    let list = git(&r.root, &["worktree", "list"]);
    assert!(list.contains(".ferrule/worktrees/rb "), "{list}");
    check("run-rebuild-exists", &r.rebuild());
}

/// GA-E-073 — a run rebuilt from its issue and PR is never refused a step.
#[test]
fn it_a_rebuilt_run_is_never_refused() {
    let r = Repo::new();
    r.rebuild();
    let field = |key: &str| r.ferrule(&["board", "field", "rb", key]).text();
    assert_eq!(field("steps"), "exit=0");
    let set = r
        .ferrule(&["board", "set", "rb", "diagnosis=reproduced"])
        .text();
    assert_eq!(set, "exit=0");
    assert_eq!(field("diagnosis"), "reproduced\nexit=0");
}

/// GA-R-093 — a rebuilt board keeps each stage's tier and stop mark.
#[test]
fn it_rebuild_keeps_stage_tiers_and_stops() {
    let r = Repo::new();
    r.rebuild();
    let shown = |id: &str| r.ferrule(&["board", "show", id]).text();
    let (s0, s1, s2) = (shown("rb.s0"), shown("rb.s1"), shown("rb.s2"));
    assert!(s0.contains("tier: own") && s0.contains("stop: no"), "{s0}");
    assert!(s1.contains("tier: own") && s1.contains("stop: yes"), "{s1}");
    assert!(
        s2.contains("tier: batched") && s2.contains("stop: no"),
        "{s2}"
    );
}

/// GA-E-015 — a stage line without a tier word rebuilds as own.
#[test]
fn it_rebuild_reads_a_stage_without_tier_as_own() {
    let r = Repo::new();
    let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
        .unwrap()
        .replace("SHA0", &r.sha0)
        .replace("SHA1", &r.sha1)
        .replace(" tier batched", "");
    r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
    r.rebuild();
    let s2 = r.ferrule(&["board", "show", "rb.s2"]).text();
    assert!(s2.contains("tier: own"), "{s2}");
}

/// RU-E-048 — a PR that GitHub does not have is `no-pr`. Another thing that
/// cannot be resolved is the host's failure.
#[test]
fn it_rebuild_names_a_missing_pr() {
    let r = Repo::new();
    let view = ["pr", "view", "22", "--json", GH_FIELDS];
    r.gh.serve_err(
        &view,
        "GraphQL: Could not resolve to a PullRequest with the number of 22. (repository.pullRequest)\n",
        1,
    );
    let out = r.rebuild();
    assert!(out.starts_with("rebuild=refused reason=no-pr"), "{out}");
    r.gh.serve_err(
        &view,
        "GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)\n",
        1,
    );
    let out = r.rebuild();
    assert!(out.starts_with("rebuild=refused reason=host"), "{out}");
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

/// RU-E-049 — an issue that GitHub does not have is `no-issue`.
#[test]
fn it_rebuild_names_a_missing_issue() {
    let r = Repo::new();
    r.serve_issue(false);
    check("run-rebuild-no-issue", &r.rebuild());
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

/// RU-R-108 — missing credentials answer `credentials`, not `host`.
#[test]
fn it_rebuild_names_missing_credentials() {
    let r = Repo::new();
    let config = r.root.join(".ferrule");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("ferrule.toml"),
        "[backend]\nhost = \"bitbucket\"\n",
    )
    .unwrap();
    let out = r
        .ferrule(&["run", "rebuild", "21", "22"])
        .env_remove("FERRULE_BITBUCKET_CREDENTIALS")
        .text();
    assert!(
        out.starts_with("rebuild=refused reason=credentials "),
        "{out}"
    );
    assert!(out.ends_with("\nexit=1"), "{out}");
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

#[test]
fn it_rebuild_refuses_and_writes_nothing() {
    let r = Repo::new();
    r.serve_pr("pr/ready.txt", None);
    check("run-rebuild-no-stages", &r.rebuild());
    r.serve_pr("pr/rebuild.txt", Some("deadbee"));
    check("run-rebuild-sha", &r.rebuild());
    assert!(!r.root.join(".ferrule/runs/rb").exists());
    assert_eq!(
        r.ferrule(&["board", "show", "rb"]).text(),
        "card-show=refused reason=card hint=check the slug with `ferrule board list`\nexit=1"
    );
    r.serve_pr("pr/rebuild.txt", None);
    // A host that fails otherwise says so instead of reading as no issue.
    r.gh.serve_err(
        &["issue", "view", "21", "--json", GH_FIELDS],
        "HTTP 401: Bad credentials (https://api.github.com/graphql)\n",
        1,
    );
    let failed = r.rebuild();
    assert!(
        failed.starts_with("rebuild=refused reason=host detail=\"HTTP 401: Bad credentials"),
        "{failed}"
    );
    r.serve_issue(true);
    std::fs::create_dir_all(r.root.join(".ferrule/runs/rb")).unwrap();
    check("run-rebuild-exists-artifacts", &r.rebuild());
}

/// RU-R-087 — the original request inside the issue adds nothing to the run.
#[test]
fn it_rebuild_skips_the_original_request() {
    let r = Repo::new();
    let block = "<details><summary>Original request</summary>\n\n## Goal\nOld goal.\n\
                 ## Out of scope\n- Old limit\n## Scenarios\n- **S9** — Old\n</details>\n";
    let text = std::fs::read_to_string(fixtures().join("issue/rebuild.txt")).unwrap();
    let end = "--- 0 comment(s) ---";
    let text = text.replace(end, &format!("{block}{end}"));
    let key = ["issue", "view", "21", "--json", GH_FIELDS];
    r.gh.clear(&key);
    r.gh.serve(&key, &gh_json(&text));
    r.rebuild();
    let read = |f: &str| std::fs::read_to_string(r.root.join(".ferrule/runs/rb").join(f)).unwrap();
    let issue = read("issue.md");
    assert!(!issue.contains("## Out of scope"), "{issue}");
    let diff = read("spec-diff.md");
    assert!(diff.contains("S1") && !diff.contains("S9"), "{diff}");
}

/// RU-R-090, RU-E-047 — Jira drops the bold marks of an item and the indent
/// of its steps.
#[test]
fn it_rebuild_reads_scenarios_without_bold_marks() {
    let r = Repo::new();
    let text = std::fs::read_to_string(fixtures().join("issue/rebuild.txt")).unwrap();
    let text = text.replace("- **S1** — ", "- S1 — ").replace("  - ", "- ");
    let key = ["issue", "view", "21", "--json", GH_FIELDS];
    r.gh.clear(&key);
    r.gh.serve(&key, &gh_json(&text));
    r.rebuild();
    let diff = std::fs::read_to_string(r.root.join(".ferrule/runs/rb/spec-diff.md")).unwrap();
    let want = "## S1 — Server restarts during polling\n\
                Given a client tab polling a TCP server\n\
                When the server closes the connection\n";
    assert!(diff.contains(want), "{diff}");
}

#[test]
fn it_rebuild_re_adds_a_missing_worktree_and_refuses_a_blocked_one() {
    let r = Repo::new();
    assert_eq!(r.rebuild(), "rebuild=done slug=rb stages=3 next=s2\nexit=0");
    r.clear();
    let wt = r.root.join(".ferrule/worktrees/rb");
    std::fs::remove_dir_all(&wt).unwrap();
    check("run-rebuild-stale", &r.rebuild());
    assert!(
        wt.join("docs").is_dir(),
        "a registered but missing worktree is re-added"
    );
    r.clear();
    git(
        &r.root,
        &["worktree", "remove", "--force", wt.to_str().unwrap()],
    );
    std::fs::write(&wt, "").unwrap();
    let refused = r.rebuild();
    assert!(
        refused.starts_with("rebuild=refused reason=worktree detail=\"fatal: ")
            && refused.contains("already exists\" hint=git could not add the worktree;"),
        "{refused}"
    );
    assert_eq!(
        r.ferrule(&["board", "show", "rb"]).text(),
        "card-show=refused reason=card hint=check the slug with `ferrule board list`\nexit=1"
    );
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

#[test]
fn it_rebuild_refuses_a_ticked_stage_without_a_sha() {
    let r = Repo::new();
    let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
        .unwrap()
        .replace(" (SHA0)", "")
        .replace("SHA1", &r.sha1);
    r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
    let refused = r.rebuild();
    assert!(
        refused.starts_with("rebuild=refused reason=no-sha stage=s0 hint=tick the stage as"),
        "{refused}"
    );
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

#[test]
fn it_rebuild_refuses_a_nested_branch_name() {
    let r = Repo::new();
    for branch in ["feat/a/b", "feat/"] {
        r.gh.serve(
            &["api", "repos/{owner}/{repo}/pulls/22", "--jq", ".head.ref"],
            &format!("{branch}\n"),
        );
        let refused = r.rebuild();
        assert!(
            refused.starts_with(&format!(
                "rebuild=refused reason=bad-branch branch={branch} hint=name the branch"
            )),
            "{refused}"
        );
    }
    assert!(!r.root.join(".ferrule/runs/rb").exists());
}

#[test]
fn it_rebuild_refuses_a_bad_stage_before_the_worktree() {
    for (from, to, stage) in [
        ("<!-- s1 blocked", "<!-- stage blocked", "stage"),
        ("<!-- s2 blocked", "<!-- s1 blocked", "s1"),
        ("blocked-by s1 tier", "blocked-by none tier", "none"),
        ("tier batched", "tier fast", "s2"),
    ] {
        let r = Repo::new();
        let worktrees = git(&r.root, &["worktree", "list"]);
        let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
            .unwrap()
            .replace("SHA0", &r.sha0)
            .replace("SHA1", &r.sha1)
            .replace(from, to);
        r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
        let refused = r.rebuild();
        assert!(
            refused.starts_with(&format!(
                "rebuild=refused reason=bad-stage stage={stage} hint=mark each"
            )),
            "{refused}"
        );
        assert_eq!(git(&r.root, &["worktree", "list"]), worktrees);
        assert!(!r.root.join(".ferrule/runs/rb").exists());
    }
}

/// Two spellings of one number, such as `s1` and `s01`, give one card ID, so
/// only the plain spelling is a stage.
#[test]
fn it_rebuild_refuses_a_padded_stage_number() {
    for (from, to, stage) in [
        ("<!-- s2 blocked", "<!-- s01 blocked", "s01"),
        ("<!-- s2 blocked", "<!-- s+2 blocked", "s+2"),
        ("blocked-by s1 tier", "blocked-by s01 tier", "s01"),
    ] {
        let r = Repo::new();
        let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
            .unwrap()
            .replace("SHA0", &r.sha0)
            .replace("SHA1", &r.sha1)
            .replace(from, to);
        r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
        let refused = r.rebuild();
        assert!(
            refused.starts_with(&format!("rebuild=refused reason=bad-stage stage={stage} ")),
            "{refused}"
        );
        assert!(!r.root.join(".ferrule/runs/rb").exists());
    }
}

/// Serves the rebuild PR with both stage titles replaced by a dashed one.
fn serve_dashed(r: &Repo, mark: &str) {
    let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
        .unwrap()
        .replace("SHA0", &r.sha0)
        .replace("SHA1", &r.sha1)
        .replace("Retry with backoff", "Read lines — strict")
        .replace("Render reconnecting", "Read lines — strict")
        .replace("tier batched", &format!("tier batched{mark}"));
    r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
}

/// GA-R-202, GA-R-203 — a rebuilt run of 40 stages lists them all, and its plan summary
/// passes the size cap.
#[test]
fn it_rebuild_reads_forty_stages() {
    let r = Repo::new();
    let mut open = String::new();
    for n in 2..40 {
        let _ = writeln!(open, "- [ ] Part {n} — next <!-- s{n} blocked-by s1 -->");
    }
    let s2 = "- [ ] Render reconnecting — next <!-- s2 blocked-by s1 tier batched -->\n";
    let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt")).unwrap();
    assert!(text.contains(s2), "{text}");
    let text = text
        .replace("SHA0", &r.sha0)
        .replace("SHA1", &r.sha1)
        .replace(s2, &open);
    r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
    r.rebuild();
    let body = r.ferrule(&["pr", "body", "rb", "draft"]).text();
    let listed = body.lines().filter(|l| l.contains("<!-- s")).count();
    assert_eq!(listed, 40, "{body}");
    let summary = r.root.join(".ferrule/runs/rb/plan.summary.md");
    let shown = r
        .ferrule(&["prompt", "show", "--no-lines", summary.to_str().unwrap()])
        .text();
    assert!(shown.ends_with("exit=0"), "{shown}");
}

/// GA-R-199, GA-R-200 — a done stage keeps its dashed title and its commit.
#[test]
fn it_rebuild_keeps_the_dashed_title_of_a_done_stage() {
    let r = Repo::new();
    serve_dashed(&r, "");
    r.rebuild();
    let s1 = r.ferrule(&["board", "show", "rb.s1"]).text();
    assert!(
        s1.contains("state: done")
            && s1.contains("title: Read lines — strict")
            && s1.contains(&format!("commit={}", r.sha1)),
        "{s1}"
    );
}

/// GA-R-093, GA-R-199 — an open stage keeps its dashed title, tier and stop mark.
#[test]
fn it_rebuild_keeps_the_dashed_title_of_an_open_stage() {
    for (mark, stop) in [("", "stop: no"), (" stop", "stop: yes")] {
        let r = Repo::new();
        serve_dashed(&r, mark);
        r.rebuild();
        let s2 = r.ferrule(&["board", "show", "rb.s2"]).text();
        assert!(
            s2.contains("state: open")
                && s2.contains("title: Read lines — strict")
                && s2.contains("tier: batched")
                && s2.contains(stop),
            "{s2}"
        );
    }
}

/// RU-E-058 — a rebuild from a shortened PR body writes the component rows
/// the body still holds.
#[test]
fn it_rebuild_keeps_the_shortened_architecture() {
    let r = Repo::new();
    let text = std::fs::read_to_string(fixtures().join("pr/rebuild.txt"))
        .unwrap()
        .replace("SHA0", &r.sha0)
        .replace("SHA1", &r.sha1);
    let cut = text.find("| `ClientState` |").unwrap();
    let after = text.find("Closes #21").unwrap();
    let text = format!(
        "{}\n4 lines are left out. Read them with `ferrule pr body rb draft` on the machine of the run.\n\n{}",
        &text[..cut],
        &text[after..]
    );
    r.gh.serve(&["pr", "view", "22", "--json", GH_FIELDS], &gh_json(&text));
    r.rebuild();
    let arch = std::fs::read_to_string(r.root.join(".ferrule/runs/rb/architecture.md")).unwrap();
    assert_eq!(
        arch,
        "# rb — architecture (rebuilt)\n\n## Components\n\n\
         | Component | Kind | Crate › module | Change | Role |\n\
         |---|---|---|---|---|\n\
         | `Backoff` | struct | ferrowl-modbus › client::reconnect | new | delay doubling from 1s to 30s |\n"
    );
}
