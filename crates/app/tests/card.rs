mod golden;

use std::path::Path;

use golden::{Run, check, fixtures, seed_card, seed_log, seed_marker, seed_set};

const NOW: &str = "2026-10-05T09:00";

/// A project whose state database holds the fixture board.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let board = fixtures().join("board");
    let got = ferrule(dir.path(), &["board", "import", board.to_str().unwrap()]).text();
    assert_eq!(got, "import=ok cards=13\nexit=0");
    dir
}

fn ferrule(project: &Path, args: &[&str]) -> Run {
    Run::new(args)
        .env("CLAUDE_PROJECT_DIR", project)
        .env("FERRULE_NOW", NOW)
        .cwd(project)
}

/// `board log`, then the card's last log line when it was accepted, as the
/// workflow's tests read it back with `tail -1`.
fn log_tail(project: &Path, card: &str, args: &[&str]) -> String {
    let mut all = vec!["board", "log", card];
    all.extend_from_slice(args);
    let out = ferrule(project, &all).text();
    if out != "exit=0" {
        return out;
    }
    let shown = ferrule(project, &["board", "show", card]).text();
    let last = shown.lines().rev().nth(1).unwrap_or_default().to_owned();
    format!("{last}\nexit=0")
}

#[test]
fn it_field_reads_frontmatter_log_and_pass_sha() {
    let p = project();
    let mut got = String::new();
    for f in [
        "branch",
        "issue",
        "split",
        "log:cov",
        "log:review",
        "pass-sha",
        "nosuch",
    ] {
        let out = ferrule(p.path(), &["board", "field", "demo", f]).output();
        got.push_str(f);
        got.push('=');
        got.push_str(&String::from_utf8_lossy(&out.stdout));
        got.push('\n');
    }
    let none = ferrule(p.path(), &["board", "field", "nosuch", "branch"]).text();
    got.push_str(&none);
    check("card-field", &got);
}

/// GA-R-121 — `board set` refuses a `lane` key, and its hint lists none.
#[test]
fn it_board_set_refuses_lane() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r"]);
    let out = ferrule(p, &["board", "set", "r", "lane=fast"]).text();
    assert!(
        out.starts_with("card-set=reject reason=key key=lane hint=a run card takes only kind,"),
        "{out}"
    );
    assert!(out.ends_with("\nexit=2"), "{out}");
    let hint = out.split(" hint=").nth(1).unwrap();
    assert!(!hint.contains("lane"), "{hint}");
}

/// GA-E-021 — a `lane` value on a saved card is ignored on import.
#[test]
fn it_saved_lane_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let board = fixtures().join("board");
    let saved = std::fs::read_to_string(board.join("inprogress/demo.md")).unwrap();
    assert!(saved.contains("lane: full"), "fixture carries the lane");
    let got = ferrule(p, &["board", "import", board.to_str().unwrap()]).text();
    assert_eq!(got, "import=ok cards=13\nexit=0");
    assert_eq!(
        ferrule(p, &["board", "field", "demo", "lane"]).text(),
        "exit=0"
    );
}

/// SP-R-002 — `board log spec-delta` takes a three-letter prefix.
#[test]
fn it_log_takes_ids_with_long_prefixes() {
    let p = project();
    let got = log_tail(
        p.path(),
        "demo.s1",
        &[
            "spec-delta",
            "OPS-R-002",
            "changed",
            "origin=impl",
            "--",
            "text",
        ],
    );
    assert!(got.ends_with("exit=0"), "{got}");
    assert!(got.contains("OPS-R-002"), "{got}");
}

#[test]
fn it_log_appends_validated_lines() {
    let p = project();
    let p = p.path();
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "card-log-ok",
            "demo.s1",
            &[
                "spec-delta",
                "MB-R-161",
                "changed",
                "origin=user",
                "quote=keep retrying",
                "--",
                "retry",
                "forever",
            ],
        ),
        (
            "card-log-parent",
            "demo",
            &[
                "overturned",
                "scope=branch",
                "count=1",
                "--",
                "wrong",
                "finding",
            ],
        ),
        (
            "card-log-minor-moved",
            "demo.s1",
            &["minor-moved=wording -> s3", "--", "the", "template"],
        ),
        (
            "card-log-files-add",
            "demo.s1",
            &[
                "files+=CONTRIBUTING.md, a.md",
                "user=approved",
                "reason=review",
            ],
        ),
        (
            "card-log-note",
            "demo.s1",
            &["note", "--", "renamed", "\"attr-a\"", "to", "attr-b"],
        ),
        (
            "card-log-note-parent",
            "demo",
            &["note", "--", "plan", "amended", "after", "review"],
        ),
    ];
    for (name, card, args) in cases {
        check(name, &log_tail(p, card, args));
    }
    let x135 = "x".repeat(135);
    check(
        "card-log-accept-160",
        &log_tail(p, "demo.s1", &["stopped", "--", &x135]),
    );
}

/// BO-R-008 — every reject reason leaves the stage card's log unchanged.
#[test]
fn it_log_rejects_and_leaves_the_card_unchanged() {
    let p = project();
    let p = p.path();
    let before = ferrule(p, &["board", "show", "demo.s1"]).text();
    let x160 = "x".repeat(160);
    let cases: &[(&str, &[&str])] = &[
        ("card-log-reject-event", &["demo.s1", "frobnicate"]),
        ("card-log-reject-key", &["demo.s1", "green", "foo=1"]),
        (
            "card-log-reject-scope",
            &["demo.s1", "stop", "kind=question"],
        ),
        ("card-log-reject-value", &["demo.s1", "checks=maybe"]),
        (
            "card-log-reject-length",
            &["demo.s1", "stopped", "--", &x160],
        ),
        (
            "card-log-reject-owner",
            &["demo", "gauntlet=pass", "sha=abc1234"],
        ),
        ("card-log-reject-event-quote", &["demo.s1", "feedback=a\"b"]),
        ("card-log-no-card", &["nosuch.s9", "green"]),
        ("card-log-note-empty", &["demo.s1", "note"]),
        (
            "card-log-reject-note-typed",
            &[
                "demo",
                "note",
                "--",
                "plan-review",
                "findings",
                "count=3",
                "round=1",
            ],
        ),
        (
            "card-log-reject-note-review",
            &["demo", "note", "--", "branch-review", "findings", "count=2"],
        ),
        ("card-log-read-no-text", &["demo.s1", "read", "path=f1.rs"]),
    ];
    for (name, args) in cases {
        let mut all = vec!["board", "log"];
        all.extend_from_slice(args);
        ferrule(p, &all).golden(name);
    }
    assert_eq!(ferrule(p, &["board", "show", "demo.s1"]).text(), before);
    let waived = ferrule(p, &["board", "log", "demo", "ci-waived"]).output();
    assert_eq!(waived.status.code(), Some(2));
}

