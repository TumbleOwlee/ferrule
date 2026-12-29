use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// What the hook decided for a Bash call.
#[derive(Debug, PartialEq, Eq)]
enum Got {
    Allow,
    Deny,
    Rewrite(String),
}

fn run_hook(kind: &str, cwd: &Path, payload: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", kind])
        .current_dir(cwd)
        .env("CLAUDE_PROJECT_DIR", cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(payload).unwrap();
    child.wait_with_output().unwrap()
}

fn hook(kind: &str, cwd: &Path, cmd: &str) -> Got {
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd, "description": "d"},
        "cwd": cwd,
    });
    let out = run_hook(kind, cwd, payload.to_string().as_bytes());
    assert_eq!(out.status.code(), Some(0), "{cmd}");
    if out.stdout.is_empty() {
        return Got::Allow;
    }
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let h = &v["hookSpecificOutput"];
    if h["permissionDecision"] == "deny" {
        return Got::Deny;
    }
    assert_eq!(h["updatedInput"]["description"], "d", "other fields kept");
    Got::Rewrite(h["updatedInput"]["command"].as_str().unwrap().to_owned())
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let numbered = |n: usize| -> String { (1..=n).map(|i| i.to_string() + "\n").collect() };
    let words = |n: usize| -> String { "w ".repeat(n).trim_end().to_owned() + "\n" };
    std::fs::write(dir.path().join("big.txt"), numbered(201)).unwrap();
    std::fs::write(dir.path().join("big.md"), numbered(201)).unwrap();
    std::fs::write(dir.path().join("at-limit.txt"), numbered(200)).unwrap();
    std::fs::write(dir.path().join("wordy.txt"), words(1501)).unwrap();
    std::fs::write(dir.path().join("wordy-ok.txt"), words(1500)).unwrap();
    std::fs::write(dir.path().join("notes.md"), "# x\n").unwrap();
    dir
}

fn check(kind: &str, cwd: &Path, cases: &[(&str, &str)]) {
    for (cmd, want) in cases {
        let got = hook(kind, cwd, cmd);
        let ok = match *want {
            "allow" => got == Got::Allow,
            "deny" => got == Got::Deny,
            _ => unreachable!(),
        };
        assert!(ok, "{kind} {cmd:?}: expected {want}, got {got:?}");
    }
}

#[test]
fn it_shell_guard_refuses_floods_and_writes_to_ferrules_files() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("cat notes.md", "allow"),
            ("cat notes.md | head -5", "allow"),
            ("cat big.txt", "deny"),
            ("cat big.txt > copy.txt", "allow"),
            ("git diff", "deny"),
            ("git diff main...HEAD", "deny"),
            ("git diff --stat", "allow"),
            ("git diff main -- src", "allow"),
            ("git show main:src/x.rs", "allow"),
            ("find . -type f", "deny"),
            ("find . -type f -name '*.rs'", "allow"),
            ("ls -la", "allow"),
            ("echo x >> .ferrule/state.db", "deny"),
            ("sqlite3 .ferrule/state.db 'select 1'", "deny"),
            ("rm -f /x/.ferrule/state.db-wal", "deny"),
            ("echo x | tee .ferrule/ferrule.lock", "deny"),
            ("cp backup.db .ferrule/state.db", "deny"),
            ("echo x >> .ferrule/runs/demo/review.md", "allow"),
            ("echo 'x' > .ferrule/ferrule.toml", "deny"),
            ("printf '[guard]' >> .ferrule/ferrule.toml", "deny"),
            ("cp x .claude/settings.json", "deny"),
            ("sed -i s/x/y/ .claude/settings.local.json", "deny"),
            ("cat .claude/settings.json", "allow"),
            ("echo x > src/settings.json", "allow"),
            ("git config core.hooksPath /dev/null", "deny"),
            ("git config --local core.hookspath x", "deny"),
            ("git -c core.hooksPath=/dev/null commit -m x", "deny"),
            ("git config --get core.hooksPath", "allow"),
            ("ferrule board log demo green", "allow"),
            ("echo 'cat notes.md'", "allow"),
            ("echo $(cat notes.md)", "allow"),
        ],
    );
}

#[test]
fn it_shell_guard_refuses_ferrules_files_however_they_are_named() {
    let p = project();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    check(
        "shell",
        p.path(),
        &[
            (
                "python3 -c 'import sqlite3; sqlite3.connect(\".ferrule/state.db\")'",
                "deny",
            ),
            ("perl -e 'unlink \"/x/.ferrule/ferrule.lock\"'", "deny"),
            ("bash -c 'rm .ferrule/state.db'", "deny"),
            ("sed -i s/a/b/ .ferrule/ferrule.lock", "deny"),
            ("echo .ferrule/state.db | xargs rm", "deny"),
            (
                "cd .ferrule && sqlite3 state.db 'delete from cards'",
                "deny",
            ),
            ("cd .ferrule && echo x > state.db", "deny"),
            (
                "cd .ferrule && python3 -c 'open(\"ferrule.lock\", \"w\")'",
                "deny",
            ),
            (
                "python3 <<'EOF'\nimport os; os.remove('.ferrule/state.db')\nEOF",
                "deny",
            ),
            ("sh <<< 'rm .ferrule/ferrule.lock'", "deny"),
            ("rm .ferrule/state.d?", "deny"),
            ("rm .ferrule/*", "deny"),
            ("cd .ferrule && rm *.db", "deny"),
            ("ls -la .ferrule/state.db", "allow"),
            ("git diff -- .ferrule/ferrule.lock", "allow"),
            ("git check-ignore .ferrule/state.db", "allow"),
            ("grep version .ferrule/ferrule.lock", "allow"),
            ("ls .ferrule/*", "allow"),
            ("cat .ferrule/runs/*/review.verdict.md | head", "allow"),
            ("cp notes.md .ferrule/runs/demo/notes.md", "allow"),
            ("python3 -c 'print(1)'", "allow"),
            ("cd .ferrule && ls", "allow"),
        ],
    );
}

#[test]
fn it_shell_guard_names_the_ferrule_command_for_raw_git_and_gh() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("git commit -m x", "deny"),
            ("git -C sub commit -m x", "deny"),
            ("cd /tmp && git commit -m x", "deny"),
            ("env git commit -m x", "deny"),
            ("git commit --dry-run -m x", "allow"),
            ("git push -u origin feat/demo", "deny"),
            ("git worktree add ../wt -b x", "deny"),
            ("git worktree list", "allow"),
            ("git log --oneline -5", "allow"),
            ("git status --short", "allow"),
            ("git fetch -q origin main", "allow"),
            ("gh issue create --title t --body b", "deny"),
            ("gh issue comment 12 --body-file f", "deny"),
            ("gh issue list --state open", "allow"),
            ("gh issue view 12", "deny"),
            ("gh pr view 34 | head", "deny"),
            ("gh pr create --draft", "deny"),
            ("gh pr ready 34", "deny"),
            ("gh pr checks 34", "allow"),
            ("gh run view 99 --log-failed", "deny"),
            ("gh run view 99 --job 7 --log", "deny"),
            ("gh run view 99", "allow"),
            ("gh run view 99 --json jobs,status", "allow"),
            ("gh api repos/o/r/pulls", "allow"),
            (
                "gh api -X POST repos/o/r/pulls/1/comments -f body=x",
                "deny",
            ),
            ("gh api graphql -F id=x -f query=y", "deny"),
        ],
    );
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": "gh pr create --draft"},
        "cwd": p.path(),
    });
    let out = run_hook("shell", p.path(), payload.to_string().as_bytes());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let reason = v["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("Use: ferrule pr open <slug>"), "{reason}");
}

#[test]
fn it_shell_guard_sees_through_wrappers_and_fails_closed() {
    let p = project();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    check(
        "shell",
        p.path(),
        &[
            ("timeout 60 git push", "deny"),
            ("bash -c \"git commit -m x\"", "deny"),
            ("gh -R o/r pr create", "deny"),
            ("nice -n 5 git push", "deny"),
            ("find . -exec git commit -m x \\;", "deny"),
            ("echo x | xargs -n 1 git push origin", "deny"),
            ("eval 'git push'", "deny"),
            ("bash <<EOF\ngit push\nEOF", "deny"),
            ("\"$(which git)\" push", "deny"),
            ("/usr/lib/git-core/git-commit -m x", "deny"),
            ("git -c alias.ci=commit ci -m x", "deny"),
            ("git merge feat", "deny"),
            ("git update-ref refs/heads/main abc", "deny"),
            ("echo $'x'", "deny"),
            ("(( n << 1 ))\ngit push", "deny"),
            ("rm -rf .ferrule", "deny"),
            ("git -C .ferrule clean -fdx", "deny"),
            ("rm .ferrule/sta{te,x}.db", "deny"),
            ("rm .ferrule/STATE.DB", "deny"),
            ("cd .fer* && rm state.db", "deny"),
            ("echo $(git rev-parse HEAD)", "allow"),
            ("timeout 600 cargo test -q", "allow"),
            ("git merge-base main HEAD", "allow"),
            ("gh -R o/r pr list", "allow"),
        ],
    );
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": "timeout 60 git push"},
        "cwd": p.path(),
    });
    let out = run_hook("shell", p.path(), payload.to_string().as_bytes());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let reason = v["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("Use: ferrule pr push"), "{reason}");
}

#[test]
fn it_shell_guard_honours_the_projects_allow_list() {
    let p = project();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    std::fs::write(
        p.path().join(".ferrule/ferrule.toml"),
        "[guard]\nallow = [\"gh api\", \"gh issue create\"]\n",
    )
    .unwrap();
    check(
        "shell",
        p.path(),
        &[
            ("gh api -X POST repos/o/r/issues -f title=x", "allow"),
            ("gh issue create --title t", "allow"),
            ("gh issue edit 3 --title t", "deny"),
        ],
    );
}

#[test]
fn it_shell_guard_resolves_cat_after_cd() {
    let p = project();
    std::fs::create_dir(p.path().join("sub")).unwrap();
    std::fs::write(p.path().join("sub/inner.md"), "y\n".repeat(201)).unwrap();
    check(
        "shell",
        p.path(),
        &[
            ("cd sub && cat inner.md", "deny"),
            ("cd nosuch; cat big.md", "deny"),
            ("cat inner.md", "allow"),
        ],
    );
}

/// SG-R-001, SG-R-002, SG-R-003, SG-R-004, SG-R-005, SG-E-001, SG-E-002 —
/// the hook lets the format check run and refuses writing forms.
#[test]
fn it_read_only_guard_lets_the_format_check_run() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("cargo fmt --check", "allow"),
            ("cargo fmt --all --check", "allow"),
            ("cargo fmt -p ferrule --check", "allow"),
            ("cargo fmt -- --check", "allow"),
            ("cargo fmt", "deny"),
            ("cargo fmt --all", "deny"),
            (
                "cargo fmt --check --print-config default rustfmt.toml",
                "deny",
            ),
            ("cargo fmt --check -- --config x=y", "deny"),
        ],
    );
}

/// GA-R-151, SG-R-023 — the checker guard allows reads and a rewrite of its
/// two result files, and refuses the review append and every other write.
#[test]
fn it_checker_guard_allows_reads_and_its_result_files_only() {
    let p = project();
    check(
        "checker",
        p.path(),
        &[
            ("git diff main...HEAD -- src", "allow"),
            ("git grep -n MB-R-161 main -- docs/specs", "allow"),
            ("cargo test 2>&1 | tail -5", "allow"),
            ("ferrule run diff s --specs", "allow"),
            ("sed -n '1,5p' f", "allow"),
            (
                "cat > .ferrule/runs/demo/check-comprehension.md <<EOF\nx\nEOF",
                "allow",
            ),
            ("echo x > .ferrule/runs/demo/check-zoom-out.md", "allow"),
            ("tee .ferrule/runs/demo/check-zoom-out.md", "allow"),
            ("echo x >> .ferrule/runs/demo/review.md", "deny"),
            ("echo x > .ferrule/runs/demo/spec-diff.md", "deny"),
            ("echo x > .ferrule/runs/demo/architecture.md", "deny"),
            ("echo x > src/lib.rs", "deny"),
            ("rm -rf target", "deny"),
            ("git checkout src/x.rs", "deny"),
        ],
    );
}