/// BO-R-008 — a rejected log call leaves the card's log unchanged, for each reason.
#[test]
fn it_log_reject_leaves_the_log_unchanged() {
    let p = project();
    let p = p.path();
    let show = |card: &str| ferrule(p, &["board", "show", card]).text();
    let (parent, stage) = (show("demo"), show("demo.s1"));
    let got = ferrule(p, &["board", "log", "demo.s1", "checks=maybe", "--", "x"]).text();
    assert!(
        got.starts_with("card-log=reject reason=value event=checks "),
        "{got}"
    );
    assert!(got.ends_with("exit=2"), "{got}");
    let cases: &[(&str, &[&str])] = &[
        ("owner", &["demo", "gauntlet=pass", "sha=abc1234"]),
        (
            "typed",
            &[
                "demo",
                "note",
                "--",
                "plan-review",
                "findings",
                "count=3",
                "round=1",
            ],
        ),
        ("scope", &["demo", "checks=pass", "--", "x"]),
    ];
    for (reason, args) in cases {
        let mut all = vec!["board", "log"];
        all.extend_from_slice(args);
        let got = ferrule(p, &all).text();
        assert!(
            got.starts_with(&format!("card-log=reject reason={reason} ")),
            "{got}"
        );
        assert!(got.ends_with("exit=2"), "{got}");
    }
    assert_eq!(show("demo"), parent);
    assert_eq!(show("demo.s1"), stage);
    for k in 1..=3 {
        let path = format!("path=f{k}.rs");
        let got = ferrule(
            p,
            &[
                "board", "log", "demo.s2", "read", &path, "--", "the", "plan",
            ],
        )
        .text();
        assert_eq!(got, "exit=0");
    }
    let budget = show("demo.s2");
    let got = ferrule(
        p,
        &[
            "board",
            "log",
            "demo.s2",
            "read",
            "path=f4.rs",
            "--",
            "still",
            "thin",
        ],
    )
    .text();
    assert!(got.starts_with("card-log=reject reason=budget "), "{got}");
    assert!(got.ends_with("exit=2"), "{got}");
    assert_eq!(show("demo.s2"), budget);
}

/// BO-R-008 — a retry after a reject appends exactly one line.
#[test]
fn it_log_retry_after_reject_appends_one_line() {
    let p = project();
    let p = p.path();
    let log = || ferrule(p, &["board", "show", "demo.s1", "--log"]).text();
    let before = log();
    let rejected = ferrule(p, &["board", "log", "demo.s1", "checks=maybe", "--", "x"]).text();
    assert!(rejected.ends_with("exit=2"), "{rejected}");
    let ok = ferrule(p, &["board", "log", "demo.s1", "checks=fail", "--", "x"]).text();
    assert_eq!(ok, "exit=0");
    let after = log();
    let old: Vec<&str> = before.lines().filter(|l| *l != "exit=0").collect();
    let new: Vec<&str> = after.lines().filter(|l| *l != "exit=0").collect();
    assert_eq!(new.len(), old.len() + 1, "{after}");
    assert_eq!(new[..old.len()], old[..]);
    assert_eq!(new[old.len()], "2026-10-05T09:00 checks=fail x");
}

/// BO-R-009 — words starting with `--` after the first `--` stay in the text.
#[test]
fn it_log_text_keeps_dash_dash_words() {
    let p = project();
    let p = p.path();
    let got = log_tail(
        p,
        "demo.s1",
        &[
            "checks=fail",
            "--",
            "it_x:",
            "cargo",
            "fmt",
            "--check",
            "expected",
            "allow,",
            "got",
            "Deny",
        ],
    );
    assert_eq!(
        got,
        "2026-10-05T09:00 checks=fail it_x: cargo fmt --check expected allow, got Deny\nexit=0"
    );
    let got = log_tail(
        p,
        "demo.s2",
        &["read", "path=f.rs", "--", "a", "--b", "--", "c"],
    );
    assert_eq!(got, "2026-10-05T09:00 read path=f.rs a --b -- c\nexit=0");
    let got = log_tail(p, "demo.s1", &["note", "--", "--flag", "first"]);
    assert!(got.ends_with("note --flag first\nexit=0"), "{got}");
}

#[test]
fn it_log_read_budget_and_commit_state() {
    let p = project();
    let p = p.path();
    for k in 1..=3 {
        let path = format!("path=f{k}.rs");
        let got = ferrule(
            p,
            &[
                "board", "log", "demo.s2", "read", &path, "--", "the", "plan",
            ],
        )
        .text();
        assert_eq!(got, "exit=0");
    }
    ferrule(
        p,
        &[
            "board",
            "log",
            "demo.s2",
            "read",
            "path=f4.rs",
            "--",
            "still",
            "thin",
        ],
    )
    .golden("card-log-read-budget");
    new(p, &["demo.s3", "--state", "inprogress"]);
    ferrule(p, &["board", "log", "demo.s3", "commit=abc1234"])
        .golden("card-log-reject-commit-owner");
    ferrule(p, &["board", "log", "demo.s1", "test-red", "test=t"])
        .golden("card-log-reject-test-red-owner");
    let shown = ferrule(p, &["board", "show", "demo.s3"]).text();
    assert!(!shown.contains("commit="));
}

fn new(p: &Path, args: &[&str]) {
    let mut all = vec!["board", "new"];
    all.extend_from_slice(args);
    assert_eq!(ferrule(p, &all).text(), "exit=0", "{args:?}");
}