#[test]
fn it_reviewer_guard_allows_reads_and_the_review_files_only() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("git checkout src/x.rs", "deny"),
            ("git diff main...HEAD -- src", "allow"),
            ("git grep -n MB-R-161 main -- docs/specs", "allow"),
            ("echo x >> .ferrule/runs/demo/review.md", "allow"),
            (
                "cat > .ferrule/runs/demo/review.verdict.md <<EOF\nx\nEOF",
                "allow",
            ),
            ("echo x > .ferrule/runs/demo/review.md", "deny"),
            ("echo x > src/lib.rs", "deny"),
            ("rm -rf target", "deny"),
            ("cargo test 2>&1 | tail -5", "allow"),
            ("cargo fmt", "deny"),
            ("grep -rn '=>' src > /dev/null", "allow"),
            ("echo $(rm -f x)", "deny"),
            ("for f in a b; do rm $f; done", "deny"),
            ("awk '$2 > 5 { print $1 }' f", "allow"),
            ("awk '{ print > \"out\" }' f", "deny"),
            ("sed -n '1,5p' f", "allow"),
            ("sed -i s/a/b/ f", "deny"),
            ("gh pr comment 3 --body x", "deny"),
            ("gh pr diff 3", "deny"),
            ("timeout 5 rm -rf x", "deny"),
            ("git diff --output=src/main.rs", "deny"),
            ("ferrule run diff s --specs", "allow"),
            ("gh api -X POST repos/o/r/issues", "deny"),
            ("git stash list", "deny"),
            ("git stash", "deny"),
            ("git branch -D x", "deny"),
            ("make", "deny"),
            ("git branch", "allow"),
            ("python3 -c 'print(1)'", "deny"),
            ("bash -c 'ls'", "deny"),
        ],
    );
}

/// Attribution text is assembled at run time so this file carries none
/// literally.
fn co() -> String {
    ["Co", "Authored", "By"].join("-")
}

fn gen_with() -> String {
    ["Generated", "with"].join(" ")
}

#[test]
fn it_attribution_is_stripped_not_refused() {
    let p = tempfile::tempdir().unwrap();
    let (co, gw) = (co(), gen_with());
    let co_lower = co.to_lowercase();
    let cases = [
        (
            format!("git commit -m \"fix: x\n\n{co}: Someone <a@b.c>\""),
            "git commit -m 'fix: x'".to_owned(),
        ),
        (
            format!("gh pr create --title t --body \"{gw} a tool\""),
            "gh pr create --title t --body ''".to_owned(),
        ),
        (
            format!("git commit -F - <<EOF\nfix: x\n\n🤖 {gw} a tool\nEOF"),
            "git commit -F - <<EOF\nfix: x\nEOF".to_owned(),
        ),
        (
            format!("git commit --trailer \"{co}: X <a@b.c>\" -m x"),
            "git commit -m x".to_owned(),
        ),
        (
            format!("git commit --trailer {co_lower}:X -m x"),
            "git commit -m x".to_owned(),
        ),
        (
            format!("git commit --trailer={co_lower}:X -m x"),
            "git commit -m x".to_owned(),
        ),
        (
            format!("git commit -F - <<EOF\nfix: x\n\n- 🤖 {gw} a tool\nEOF"),
            "git commit -F - <<EOF\nfix: x\nEOF".to_owned(),
        ),
        (
            format!("git commit -F - <<EOF\nfix: x\n\n*{gw} a tool*\nEOF"),
            "git commit -F - <<EOF\nfix: x\nEOF".to_owned(),
        ),
        (
            format!("git commit -F - <<EOF\nfix: x\n\n🤖 *{gw} a tool*\nEOF"),
            "git commit -F - <<EOF\nfix: x\nEOF".to_owned(),
        ),
        (
            format!("git commit --trailer {co_lower}=A -m x"),
            "git commit -m x".to_owned(),
        ),
        (
            format!("gh pr create --title t --body \"x\\n\\n{co_lower}: A\""),
            "gh pr create --title t --body 'x'".to_owned(),
        ),
        (
            format!("git commit -F - <<EOF\nfix: x\n\n> {gw} a tool\nEOF"),
            "git commit -F - <<EOF\nfix: x\nEOF".to_owned(),
        ),
    ];
    for (cmd, want) in cases {
        assert_eq!(
            hook("attribution", p.path(), &cmd),
            Got::Rewrite(want),
            "{cmd}"
        );
    }
    check(
        "attribution",
        p.path(),
        &[
            ("git commit -m \"fix: x\"", "allow"),
            (
                "git commit -m \"docs: images regenerated with images/capture.py\"",
                "allow",
            ),
            (
                "git commit -m \"fix: hook no longer matches generated with in prose\"",
                "allow",
            ),
        ],
    );
}

#[test]
fn it_attribution_in_a_cat_heredoc_message_is_stripped() {
    let p = tempfile::tempdir().unwrap();
    let (co, gw) = (co(), gen_with());
    let heads = [
        ("gh pr create --title x --body", "'EOF'"),
        ("gh pr review 3 --approve --body", "EOF"),
        ("gh release create v1 --notes", "'EOF'"),
        ("git tag -a v1 -m", "'EOF'"),
    ];
    let make = |head: &str, delim: &str, footer: &str| {
        format!(
            "{head} \"$(cat <<{delim}\n## Summary\n\n  - it's  x \\n $y\n{footer}EOF\n)\" && echo done"
        )
    };
    for (head, delim) in heads {
        for footer in [
            format!("\n🤖 {gw} [Claude Code](https://claude.com/claude-code)\n"),
            format!("\n{co}: Claude <noreply@anthropic.com>\n"),
        ] {
            assert_eq!(
                hook("attribution", p.path(), &make(head, delim, &footer)),
                Got::Rewrite(make(head, delim, "")),
                "{head}"
            );
        }
    }
    check(
        "attribution",
        p.path(),
        &[(
            "gh pr create --title x --body \"$(cat <<'EOF'\nSummary\nEOF\n)\"",
            "allow",
        )],
    );
}

#[test]
fn it_attribution_in_a_message_file_is_refused() {
    let p = tempfile::tempdir().unwrap();
    std::fs::write(
        p.path().join("msg.txt"),
        format!("fix: x\n\n{}: A <a@b>\n", co()),
    )
    .unwrap();
    std::fs::write(p.path().join("ok.txt"), "fix: x\n").unwrap();
    check(
        "attribution",
        p.path(),
        &[
            ("git commit -F msg.txt", "deny"),
            ("gh pr create --body-file msg.txt", "deny"),
            ("git commit -F ok.txt", "allow"),
        ],
    );
}

#[test]
fn it_unreadable_payload_blocks() {
    let p = tempfile::tempdir().unwrap();
    for hook in ["shell", "reviewer", "checker", "prober", "attribution"] {
        for payload in [
            &b"not json"[..],
            b"{\"tool_name\": \"Bash\", \"tool_input\": {\"command\": \"ls \xff\"}}",
        ] {
            let out = run_hook(hook, p.path(), payload);
            assert_eq!(out.status.code(), Some(2), "{hook}");
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
fn it_other_tools_pass() {
    let p = tempfile::tempdir().unwrap();
    let payload = json!({"tool_name": "Read", "tool_input": {"file_path": "x"}, "cwd": p.path()});
    let out = run_hook("shell", p.path(), payload.to_string().as_bytes());
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
}

#[test]
fn it_reviewer_refuses_the_configured_mutating_commands() {
    let p = tempfile::tempdir().unwrap();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    std::fs::write(
        p.path().join(".ferrule/ferrule.toml"),
        "[hook.readonly]\nmutating = [\"npm install\"]\n",
    )
    .unwrap();
    check(
        "reviewer",
        p.path(),
        &[
            ("npm install left-pad", "deny"),
            ("npm ls", "deny"),
            ("ls", "allow"),
            ("env CI=1 npm install", "deny"),
        ],
    );
}

#[test]
fn it_reviewer_allows_the_configured_commands() {
    let p = tempfile::tempdir().unwrap();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    std::fs::write(
        p.path().join(".ferrule/ferrule.toml"),
        "[hook.readonly]\nallow = [\"make check\"]\n",
    )
    .unwrap();
    check(
        "reviewer",
        p.path(),
        &[
            ("make check", "allow"),
            ("make check | tail", "allow"),
            ("make install", "deny"),
        ],
    );
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap()
}

fn git_hook(dir: &Path, args: &[&str], stdin: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "git"])
        .args(args)
        .current_dir(dir)
        .env("CLAUDE_PROJECT_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn it_git_hooks_refuse_main_and_strip_trailers() {
    let p = tempfile::tempdir().unwrap();
    let repo = p.path();
    assert!(git(repo, &["init", "-q", "-b", "main"]).status.success());
    assert_eq!(git_hook(repo, &["pre-commit"], "").status.code(), Some(1));
    assert!(
        git(repo, &["checkout", "-q", "-b", "feat/x"])
            .status
            .success()
    );
    assert_eq!(git_hook(repo, &["pre-commit"], "").status.code(), Some(0));

    let push_main = "refs/heads/feat/x abc refs/heads/main def\n";
    assert_eq!(
        git_hook(repo, &["pre-push", "origin", "u"], push_main)
            .status
            .code(),
        Some(1)
    );
    let push_feat = "refs/heads/feat/x abc refs/heads/feat/x def\n";
    assert_eq!(
        git_hook(repo, &["pre-push", "origin", "u"], push_feat)
            .status
            .code(),
        Some(0)
    );

    let msg = repo.join("MSG");
    std::fs::write(&msg, format!("Fix it\n\n{}: A <a@b>\n", co())).unwrap();
    assert_eq!(
        git_hook(repo, &["commit-msg", msg.to_str().unwrap()], "")
            .status
            .code(),
        Some(0)
    );
    assert_eq!(std::fs::read_to_string(&msg).unwrap(), "Fix it\n");
}

#[test]
fn it_session_start_names_unfinished_cards() {
    let p = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "session-start"])
        .env("CLAUDE_PROJECT_DIR", p.path())
        .current_dir(p.path())
        .output()
        .unwrap();
    assert!(out.stdout.is_empty());
    let new = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["board", "new", "demo", "--state", "inprogress"])
        .env("CLAUDE_PROJECT_DIR", p.path())
        .current_dir(p.path())
        .output()
        .unwrap();
    assert!(new.status.success());
    let out = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "session-start"])
        .env("CLAUDE_PROJECT_DIR", p.path())
        .current_dir(p.path())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("demo inprogress\n") && text.contains("ferrule guide show resume"),
        "{text}"
    );
}