#[test]
fn it_move_follows_the_board_rules() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    seed_card(
        p,
        "ss",
        "inprogress",
        &["branch=feat/ss", "gate2=2026-10-03"],
    );
    new(p, &["ss.s0", "title=Spec", "blocked-by=[]"]);
    new(p, &["ss.s1", "title=One", "blocked-by=[ss.s0]"]);
    new(p, &["ss.s2", "title=Two", "blocked-by=[s1]"]);
    let mv = |card: &str, to: &str| ferrule(p, &["board", "move", card, to]).text();
    let refused = |from: &str, to: &str, reason: &str| {
        let hint = match reason {
            "transition" => "TRANSITION",
            "blocked-by" => "move the cards in its blocked-by to done first",
            "commit" => "commit the stage with `ferrule stage commit <card> -m <msg>` first",
            "unverified" => {
                "run `ferrule pr push <slug>`, which logs the pushed= that covers the commit sha"
            }
            _ => "approve gate 2 first: `ferrule gate approve <slug> gate2`",
        };
        format!("card-move=refused reason={reason} from={from} to={to} hint={hint}\nexit=2")
    };
    let moves = |line: String, hint: &str| line.replace("TRANSITION", hint);

    assert_eq!(
        mv("ss.s1", "inprogress"),
        refused("open", "inprogress", "blocked-by")
    );
    assert_eq!(mv("ss.s0", "inprogress"), "exit=0");
    assert_eq!(mv("ss.s0", "inreview"), "exit=0");
    let shown = ferrule(p, &["board", "show", "ss.s0"]).text();
    assert!(shown.ends_with("2026-10-05T09:00 moved=inreview\nexit=0"));
    assert_eq!(mv("ss.s0", "done"), refused("inreview", "done", "commit"));
    seed_log(p, NOW, "ss.s0", &["commit=abc12"]);
    assert_eq!(
        mv("ss.s0", "done"),
        refused("inreview", "done", "unverified").replace(" hint=", " commit=abc12 hint=")
    );
    seed_log(p, NOW, "ss.s0", &["commit=abc1234"]);
    assert_eq!(
        mv("ss.s0", "done"),
        refused("inreview", "done", "unverified").replace(" hint=", " commit=abc1234 hint=")
    );
    seed_log(p, NOW, "ss", &["gauntlet=pass", "sha=abc1234def"]);
    assert_eq!(mv("ss.s0", "done"), "exit=0");
    assert_eq!(mv("ss.s0", "done"), "exit=0", "same state is a no-op");
    assert_eq!(mv("ss.s1", "inprogress"), "exit=0");
    assert_eq!(
        mv("ss.s2", "done"),
        moves(
            refused("open", "done", "transition"),
            "from open a stage card can move only to inprogress"
        )
    );
    assert_eq!(
        mv("ss", "done"),
        moves(
            refused("inprogress", "done", "transition"),
            "from inprogress a run card can move only to inreview"
        )
    );

    new(p, &["tt"]);
    assert_eq!(
        mv("tt", "inprogress"),
        refused("open", "inprogress", "gate2")
    );
    assert_eq!(
        mv("tt", "inreview"),
        moves(
            refused("open", "inreview", "transition"),
            "from open a run card can move only to inprogress (after gate2), or inreview for an epic"
        )
    );
    new(p, &["ep", "kind=epic"]);
    assert_eq!(mv("ep", "inreview"), "exit=0");
    ferrule(p, &["board", "move", "nosuch.s1", "done"]).golden("card-move-no-card");
}

/// BO-R-031 — a key the card's kind does not take answers `reason=key`.
#[test]
fn it_new_and_set_validate_fields() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r", "split=[5]"]);
    let run = |args: &[&str]| ferrule(p, args).text();
    assert_eq!(
        run(&["board", "new", "r"]),
        "card-new=refused reason=exists hint=pick another id, or change the card with `ferrule board set`\nexit=1"
    );
    assert_eq!(
        run(&["board", "new", "r.s1", "split=[5]"]),
        "card-new=reject reason=key key=split hint=a stage card takes only title, blocked-by, files, branch, stop, tier\nexit=2"
    );
    assert_eq!(
        run(&["board", "set", "r", "split=[6]", "gate2=2026-10-03"]),
        "card-set=reject reason=owned key=gate2 hint=only ferrule sets gate2, with `ferrule gate approve <slug> gate2`\nexit=2"
    );
    assert_eq!(
        run(&["board", "new", "q", "worktree=/elsewhere"]),
        "card-new=reject reason=owned key=worktree hint=only ferrule sets worktree, with `ferrule gate approve <slug> gate2`\nexit=2"
    );
    assert_eq!(
        run(&["board", "new", "r.s9", "--state", "done"]),
        "card-new=reject reason=state state=done hint=create the stage open; `ferrule board move` takes it to done once its commit is verified\nexit=2"
    );
    assert_eq!(run(&["board", "field", "r", "split"]), "[5]\nexit=0");
    seed_set(p, "r", &["gate2=2026-10-03", "pr=7"]);
    assert_eq!(
        run(&["board", "set", "r", "split=[5]", "color=red"]),
        "card-set=reject reason=key key=color hint=a run card takes only kind, epic, slices, issue, pr, branch, plan-stop, gate1, skipped, arch, no-arch, gate2, gate4, split, artifacts, worktree, named-issue, milestone, slice, live-repo, diagnosis, steps\nexit=2"
    );
    assert_eq!(run(&["board", "field", "r", "issue"]), "exit=0");
    assert_eq!(run(&["board", "set", "r", "split="]), "exit=0");
    assert_eq!(run(&["board", "field", "r", "gate2"]), "2026-10-03\nexit=0");
    assert_eq!(run(&["board", "field", "r", "split"]), "exit=0");
    assert_eq!(run(&["board", "field", "r", "state"]), "open\nexit=0");
    assert_eq!(
        run(&["board", "set", "x", "split=[5]"]),
        "card-set=refused reason=card hint=check the slug with `ferrule board list`\nexit=1"
    );
    assert_eq!(
        run(&["board", "show", "r"]),
        "---\nid: r\nstate: open\ngate2: 2026-10-03\npr: 7\n---\nexit=0"
    );
    assert_eq!(run(&["board", "set", "r", "pr="]), "exit=0");
    assert_eq!(run(&["board", "field", "r", "pr"]), "exit=0");
}