#[test]
fn it_shell_guard_refuses_removing_the_tree_that_holds_the_board() {
    let p = project();
    std::fs::create_dir_all(p.path().join(".ferrule")).unwrap();
    std::fs::write(p.path().join(".ferrule/state.db"), "").unwrap();
    std::fs::create_dir_all(p.path().join("sub/deeper")).unwrap();
    let sub = p.path().join("sub");
    check(
        "shell",
        p.path(),
        &[
            ("rm -rf .", "deny"),
            ("rm -rf \"$PWD\"", "deny"),
            ("rm -rf $(pwd)", "deny"),
            ("rm -rf .*", "deny"),
            ("rm -rf sub", "allow"),
            ("rm big.txt", "allow"),
            ("mv . ../elsewhere", "deny"),
            ("find . -name state.db -delete", "deny"),
            ("find . -delete", "deny"),
            ("find . -name '*.tmp' -delete", "allow"),
            ("find sub -delete", "allow"),
            ("git stash --all", "deny"),
            ("git stash push -a", "deny"),
            ("git stash -u", "allow"),
            ("git stash list", "allow"),
            ("cd - && rm state.db", "deny"),
            ("cd sub && popd && rm -rf state.db", "deny"),
            ("cd sub && rm -rf ..", "deny"),
        ],
    );
    check(
        "shell",
        &sub,
        &[
            ("git clean -fdx ..", "deny"),
            ("git clean -fdx :/", "deny"),
            ("git -C deeper clean -fdx :/", "deny"),
            ("git clean -fdx", "allow"),
            ("git clean -fdx deeper", "allow"),
        ],
    );
}

#[test]
fn it_shell_guard_reads_interpreter_code_and_scripts_it_wrote() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("python3 -c 'import os; os.system(\"git push\")'", "deny"),
            (
                "python3 -c 'import subprocess; subprocess.run([\"git\", \"push\"])'",
                "deny",
            ),
            ("perl -e 'system(\"git push\")'", "deny"),
            (
                "node -e 'require(\"child_process\").execSync(\"gh pr create\")'",
                "deny",
            ),
            ("ruby -e '`git commit -m x`'", "deny"),
            ("awk 'BEGIN{system(\"git push\")}'", "deny"),
            ("sed '1e git push' big.txt", "deny"),
            (
                "python3 <<'EOF'\nimport os\nos.system('git push')\nEOF",
                "deny",
            ),
            (
                "python3.12 -c 'import os; os.system(\"git push origin x\")'",
                "deny",
            ),
            ("echo 'git push' > s.sh && bash s.sh", "deny"),
            ("printf 'git push\\n' > s.sh; chmod +x s.sh; ./s.sh", "deny"),
            ("echo x | tee s.py && python3 s.py", "deny"),
            ("echo 'git push' > s.sh && source s.sh", "deny"),
            ("bash -s < <(echo 'git push')", "deny"),
            ("bash < /dev/stdin", "deny"),
            ("python3 -c 'print(1)'", "allow"),
            ("python3 tools/gen.py > out.txt", "allow"),
            ("awk '{print $1}' big.txt", "allow"),
            ("sed -n '/git push/p' big.txt", "allow"),
            ("echo x > out.txt && cat out.txt | head -1", "allow"),
            ("diff <(sort a) <(sort b)", "allow"),
        ],
    );
}

/// SG-R-008 — a raw `git rebase` is refused even when the command it hands to git is harmless.
#[test]
fn it_shell_guard_reads_commands_git_settings_hand_to_git() {
    let p = project();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(p.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "alias.ci", "commit"])
        .current_dir(p.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "alias.sh", "!git push"])
        .current_dir(p.path())
        .status()
        .unwrap();
    check(
        "shell",
        p.path(),
        &[
            (
                "GIT_CONFIG_PARAMETERS='alias.ci=commit' git ci -m x",
                "deny",
            ),
            (
                "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=alias.p GIT_CONFIG_VALUE_0=push git p",
                "deny",
            ),
            ("env GIT_CONFIG_COUNT=1 git status", "deny"),
            ("export GIT_CONFIG_GLOBAL=/tmp/x", "deny"),
            ("git -c help.autocorrect=immediate pus origin main", "deny"),
            ("git config help.autocorrect 1", "deny"),
            ("git -c diff.external='git push' diff -- a", "deny"),
            ("git -c core.sshCommand='git push' fetch", "deny"),
            ("git -c core.pager='sh -c \"git push\"' log", "deny"),
            ("git config core.pager 'git push'", "deny"),
            ("GIT_SSH_COMMAND='git push' git fetch", "deny"),
            ("GIT_PAGER='git commit -m x' git log", "deny"),
            ("git --config-env=core.pager=X log", "deny"),
            ("git rebase -x 'git push' HEAD~1", "deny"),
            ("git rebase --exec='git commit --amend' HEAD~1", "deny"),
            ("git rebase -x 'cargo test' HEAD~2", "deny"),
            ("git bisect run git push", "deny"),
            ("git submodule foreach 'git push'", "deny"),
            ("git pull", "deny"),
            ("git pull --rebase", "deny"),
            ("git ci -m x", "deny"),
            ("git sh", "deny"),
            ("git pull --ff-only", "allow"),
            (
                "git -c user.name=t -c user.email=t@t log -1 --stat",
                "allow",
            ),
            ("git config user.name 'A B'", "allow"),
            ("git bisect run cargo test", "allow"),
            ("GIT_PAGER=cat git log --stat", "allow"),
            ("git status", "allow"),
        ],
    );
}

#[test]
fn it_shell_guard_sees_gh_writes_however_spelled() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("gh api -XPOST repos/o/r/issues -fbody=x", "deny"),
            ("gh api -X=POST repos/o/r/issues", "deny"),
            ("gh api -XDELETE repos/o/r/issues/1", "deny"),
            ("gh api repos/o/r/issues -Ftitle=x", "deny"),
            ("gh api repos/o/r/issues --field=title=x", "deny"),
            ("gh api repos/o/r/issues --input=body.json", "deny"),
            ("gh issue new --title x", "deny"),
            ("gh pr new --fill", "deny"),
            ("gh api -XGET repos/o/r/issues", "allow"),
            ("gh api repos/o/r/pulls/1", "allow"),
        ],
    );
}

/// SG-R-009, SG-R-011, SG-R-013, SG-R-018, SG-E-004 — the read-only guard judges an
/// `rtk`-wrapped command as the bare program.
#[test]
fn it_read_only_guard_judges_rtk_commands_as_the_bare_program() {
    let p = project();
    let allow = [
        "rtk cargo fmt --check",
        "rtk cargo fmt --all -- --check",
        "rtk git log -1",
        "rtk -v git log -1",
        "rtk --ultra-compact git status",
        "rtk grep x notes.md",
        "rtk rg x",
        "rtk find . -name x",
        "rtk ls",
        "rtk tree",
        "rtk wc notes.md",
        "rtk diff notes.md big.txt",
        "rtk read notes.md",
        "rtk read -l minimal notes.md",
        "rtk read big.txt --max-lines 50",
        "rtk git log -1 | wc -l",
    ];
    let deny = [
        "rtk git commit -m x",
        "rtk cargo fmt",
        "rtk cargo fmt --check --print-config default r.toml",
        "rtk cargo fmt --check -- --config x=y",
        "rtk -v git commit -m x",
        "rtk rg --pre x y",
        "rtk grep --pre x y",
        "rtk grep x . --hostname-bin y",
        "rtk find . -delete",
        "rtk tree -o x",
        "ls; rtk git commit -m x",
        "rtk read big.txt > out.txt",
        "rtk read big.txt",
        "rtk read -l minimal big.txt",
    ];
    let cases: Vec<(&str, &str)> = allow
        .iter()
        .map(|c| (*c, "allow"))
        .chain(deny.iter().map(|c| (*c, "deny")))
        .collect();
    check("reviewer", p.path(), &cases);
}

/// SG-R-014, SG-E-003, SG-E-005 — other `rtk` forms stay refused.
#[test]
fn it_read_only_guard_refuses_other_rtk_forms() {
    let p = project();
    let cases: Vec<(&str, &str)> = [
        "rtk",
        "rtk --version",
        "rtk -v",
        "rtk run x",
        "rtk proxy git log",
        "rtk err cargo test",
        "rtk test cargo test",
        "rtk summary ls",
        "rtk curl x",
        "rtk wget x",
        "rtk docker ps",
        "rtk config",
        "rtk --foo git log -1",
        "rtk --foo x git log -1",
    ]
    .iter()
    .map(|c| (*c, "deny"))
    .collect();
    check("reviewer", p.path(), &cases);
}

/// SG-R-010, SG-R-012, SG-R-013, SG-R-015, SG-R-016, SG-R-018, SG-E-004, SG-E-006 —
/// the shell guard judges an `rtk`-wrapped command as the bare program.
#[test]
fn it_shell_guard_judges_rtk_commands_as_the_bare_program() {
    let p = project();
    let allow = [
        "rtk read notes.md",
        "rtk -v read notes.md",
        "rtk read -l notes.md nosuch.txt",
        "rtk read .claude/settings.json",
        "rtk read big.txt --max-lines 50",
        "rtk read -m 5 notes.md",
        "rtk read notes.md --max-lines 5",
        "rtk read big.txt --tail-lines 20",
        "rtk read big.txt > copy.txt",
        "rtk read notes.md | head -5",
        "rtk git diff --stat",
        "rtk git log -1",
    ];
    let deny = [
        "rtk read big.txt",
        "rtk -v read big.md",
        "rtk read -l notes.md big.md",
        "rtk git diff",
        "rtk find . -type f",
        "rtk git commit -m x",
        "rtk git push",
        "rtk read big.txt > .ferrule/state.db",
        "git status && rtk git commit -m x",
    ];
    let cases: Vec<(&str, &str)> = allow
        .iter()
        .map(|c| (*c, "allow"))
        .chain(deny.iter().map(|c| (*c, "deny")))
        .collect();
    check("shell", p.path(), &cases);
}

/// Runs `cases` on both guards.
fn both(p: &Path, cases: &[(&str, &str)]) {
    check("shell", p, cases);
    check("reviewer", p, cases);
}

/// The reason a guard gives for denying `cmd`.
fn deny_reason(kind: &str, cwd: &Path, cmd: &str) -> String {
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd, "description": "d"},
        "cwd": cwd,
    });
    let out = run_hook(kind, cwd, payload.to_string().as_bytes());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// SG-R-018 — a `cat` within both limits, or an `rtk read` of one, passes
/// each guard.
#[test]
fn it_cat_within_the_limits_passes_each_guard() {
    let p = project();
    both(
        p.path(),
        &[
            ("cat notes.md", "allow"),
            ("cat at-limit.txt", "allow"),
            ("cat wordy-ok.txt", "allow"),
            ("rtk read at-limit.txt", "allow"),
        ],
    );
}

/// SG-E-007 — a `cat` over either limit is refused on each guard, with a
/// hint naming the section read commands.
#[test]
fn it_cat_over_a_limit_is_refused_with_the_section_hint() {
    let p = project();
    for cmd in ["cat big.txt", "cat wordy.txt", "rtk read big.txt"] {
        for kind in ["shell", "reviewer"] {
            assert_eq!(hook(kind, p.path(), cmd), Got::Deny, "{kind} {cmd}");
            let reason = deny_reason(kind, p.path(), cmd);
            assert!(
                reason.contains("ferrule file section"),
                "{kind} {cmd}: {reason}"
            );
        }
    }
}

/// SG-E-007 — a `cat` whose output a pipe, substitution or redirect
/// captures is not limited.
#[test]
fn it_captured_cat_is_not_limited() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("cat big.txt | head -5", "allow"),
            ("cat big.txt > copy.txt", "allow"),
            ("echo $(cat big.txt)", "allow"),
        ],
    );
    check("reviewer", p.path(), &[("cat big.txt | head -5", "allow")]);
}

/// SG-R-019 — `[guard] cat_max_lines` sets the line limit.
#[test]
fn it_cat_limits_come_from_the_guard_table() {
    let p = project();
    std::fs::create_dir(p.path().join(".ferrule")).unwrap();
    std::fs::write(
        p.path().join(".ferrule/ferrule.toml"),
        "[guard]\ncat_max_lines = 1\n",
    )
    .unwrap();
    both(
        p.path(),
        &[("cat at-limit.txt", "deny"), ("cat notes.md", "allow")],
    );
}