#[test]
fn it_import_is_all_or_nothing() {
    let p = project();
    let board = fixtures().join("board");
    let again = ferrule(p.path(), &["board", "import", board.to_str().unwrap()]).text();
    assert!(
        again.starts_with("import=refused reason=invalid detail=\"card "),
        "{again}"
    );

    let bad = tempfile::tempdir().unwrap();
    std::fs::create_dir(bad.path().join("open")).unwrap();
    std::fs::write(bad.path().join("open/a.md"), "---\nid: a\n---\n").unwrap();
    std::fs::write(
        bad.path().join("open/b.md"),
        "---\nid: b\ncolor: red\n---\n",
    )
    .unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let got = ferrule(
        fresh.path(),
        &["board", "import", bad.path().to_str().unwrap()],
    )
    .text();
    assert!(got.contains("unknown frontmatter key color"), "{got}");
    assert_eq!(ferrule(fresh.path(), &["board", "list"]).text(), "exit=0");

    let p = project();
    let out = tempfile::tempdir().unwrap();
    let show = ferrule(p.path(), &["board", "show", "demo.s2"]).text();
    let show = show.trim_end_matches("exit=0");
    std::fs::create_dir(out.path().join("open")).unwrap();
    std::fs::write(out.path().join("open/demo.s2.md"), show).unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let got = ferrule(
        fresh.path(),
        &["board", "import", out.path().to_str().unwrap()],
    )
    .text();
    assert_eq!(got, "import=ok cards=1\nexit=0");
    std::fs::write(
        out.path().join("open/demo.s2.md"),
        show.replace("state: open", "state: done"),
    )
    .unwrap();
    let got = ferrule(
        tempfile::tempdir().unwrap().path(),
        &["board", "import", out.path().to_str().unwrap()],
    )
    .text();
    assert!(got.contains("differs from the open directory"), "{got}");
}

/// GA-E-022, GA-R-143 — a `gate3` date on a saved run card is skipped by import, and
/// `gate approve` has no gate3.
#[test]
fn it_saved_gate3_date_ignored() {
    let board = tempfile::tempdir().unwrap();
    std::fs::create_dir(board.path().join("inprogress")).unwrap();
    std::fs::write(
        board.path().join("inprogress/old.md"),
        "---\nid: old\nbranch: feat/old\ngate2: 2026-10-02\ngate3: 2026-10-03\n---\n",
    )
    .unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let got = ferrule(
        fresh.path(),
        &["board", "import", board.path().to_str().unwrap()],
    )
    .text();
    assert_eq!(got, "import=ok cards=1\nexit=0");
    assert_eq!(
        ferrule(fresh.path(), &["board", "field", "old", "gate3"]).text(),
        "exit=0"
    );
    assert_eq!(
        ferrule(fresh.path(), &["gate", "approve", "old", "gate3"]).text(),
        "exit=2"
    );
}

/// GA-E-024 — saved `approved=delta` and `stop gate=delta` lines import and
/// read.
#[test]
fn it_saved_delta_lines_read() {
    let board = tempfile::tempdir().unwrap();
    std::fs::create_dir(board.path().join("inprogress")).unwrap();
    std::fs::write(
        board.path().join("inprogress/old.md"),
        "---\nid: old\nbranch: feat/old\n---\n2026-10-03T10:00 approved=delta\n2026-10-03T10:01 stop kind=approval gate=delta\n",
    )
    .unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let got = ferrule(
        fresh.path(),
        &["board", "import", board.path().to_str().unwrap()],
    )
    .text();
    assert_eq!(got, "import=ok cards=1\nexit=0");
    let shown = ferrule(fresh.path(), &["board", "show", "old"]).text();
    assert!(shown.ends_with("exit=0"), "{shown}");
    assert!(shown.contains("approved=delta"), "{shown}");
    assert!(shown.contains("stop kind=approval gate=delta"), "{shown}");
}

#[test]
fn it_board_lists_every_card_in_run_order() {
    let p = project();
    let got = ferrule(p.path(), &["board", "list"]).text();
    let first: Vec<&str> = got.lines().take(4).collect();
    assert_eq!(
        first,
        [
            "inprogress demo",
            "done       demo.s0  Land spec",
            "inreview   demo.s1  Add backoff",
            "open       demo.s2  Show status",
        ]
    );
}

#[test]
fn it_board_list_filters_by_state_and_run() {
    let p = project();
    let got = ferrule(
        p.path(),
        &["board", "list", "--run", "demo", "--state", "open"],
    )
    .text();
    assert_eq!(got, "open       demo.s2  Show status\nexit=0");
    let ids: Vec<String> = ferrule(p.path(), &["board", "list", "--run", "demo"])
        .text()
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1).map(str::to_owned))
        .collect();
    assert!(
        ids.iter().all(|id| id == "demo" || id.starts_with("demo.")),
        "{ids:?}"
    );
    assert!(ids.len() >= 4, "{ids:?}");

    let dotted = tempfile::tempdir().unwrap();
    let d = dotted.path();
    for id in ["my", "my.slug", "my.slug.s1", "my.s1"] {
        new(d, &[id]);
    }
    let list = ferrule(d, &["board", "list", "--run", "my"]).text();
    assert_eq!(list.lines().count(), 3, "{list}");
    assert!(!list.contains("my.slug"), "{list}");
    let list = ferrule(d, &["board", "list", "--run", "my.slug"]).text();
    assert_eq!(list.lines().count(), 3, "{list}");
}

#[test]
fn it_board_show_filters_fields_and_log() {
    let p = project();
    let show = |args: &[&str]| {
        let mut all = vec!["board", "show", "demo"];
        all.extend(args);
        ferrule(p.path(), &all).text()
    };
    let fields = show(&["--fields"]);
    assert!(fields.starts_with("---\nid: demo\n"), "{fields}");
    assert!(fields.ends_with("---\nexit=0"), "{fields}");
    assert_eq!(
        show(&["--log", "--event", "gauntlet"]),
        "2026-10-03T10:00 gauntlet=pass cov=80.1% sha=aaa1111\n2026-10-03T11:00 gauntlet=pass cov=81.2% sha=bbb2222\nexit=0"
    );
    assert_eq!(
        show(&["--log", "--event", "gauntlet", "--last", "1"]),
        "2026-10-03T11:00 gauntlet=pass cov=81.2% sha=bbb2222\nexit=0"
    );
    let with_fields = show(&["--last", "1"]);
    assert!(with_fields.starts_with("---\nid: demo\n"), "{with_fields}");
    assert_eq!(
        with_fields
            .lines()
            .filter(|l| l.starts_with("2026-"))
            .count(),
        1
    );
}