/// SG-E-024 — the limits apply to the sum over every file a `cat` names.
#[test]
fn it_cat_counts_several_files_together() {
    let p = project();
    both(p.path(), &[("cat at-limit.txt notes.md", "deny")]);
}

/// SG-E-025 — what `cat` reads from stdin does not count.
#[test]
fn it_cat_of_stdin_is_not_counted() {
    let p = project();
    both(p.path(), &[("cat < big.txt", "allow"), ("cat -", "allow")]);
}

/// SG-E-026 — an operand that is no readable text file adds nothing, a glob
/// included whether it matches or not.
#[test]
fn it_cat_of_an_unreadable_operand_adds_nothing() {
    let p = project();
    std::fs::create_dir(p.path().join("adir")).unwrap();
    std::fs::write(p.path().join("bin.dat"), [0xff_u8, 0xfe, b'\n'].repeat(300)).unwrap();
    both(
        p.path(),
        &[
            ("cat adir", "allow"),
            ("cat nosuch.txt", "allow"),
            ("cat bin.dat", "allow"),
            ("cat *.nomatch", "allow"),
            ("cat *.txt", "allow"),
        ],
    );
}

/// S15, SG-R-020, SG-R-021, SG-R-022, SG-R-023 — a reviewer's short `cat`, `date`, `sha256sum`,
/// `rtk bypass rg`, ferrule read commands and an append to `review.md` pass
/// the reviewer's guard, and a real write is still refused.
#[test]
fn it_reviewer_reads_pass_the_guard() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("cat notes.md", "allow"),
            ("date", "allow"),
            ("date -u +%F", "allow"),
            ("sha256sum notes.md", "allow"),
            ("rtk bypass rg x", "allow"),
            ("ferrule board show demo", "allow"),
            ("ferrule board dump", "allow"),
            ("ferrule board dump --run demo --archived", "allow"),
            ("ferrule issue milestones", "allow"),
            ("ferrule ci failed", "allow"),
            ("echo x >> .ferrule/runs/demo/review.md", "allow"),
            ("echo x > src/lib.rs", "deny"),
            ("rm -rf target", "deny"),
            ("git stash", "deny"),
        ],
    );
}

/// SG-E-014 — `date` that sets the clock is refused, a format or a date
/// operand is not.
#[test]
fn it_reviewer_refuses_setting_the_clock() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("date -s 2020-01-01", "deny"),
            ("date --set=x", "deny"),
            ("date --se x", "deny"),
            ("date -us x", "deny"),
            ("date -Iseconds", "allow"),
            ("date -dyesterday", "allow"),
            ("date -u", "allow"),
        ],
    );
}

/// SG-R-014, SG-R-021 — `rtk bypass rg` gets the verdict of `rg`.
#[test]
fn it_rtk_bypass_rg_gets_the_verdict_of_rg() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("rtk bypass rg x", "allow"),
            ("rtk -v bypass rg x", "allow"),
            ("rtk bypass rg --pre sh x", "deny"),
        ],
    );
}

/// SG-R-014, SG-E-010 — `rtk bypass` of another program stays refused.
#[test]
fn it_rtk_bypass_of_another_program_is_refused() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("rtk bypass cat f", "deny"),
            ("rtk bypass", "deny"),
            ("rtk run x", "deny"),
        ],
    );
}

/// Whether the reviewer guard denies `cmd` run from `cwd` with `TMPDIR` set
/// to `tmpdir`.
fn reviewer_denies_with_tmp(cwd: &Path, tmpdir: &Path, cmd: &str) -> bool {
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd, "description": "d"},
        "cwd": cwd,
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args(["hook", "reviewer"])
        .current_dir(cwd)
        .env("CLAUDE_PROJECT_DIR", cwd)
        .env("TMPDIR", tmpdir)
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
    !out.stdout.is_empty()
}

/// SG-E-021 — a ferrule read command may redirect into the system temp
/// directory, and nothing else may.
#[test]
fn it_reviewer_redirects_ferrule_reads_into_the_temp_dir() {
    let p = project();
    let t = tempfile::tempdir().unwrap();
    let tmp = t.path().to_string_lossy().into_owned();
    let cases = [
        (format!("ferrule board list > {tmp}/x"), false),
        (format!("ferrule board list >> {tmp}/x"), false),
        (format!("ferrule board log d x > {tmp}/y"), true),
        (format!("cat notes.md > {tmp}/y"), true),
        (format!("ferrule board list > {tmp}/../y"), true),
        (format!("ferrule board list > {tmp}x/y"), true),
    ];
    for (cmd, deny) in cases {
        assert_eq!(
            reviewer_denies_with_tmp(p.path(), t.path(), &cmd),
            deny,
            "{cmd}"
        );
    }
}

/// SG-R-023, SG-E-008 — the reviewer appends to `review.md` and never
/// overwrites it.
#[test]
fn it_review_md_takes_appends_only() {
    let p = project();
    check(
        "reviewer",
        p.path(),
        &[
            ("echo x >> .ferrule/runs/demo/review.md", "allow"),
            ("echo x > .ferrule/runs/demo/review.md", "deny"),
            ("tee .ferrule/runs/demo/review.md", "deny"),
        ],
    );
}

/// SG-R-024, SG-E-020 — a file written in a call is refused only when the
/// call runs it, `sed`, `awk` and `nawk` only when they load it as code or their
/// own script runs commands.
#[test]
fn it_written_file_is_refused_only_when_run() {
    let p = project();
    check(
        "shell",
        p.path(),
        &[
            ("echo x > f; cat f", "allow"),
            ("echo x >> f; sed -n 1p f", "allow"),
            ("echo x > f; awk '{print}' f", "allow"),
            ("echo x > f; nawk '{print}' f", "allow"),
            ("echo x > s; nawk -f s t", "deny"),
            ("echo x > f; nawk 'BEGIN{system(\"ls\")}' f", "deny"),
            ("echo x > f; sed -n 'w me' f", "allow"),
            ("echo x > f; sh f", "deny"),
            ("echo x > s; sed -f s t", "deny"),
            ("echo x > f; sed '1e ls' f", "deny"),
            ("echo x > f; awk 'BEGIN{system(\"ls\")}' f", "deny"),
            ("echo x > f; sed -n 'w s\n1e ls' f", "deny"),
            ("echo x > s; gawk -E s t", "deny"),
            ("echo x > s; gawk -i s '{print}' f", "deny"),
            ("echo x > s; gawk --inc s '{print}' f", "deny"),
            ("echo x > s; gawk --lo s '{print}' f", "deny"),
            ("echo x > s; gawk --exe s", "deny"),
            ("echo x > s; gawk --i s '{print}' f", "deny"),
            ("echo x > s; gawk --e s", "deny"),
            ("echo x > s; gawk --f s t", "deny"),
            ("echo x > s; gawk --l s '{print}' f", "deny"),
            ("echo x > s; gawk --includ s '{print}' f", "deny"),
            ("echo x > s; gawk --l=s '{print}' f", "deny"),
            ("echo x > s; gawk --inc=s '{print}' f", "deny"),
            ("echo x > f; sed -n -if 1p g", "allow"),
            ("echo x > f; gawk -ef f", "allow"),
            ("echo x > f; gawk -of '{print}' g", "allow"),
            ("echo x > f; gawk '@include \"f\"' g", "deny"),
        ],
    );
}

/// SG-R-027 — reading a settings file with `jq` is no write.
#[test]
fn it_settings_file_readers_are_no_writes() {
    let p = project();
    both(p.path(), &[("jq . .claude/settings.json", "allow")]);
}

/// SG-E-023 — a Python read of a settings file is refused with a hint
/// naming `jq` and `cat`.
#[test]
fn it_python_read_of_a_settings_file_names_jq() {
    let p = project();
    let cmd = "python3 x.py .claude/settings.json";
    assert_eq!(hook("shell", p.path(), cmd), Got::Deny);
    let reason = deny_reason("shell", p.path(), cmd);
    assert!(reason.contains("jq") && reason.contains("cat"), "{reason}");
}

/// A system temp directory that is the root, the working directory or one
/// above it opens no redirect.
#[test]
fn it_reviewer_refuses_a_temp_dir_that_opens_every_path() {
    let p = project();
    let parent = p.path().parent().unwrap();
    for tmpdir in [Path::new("/"), p.path(), parent] {
        for cmd in ["ferrule board list > out.txt", "ferrule board list > /x"] {
            assert!(
                reviewer_denies_with_tmp(p.path(), tmpdir, cmd),
                "TMPDIR={} {cmd}",
                tmpdir.display()
            );
        }
    }
}

/// SG-R-025, SG-E-009 — a graphql query passes each guard and a mutation
/// stays refused.
#[test]
fn it_graphql_reads_pass_and_mutations_stay_refused() {
    let p = project();
    both(
        p.path(),
        &[
            (
                "gh api graphql -f query='query { viewer { login } }'",
                "allow",
            ),
            ("gh api graphql -f query='{ viewer { login } }'", "allow"),
            ("gh api graphql -f query='mutation { a }'", "deny"),
            (
                "gh api graphql -f query='query { a } mutation { b }'",
                "deny",
            ),
            ("gh api graphql --input q.json", "deny"),
            ("gh api graphql -f query=@q.graphql", "deny"),
            ("gh api graphql -f query=\"$Q\"", "deny"),
            ("gh api -X POST repos/o/r/issues", "deny"),
        ],
    );
}

/// SG-R-026, SG-E-022 — `--help` opens a `gh` command ferrule does not
/// replace and no other.
#[test]
fn it_gh_help_opens_only_unreplaced_commands() {
    let p = project();
    both(
        p.path(),
        &[
            ("gh run list --help", "allow"),
            ("gh alias import --help", "allow"),
            ("gh issue create --help", "deny"),
            ("gh issue create --title --help", "deny"),
            ("gh pr view --help", "deny"),
        ],
    );
}

/// GA-R-247 — a Write or Edit call passes only in a scratch checkout and on a
/// run's diagnosis.md and question.md.
#[test]
fn it_prober_guard_allows_only_scratch_and_its_run_files() {
    let p = tempfile::tempdir().unwrap();
    let at = |rel: &str| Some(format!("{}/{rel}", p.path().display()));
    let decide = |tool: &str, path: &Option<String>| {
        let input = path
            .as_ref()
            .map_or_else(|| json!({}), |f| json!({"file_path": f}));
        let payload = json!({"tool_name": tool, "tool_input": input, "cwd": p.path()});
        let out = run_hook("prober", p.path(), payload.to_string().as_bytes());
        assert_eq!(out.status.code(), Some(0), "{tool} {path:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    for tool in ["Write", "Edit"] {
        for path in [
            at(".ferrule/scratch/demo/src/x.rs"),
            at(".ferrule/runs/demo/diagnosis.md"),
            at(".ferrule/runs/demo/question.md"),
        ] {
            assert_eq!(decide(tool, &path), "", "{tool} {path:?}");
        }
        for path in [
            at("src/lib.rs"),
            at(".ferrule/runs/demo/plan.md"),
            at(".ferrule/scratch/demo/../../../src/x.rs"),
            Some(".ferrule/scratch/demo/x.rs".to_owned()),
            None,
        ] {
            let got = decide(tool, &path);
            assert!(
                got.contains(r#""permissionDecision":"deny""#),
                "{tool} {path:?}: {got}"
            );
        }
    }
}

/// GA-E-063 — the limit does not cover shell commands.
#[test]
fn it_prober_guard_passes_shell_commands() {
    let p = tempfile::tempdir().unwrap();
    assert_eq!(hook("prober", p.path(), "echo x > src/lib.rs"), Got::Allow);
}