#[test]
fn it_board_vocab_filters_by_event_and_kind() {
    let p = project();
    let one = ferrule(p.path(), &["board", "vocab", "--event", "test-red"]).text();
    assert_eq!(one.lines().count(), 3, "{one}");
    assert!(
        one.lines().nth(1).unwrap().starts_with("stage   test-red"),
        "{one}"
    );
    let stage = ferrule(p.path(), &["board", "vocab", "--kind", "stage"]).text();
    assert!(
        !stage.lines().skip(1).any(|l| l.starts_with("run")),
        "{stage}"
    );
    assert!(stage.lines().any(|l| l.starts_with("both")), "{stage}");
    assert_eq!(
        ferrule(
            p.path(),
            &["board", "vocab", "--event", "ci-waived", "--kind", "stage"]
        )
        .text(),
        "vocab=none hint=no such event for this card kind; ferrule board vocab lists them all\nexit=1"
    );
}

#[test]
fn it_worktree_reaches_the_main_checkouts_board() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt = dir.path().join("wt");
    git(&[
        "worktree",
        "add",
        "-q",
        wt.to_str().unwrap(),
        "-b",
        "feat/x",
    ]);
    new(&repo, &["x", "--state", "inprogress"]);
    let got = Run::new(["board", "log", "x", "note", "--", "from", "the", "worktree"])
        .env("FERRULE_NOW", NOW)
        .cwd(&wt)
        .text();
    assert_eq!(got, "exit=0");
    let shown = ferrule(&repo, &["board", "show", "x"]).text();
    assert!(shown.contains("note from the worktree"), "{shown}");
}

fn log_at(p: &Path, at: &str, args: &[&str]) {
    seed_log(p, at, args[0], &args[1..]);
}

fn metrics(p: &Path, slug: &str) -> String {
    Run::new(["run", "metrics", slug])
        .env("CLAUDE_PROJECT_DIR", p)
        .env("FERRULE_NOW", "2026-10-04T12:00")
        .cwd(p)
        .text()
}

#[test]
fn it_metrics_count_the_runs_events_and_need_green_ci() {
    let dir = project();
    let p = dir.path();
    log_at(p, "2026-10-03T08:50", &["demo", "stop", "kind=approval"]);
    log_at(p, "2026-10-03T09:30", &["demo", "stop", "kind=question"]);
    log_at(p, "2026-10-03T10:40", &["demo", "replan", "from=s2"]);
    log_at(p, "2026-10-03T10:50", &["demo", "stop", "kind=approval"]);
    log_at(
        p,
        "2026-10-03T10:05",
        &["demo.s1", "test-red", "MB-R-161", "--", "it_backoff_caps"],
    );
    log_at(
        p,
        "2026-10-03T11:05",
        &[
            "demo",
            "overturned",
            "scope=stage",
            "count=2",
            "--",
            "restates",
        ],
    );
    log_at(
        p,
        "2026-10-03T11:06",
        &[
            "demo",
            "overturned",
            "scope=branch",
            "count=1",
            "--",
            "stale",
        ],
    );
    log_at(
        p,
        "2026-10-03T11:07",
        &[
            "demo.s1",
            "read",
            "path=ferrowl-modbus/src/client_core.rs",
            "--",
            "no",
            "signature",
        ],
    );
    log_at(p, "2026-10-04T11:50", &["demo", "ci=0"]);
    check("metrics", &metrics(p, "demo"));
    let all = || ferrule(p, &["run", "metrics"]).text();
    let first = all();
    assert_eq!(first.lines().count(), 2, "{first}");

    log_at(p, "2026-10-04T11:55", &["demo", "ci=1"]);
    let red = metrics(p, "demo");
    assert!(
        red.starts_with("metrics=refused reason=ci-red hint=") && red.ends_with("\nexit=1"),
        "{red}"
    );
    assert_eq!(all(), first, "a refused run records nothing");
    log_at(
        p,
        "2026-10-04T11:58",
        &["demo", "ci-waived", "--", "fails", "on", "main"],
    );
    assert!(metrics(p, "demo").ends_with(" ci=waived\nexit=0"));
    assert_eq!(all().lines().count(), 2, "a rerun replaces its line");
    assert!(metrics(p, "lb").ends_with(" ci=-\nexit=0"));
    assert!(metrics(p, "lb").contains(" kind=epic "));
    let none = metrics(p, "mrc");
    assert!(
        none.starts_with("metrics=refused reason=no-ci hint=") && none.ends_with("\nexit=1"),
        "{none}"
    );
    check("metrics-no-card", &metrics(p, "nosuch"));
}

/// A run `mt` with a run card and one stage card, for the metrics tests.
fn metrics_run(kind: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    seed_card(dir.path(), "mt", "inprogress", kind);
    seed_card(dir.path(), "mt.s1", "done", &[]);
    dir
}

/// RU-R-074 — the metrics line counts the plan reviews and the stage,
/// batch and branch reviews.
#[test]
fn it_metrics_count_review_passes() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    for (at, line) in [
        ("2026-10-03T08:00", "plan-review=findings count=1 round=1"),
        ("2026-10-03T08:05", "plan-review=clean round=2"),
        ("2026-10-03T09:00", "review=1-open scope=stage round=1"),
        ("2026-10-03T09:10", "review=clean scope=stage"),
        ("2026-10-03T09:20", "review=clean scope=batch"),
        ("2026-10-03T10:00", "review=1-open scope=branch"),
        ("2026-10-03T10:10", "review=1-resolved"),
        ("2026-10-03T10:20", "ci=0"),
    ] {
        let mut words = vec!["mt"];
        words.extend(line.split(' '));
        log_at(p, at, &words);
    }
    let out = metrics(p, "mt");
    assert!(
        out.contains(" reviews=plan:2,stage:2,batch:1,branch:2 "),
        "{out}"
    );
}

/// RU-R-075 — the metrics line holds the whole minutes each phase took,
/// `-` for one the run did not have.
#[test]
fn it_metrics_time_per_phase() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(p, "2026-10-03T08:00", &["mt", "spawn", "agent=architect"]);
    log_at(p, "2026-10-03T08:10", &["mt", "approved=arch"]);
    log_at(p, "2026-10-03T08:30", &["mt", "approved=gate2"]);
    log_at(p, "2026-10-03T09:30", &["mt.s1", "commit=abc1234"]);
    log_at(p, "2026-10-03T10:00", &["mt", "review=clean"]);
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" time=brief:0,arch:10,plan:20,stages:60,branch:30,pr:5 "),
        "{out}"
    );

    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(p, "2026-10-03T08:00", &["mt", "spawn", "agent=planner"]);
    log_at(p, "2026-10-03T08:30", &["mt", "approved=gate2"]);
    log_at(p, "2026-10-03T09:30", &["mt.s1", "commit=abc1234"]);
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" time=brief:0,arch:-,plan:30,stages:60,branch:-,pr:35 "),
        "{out}"
    );
}

/// RU-R-076 — the metrics line records the run's kind in place of `lane=`.
#[test]
fn it_metrics_kind() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" kind=plain ") && !out.contains("lane="),
        "{out}"
    );

    let dir = metrics_run(&["kind=request"]);
    let p = dir.path();
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" kind=request ") && !out.contains("lane="),
        "{out}"
    );
}

/// RU-R-078 — an epic's metrics line records `ci=-`, with or without a `ci=` line.
#[test]
fn it_metrics_of_an_epic_record_no_ci() {
    let dir = metrics_run(&["kind=epic"]);
    let p = dir.path();
    assert!(metrics(p, "mt").ends_with(" ci=-\nexit=0"));
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    assert!(metrics(p, "mt").ends_with(" ci=-\nexit=0"));
}

/// RU-R-077 — the metrics line sums the `design-check` lines per check as
/// checks/findings/changed/fixed.
#[test]
fn it_metrics_sum_design_checks_per_check() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(
        p,
        "2026-10-03T10:01",
        &[
            "mt",
            "design-check",
            "scope=comprehension",
            "findings=2",
            "changed=1",
        ],
    );
    log_at(
        p,
        "2026-10-03T10:02",
        &[
            "mt",
            "design-check",
            "scope=comprehension",
            "findings=3",
            "changed=0",
        ],
    );
    log_at(
        p,
        "2026-10-03T10:03",
        &[
            "mt",
            "design-check",
            "scope=zoom-out",
            "findings=1",
            "changed=1",
        ],
    );
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" reads=0 comprehension=2/5/1/0 zoom-out=1/1/1/0 "),
        "{out}"
    );
}

/// RU-R-077 — a stop event and a round event both count as checks, and fixed
/// is summed.
#[test]
fn it_metrics_sum_fixed_per_check() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(
        p,
        "2026-10-03T10:01",
        &[
            "mt",
            "design-check",
            "scope=comprehension",
            "findings=2",
            "fixed=1",
            "round=1",
        ],
    );
    log_at(
        p,
        "2026-10-03T10:02",
        &[
            "mt",
            "design-check",
            "scope=comprehension",
            "findings=1",
            "changed=1",
        ],
    );
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" comprehension=2/3/1/1 zoom-out=0/0/0/0 "),
        "{out}"
    );
}

/// RU-E-040 — a run without `design-check` lines reports zeros for both checks.
#[test]
fn it_metrics_without_design_checks_report_zeros() {
    let dir = metrics_run(&[]);
    let p = dir.path();
    log_at(p, "2026-10-03T10:05", &["mt", "ci=0"]);
    let out = metrics(p, "mt");
    assert!(
        out.contains(" comprehension=0/0/0/0 zoom-out=0/0/0/0 "),
        "{out}"
    );
}

#[test]
fn it_metrics_take_a_waiver_without_ci() {
    let dir = project();
    let p = dir.path();
    let refused = metrics(p, "mrc");
    assert!(
        refused.contains("ferrule board log mrc ci-waived -- <why>"),
        "{refused}"
    );
    log_at(
        p,
        "2026-10-04T11:58",
        &["mrc", "ci-waived", "--", "no", "checks"],
    );
    assert!(metrics(p, "mrc").ends_with(" ci=-\nexit=0"));
}

#[test]
fn it_metrics_last_takes_no_slug() {
    let p = project();
    assert_eq!(
        ferrule(p.path(), &["run", "metrics", "--last", "2"]).text(),
        "exit=0"
    );
    assert_eq!(
        ferrule(p.path(), &["run", "metrics", "demo", "--last", "2"]).text(),
        "exit=2"
    );
}

#[test]
fn it_log_refuses_events_only_ferrule_writes() {
    let p = project();
    assert_eq!(
        log_tail(p.path(), "demo", &["gauntlet=pass", "sha=x"]),
        "card-log=reject reason=owner event=gauntlet hint=only ferrule logs it, with `ferrule ci gauntlet <slug>`\nexit=2"
    );
    for (card, args) in [("demo", vec!["ci=0"]), ("demo.s1", vec!["commit=abc1234"])] {
        let refused = log_tail(p.path(), card, &args);
        assert!(refused.contains("reason=owner"), "{refused}");
    }
    // The events the guides have agents log stay open to them.
    for (card, args) in [
        ("demo.s1", vec!["checks=pass", "crates=a"]),
        ("demo", vec!["spec-keep=MB-R-001"]),
        ("demo", vec!["ci-waived", "--", "red on main too"]),
    ] {
        let got = log_tail(p.path(), card, &args);
        assert!(got.ends_with("exit=0"), "{args:?}: {got}");
    }
    let vocab = ferrule(p.path(), &["board", "vocab", "--event", "gauntlet"]).text();
    assert!(vocab.contains("owner"), "{vocab}");
    assert!(vocab.contains("ferrule"), "{vocab}");
}

#[test]
fn it_bad_now_is_refused() {
    let p = project();
    let got = Run::new(["board", "log", "demo", "note", "--", "x"])
        .env("CLAUDE_PROJECT_DIR", p.path())
        .env("FERRULE_NOW", "yesterday")
        .cwd(p.path())
        .text();
    assert_eq!(got, "exit=2");
    let out = Run::new(["board", "list"])
        .env("CLAUDE_PROJECT_DIR", p.path())
        .env("FERRULE_NOW", "2026-10-05")
        .cwd(p.path())
        .output();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("ferrule=refused reason=now hint=FERRULE_NOW=2026-10-05"),
        "{err}"
    );
}

#[test]
fn it_import_refuses_a_bad_stamp() {
    let dir = tempfile::tempdir().unwrap();
    let board = tempfile::tempdir().unwrap();
    std::fs::create_dir(board.path().join("open")).unwrap();
    std::fs::write(
        board.path().join("open/x.md"),
        "---\nid: x\nstate: open\n---\nyesterday note -- hi\n",
    )
    .unwrap();
    let got = ferrule(
        dir.path(),
        &["board", "import", board.path().to_str().unwrap()],
    )
    .text();
    assert!(
        got.contains("import=refused reason=")
            && got.contains("log stamp yesterday is not a stamp"),
        "{got}"
    );
    assert!(got.ends_with("exit=2"), "{got}");
}

#[cfg(unix)]
#[test]
fn it_log_takes_a_word_that_is_not_utf8_without_a_panic() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let bad = std::ffi::OsStr::from_bytes(b"x\xff");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ferrule"))
        .args([
            std::ffi::OsStr::new("board"),
            "log".as_ref(),
            "nosuch".as_ref(),
            "read".as_ref(),
            bad,
        ])
        .env("CLAUDE_PROJECT_DIR", dir.path())
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_ne!(out.status.code(), Some(101), "{out:?}");
}

/// The dump's stdout as JSON, after checking it is one line and exits 0.
fn dump(project: &Path, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["board", "dump"];
    all.extend_from_slice(args);
    let out = ferrule(project, &all).text();
    let json = out
        .strip_suffix("\nexit=0")
        .unwrap_or_else(|| panic!("{out}"));
    assert!(!json.contains('\n'), "{json}");
    serde_json::from_str(json).unwrap()
}

fn slugs(doc: &serde_json::Value) -> Vec<&str> {
    doc["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["slug"].as_str().unwrap())
        .collect()
}

/// BO-R-011, BO-R-013, BO-R-018, BO-R-026, BO-R-027 — the dump is one line with `version` 1 and an entry per run in slug order, each with its cards and events.
#[test]
fn it_board_dump_prints_every_run() {
    let p = project();
    let doc = dump(p.path(), &[]);
    assert_eq!(doc["version"], 1);
    assert_eq!(slugs(&doc), ["demo", "lb", "mrc", "mrcpr", "nospec", "sl"]);
    let demo = &doc["runs"][0];
    assert_eq!(demo["card"]["id"], "demo");
    assert_eq!(demo["card"]["state"], "inprogress");
    assert!(demo["card"].get("stage").is_none());
    assert!(demo["card"]["fields"]["branch"].is_string());
    let stages: Vec<_> = demo["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_str().unwrap(), c["stage"].as_str().unwrap()))
        .collect();
    assert_eq!(
        stages,
        [("demo.s0", "s0"), ("demo.s1", "s1"), ("demo.s2", "s2")]
    );
    let events = demo["events"].as_array().unwrap();
    assert!(!events.is_empty());
    let times: Vec<&str> = events.iter().map(|e| e["at"].as_str().unwrap()).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
    for run in doc["runs"].as_array().unwrap() {
        assert!(
            run["waiting"].is_null() && run["archived"].is_null(),
            "{run}"
        );
    }
}

/// BO-R-014, BO-R-015, BO-R-017 — a waiting approval shows its kind, gate, time and files, and an `approved=` of its gate clears it.
#[test]
fn it_board_dump_shows_a_waiting_approval() {
    let p = project();
    let at = "2026-10-05T08:30";
    let dir = p.path().join(".ferrule/runs/demo");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plan.summary.md");
    std::fs::write(&file, "- plan\n").unwrap();
    seed_marker(p.path(), std::slice::from_ref(&file), at);
    seed_log(
        p.path(),
        at,
        "demo",
        &["stop", "kind=approval", "gate=gate2"],
    );
    let doc = dump(p.path(), &["--run", "demo"]);
    let w = &doc["runs"][0]["waiting"];
    assert_eq!(w["kind"], "approval");
    assert_eq!(w["gate"], "gate2");
    assert_eq!(w["at"], at);
    let canon = file.canonicalize().unwrap();
    assert_eq!(w["files"], serde_json::json!([canon.to_str().unwrap()]));
    seed_log(p.path(), at, "demo", &["approved=gate2"]);
    let doc = dump(p.path(), &["--run", "demo"]);
    assert!(doc["runs"][0]["waiting"].is_null());
}

/// BO-R-016 — a question stop is answered by any later event on the run's cards.
#[test]
fn it_board_dump_question_stop_answered_by_a_later_event() {
    let p = project();
    let at = "2026-10-05T08:30";
    seed_log(p.path(), at, "demo", &["stop", "kind=question"]);
    let doc = dump(p.path(), &["--run", "demo"]);
    assert_eq!(doc["runs"][0]["waiting"]["kind"], "question");
    seed_log(p.path(), at, "demo.s1", &["note", "--", "carry on"]);
    let doc = dump(p.path(), &["--run", "demo"]);
    assert!(doc["runs"][0]["waiting"].is_null());
}

/// BO-R-019, BO-R-025 — `--run` keeps one slug and `--state` the runs whose card is in a state, each with all its stage cards.
#[test]
fn it_board_dump_filters_by_run_and_state() {
    let p = project();
    let doc = dump(p.path(), &["--run", "demo"]);
    assert_eq!(slugs(&doc), ["demo"]);
    assert_eq!(doc["runs"][0]["stages"].as_array().unwrap().len(), 3);
    let doc = dump(p.path(), &["--state", "inreview"]);
    assert_eq!(slugs(&doc), ["lb", "mrcpr", "nospec", "sl"]);
    let mrcpr = &doc["runs"][1];
    assert_eq!(mrcpr["stages"].as_array().unwrap().len(), 4);
    let doc = dump(p.path(), &["--state", "inreview", "--state", "open"]);
    assert_eq!(slugs(&doc), ["lb", "mrc", "mrcpr", "nospec", "sl"]);
}

/// BO-E-006 — an empty board and an unknown `--run` print the empty document and exit 0.
#[test]
fn it_board_dump_empty_cases() {
    let dir = tempfile::tempdir().unwrap();
    let want = "{\"version\":1,\"runs\":[]}\nexit=0";
    assert_eq!(ferrule(dir.path(), &["board", "dump"]).text(), want);
    let p = project();
    assert_eq!(
        ferrule(p.path(), &["board", "dump", "--run", "nosuch"]).text(),
        want
    );
}

/// BO-R-023 — the document is the same whatever `--format` says.
#[test]
fn it_board_dump_ignores_format() {
    let p = project();
    let plain = ferrule(p.path(), &["board", "dump"]).text();
    assert!(plain.starts_with("{\"version\":1"), "{plain}");
    for f in ["md", "text"] {
        let got = ferrule(p.path(), &["--format", f, "board", "dump"]).text();
        assert_eq!(got, plain, "--format {f}");
    }
}

/// BO-R-021 — a dump leaves every card as `board list` and `board show` print it.
#[test]
fn it_board_dump_leaves_the_board_unchanged() {
    let p = project();
    let snapshot = || {
        let list = ferrule(p.path(), &["board", "list"]).text();
        let mut all = list.clone();
        for id in list
            .lines()
            .filter_map(|l| l.split_whitespace().nth(1))
            .map(str::to_owned)
            .collect::<Vec<_>>()
        {
            all.push_str(&ferrule(p.path(), &["board", "show", &id]).text());
        }
        all
    };
    let before = snapshot();
    let _ = dump(p.path(), &[]);
    let _ = dump(p.path(), &["--archived", "--state", "done"]);
    assert_eq!(snapshot(), before);
}

const STAGE_HINT: &str =
    "hint=a stage card takes only title, blocked-by, files, branch, stop, tier";

/// BO-R-030, BO-R-031 — `new` and `set` refuse `worktree` on a stage card as
/// a key it does not take.
#[test]
fn it_a_stage_card_takes_no_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r"]);
    let run = |args: &[&str]| ferrule(p, args).text();

    assert_eq!(
        run(&["board", "new", "r.s1", "worktree=/x"]),
        format!("card-new=reject reason=key key=worktree {STAGE_HINT}\nexit=2")
    );
    new(p, &["r.s1"]);
    assert_eq!(
        run(&["board", "set", "r.s1", "worktree=/x"]),
        format!("card-set=reject reason=key key=worktree {STAGE_HINT}\nexit=2")
    );
    assert_eq!(run(&["board", "field", "r.s1", "worktree"]), "exit=0");
}

/// BO-R-031 — a field only ferrule sets on the other kind of card is refused
/// as a key.
#[test]
fn it_a_field_of_the_other_kind_is_refused_as_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r"]);
    new(p, &["r.s1"]);

    let set = ferrule(p, &["board", "set", "r.s1", "gate2=2026-10-03"]).text();
    assert!(
        set.starts_with("card-set=reject reason=key key=gate2"),
        "{set}"
    );
    let made = ferrule(p, &["board", "new", "q", "tier=own"]).text();
    assert!(
        made.starts_with("card-new=reject reason=key key=tier"),
        "{made}"
    );
}

/// BO-E-015 — import loads a stage card without its `worktree` field.
#[test]
fn it_import_skips_the_worktree_of_a_stage_card() {
    let board = tempfile::tempdir().unwrap();
    for state in ["inprogress", "open"] {
        std::fs::create_dir(board.path().join(state)).unwrap();
    }
    std::fs::write(
        board.path().join("inprogress/demo.md"),
        "---\nid: demo\nworktree: w\n---\n",
    )
    .unwrap();
    std::fs::write(
        board.path().join("open/demo.s1.md"),
        "---\nid: demo.s1\nparent: demo\ntitle: T\nworktree: w\n---\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let run = |args: &[&str]| ferrule(p, args).text();

    assert_eq!(
        run(&["board", "import", board.path().to_str().unwrap()]),
        "import=ok cards=2\nexit=0"
    );
    assert_eq!(run(&["board", "field", "demo", "worktree"]), "w\nexit=0");
    assert_eq!(run(&["board", "field", "demo.s1", "worktree"]), "exit=0");
    assert_eq!(run(&["board", "field", "demo.s1", "title"]), "T\nexit=0");
}

/// BO-R-030, BO-R-031, BO-E-016 — `board set` with an empty `worktree` on a
/// stage card is refused.
#[test]
fn it_board_set_cannot_clear_a_stage_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r"]);
    new(p, &["r.s1"]);

    assert_eq!(
        ferrule(p, &["board", "set", "r.s1", "worktree="]).text(),
        format!("card-set=reject reason=key key=worktree {STAGE_HINT}\nexit=2")
    );
}

/// GA-R-248 — the run card records the diagnosis.
#[test]
fn it_run_card_takes_the_diagnosis_field() {
    let p = project();
    let out = ferrule(p.path(), &["board", "set", "demo", "diagnosis=reproduced"]).text();
    assert!(out.ends_with("exit=0"), "{out}");
    assert_eq!(
        ferrule(p.path(), &["board", "field", "demo", "diagnosis"]).text(),
        "reproduced\nexit=0"
    );
}

/// BO-E-017 — import loads a run card without its `upstream` field.
#[test]
fn it_import_skips_the_upstream_of_a_run_card() {
    let board = tempfile::tempdir().unwrap();
    std::fs::create_dir(board.path().join("inprogress")).unwrap();
    std::fs::write(
        board.path().join("inprogress/demo.md"),
        "---\nid: demo\nupstream: [o/r#1]\nbranch: b\n---\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let run = |args: &[&str]| ferrule(p, args).text();

    assert_eq!(
        run(&["board", "import", board.path().to_str().unwrap()]),
        "import=ok cards=1\nexit=0"
    );
    assert_eq!(run(&["board", "field", "demo", "upstream"]), "exit=0");
    assert_eq!(run(&["board", "field", "demo", "branch"]), "b\nexit=0");
}

/// A hand-logged `follow-ups=` line is refused naming the command that logs
/// it.
#[test]
fn it_a_hand_logged_follow_ups_line_names_pr_publish() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    new(p, &["r"]);
    let out = ferrule(p, &["board", "log", "r", "follow-ups=[1]"]).text();
    assert!(out.contains("reason=owner"), "{out}");
    assert!(
        out.ends_with("`ferrule pr publish <slug>`\nexit=2"),
        "{out}"
    );
}

/// BO-R-032 — `board vocab` names the scope of a run card's events `run`.
#[test]
fn it_board_vocab_names_the_run_scope() {
    let p = project();
    let one = ferrule(p.path(), &["board", "vocab", "--event", "ci-waived"]).text();
    assert!(
        one.lines().nth(1).unwrap().starts_with("run     ci-waived"),
        "{one}"
    );
    let all = ferrule(p.path(), &["board", "vocab"]).text();
    assert!(!all.lines().any(|l| l.starts_with("parent")), "{all}");
}

/// BO-E-019 — `--kind parent` still answers, as `--kind run` does.
#[test]
fn it_board_vocab_takes_the_old_kind() {
    let p = project();
    let kind = |kind: &str| ferrule(p.path(), &["board", "vocab", "--kind", kind]).text();
    let run = kind("run");
    assert!(run.ends_with("exit=0"), "{run}");
    assert_eq!(kind("parent"), run);
}
