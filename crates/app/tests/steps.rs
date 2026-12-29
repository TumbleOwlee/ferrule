//! The step checks: an important step leaves a line, and ferrule refuses
//! the step after it while the line is missing.

mod golden;

use std::fmt::Write as _;
use std::path::Path;

use golden::{Run, seed_card, seed_log};

const NOW: &str = "2026-10-05T09:00";

fn ferrule(root: &Path, args: &[&str]) -> String {
    Run::new(args)
        .env("CLAUDE_PROJECT_DIR", root)
        .env("FERRULE_NOW", NOW)
        .cwd(root)
        .text()
}

/// A project with run `r`, started by `run init`.
fn started() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let out = ferrule(dir.path(), &["run", "init", "r"]);
    assert!(out.ends_with("exit=0"), "{out}");
    dir
}

/// The run's card, fields and log.
fn card(root: &Path) -> String {
    ferrule(root, &["board", "show", "r"])
}

/// Writes a `diagnosis.md` with one cause per result, each with a
/// prediction, and then the `extra` items.
fn diagnosis(root: &Path, results: &[&str], extra: &[&str]) {
    let mut text = String::from("# r — diagnosis\nCause: unknown\n## Causes tested\n");
    for (i, result) in results.iter().enumerate() {
        writeln!(text, "- cause {i} — predicts a failure — {result}").unwrap();
    }
    for item in extra {
        writeln!(text, "- {item}").unwrap();
    }
    text.push_str("## Regression test\nnone\n");
    std::fs::write(root.join(".ferrule/runs/r/diagnosis.md"), text).unwrap();
}

const REPRODUCE: [&str; 4] = ["board", "set", "r", "diagnosis=reproduced"];
const CAUSES: [&str; 3] = ["run", "causes", "r"];

/// GA-R-257, GA-R-261 — a bug is not set to reproduced before the run's
/// causes are logged, and the refused call changes nothing.
#[test]
fn it_reproduced_needs_the_logged_causes() {
    let dir = started();
    let root = dir.path();
    let before = card(root);

    let out = ferrule(root, &REPRODUCE);
    assert!(
        out.starts_with("card-set=refused reason=step step=causes "),
        "{out}"
    );
    assert!(out.ends_with("\nexit=1"), "{out}");
    assert_eq!(card(root), before);

    for other in ["diagnosis=not-reproduced", "diagnosis=skipped"] {
        assert_eq!(ferrule(root, &["board", "set", "r", other]), "exit=0");
    }

    diagnosis(root, &["untested"; 3], &[]);
    assert_eq!(ferrule(root, &CAUSES), "causes=done n=3\nexit=0");
    assert_eq!(ferrule(root, &REPRODUCE), "exit=0");
    assert_eq!(
        ferrule(root, &["board", "field", "r", "diagnosis"]),
        "reproduced\nexit=0"
    );
}

/// GA-R-275 — the refusal reads `reason=step`, names the step, and its
/// hint names who does it and the missing line.
#[test]
fn it_a_step_refusal_names_the_step() {
    let dir = started();
    assert_eq!(
        ferrule(dir.path(), &REPRODUCE),
        "card-set=refused reason=step step=causes hint=resume fe-prober: list the causes in diagnosis.md, then `ferrule run causes r` logs causes=<n> on the run card\nexit=1"
    );
}

/// GA-R-257 — an unreadable `ferrule.toml` leaves the step check in place,
/// with the default config.
#[test]
fn it_the_step_check_outlives_an_unreadable_config() {
    let dir = started();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".ferrule")).unwrap();
    std::fs::write(root.join(".ferrule/ferrule.toml"), "not toml [").unwrap();

    let out = ferrule(root, &REPRODUCE);
    assert!(
        out.starts_with("card-set=refused reason=step step=causes "),
        "{out}"
    );
    assert!(out.ends_with("\nexit=1"), "{out}");
    diagnosis(root, &["untested"; 3], &[]);
    assert_eq!(ferrule(root, &CAUSES), "causes=done n=3\nexit=0");
    assert_eq!(ferrule(root, &REPRODUCE), "exit=0");
}

/// GA-R-276 — 3 to 5 causes with a prediction, each untested, are logged
/// with their number.
#[test]
fn it_run_causes_logs_three_to_five_untested_causes() {
    let dir = started();
    let root = dir.path();
    let unpredicted = "one more — untested";
    for (causes, extra, n) in [(3, &[][..], 3), (5, &[][..], 5), (4, &[unpredicted][..], 4)] {
        diagnosis(root, &vec!["untested"; causes], extra);
        assert_eq!(ferrule(root, &CAUSES), format!("causes=done n={n}\nexit=0"));
        assert!(
            card(root).contains(&format!(" causes={n}\n")),
            "{}",
            card(root)
        );
    }
}

/// GA-R-277 — a missing `diagnosis.md`, a wrong number of causes with a
/// prediction or a tested cause is refused, and nothing is logged.
#[test]
fn it_run_causes_refuses_an_unfit_diagnosis() {
    let dir = started();
    let root = dir.path();
    let before = card(root);
    let refused = |reason: &str| {
        let out = ferrule(root, &CAUSES);
        let want = format!("causes=refused reason={reason} hint=");
        assert!(out.starts_with(&want), "{reason}: {out}");
        assert!(out.ends_with("\nexit=1"), "{out}");
        assert_eq!(card(root), before, "{reason}");
    };

    refused("missing");
    for count in [2, 6] {
        diagnosis(root, &vec!["untested"; count], &[]);
        refused("count");
    }
    diagnosis(root, &["untested"; 2], &["a third — untested"]);
    refused("count");
    diagnosis(root, &["untested", "confirmed", "untested"], &[]);
    refused("tested");
    diagnosis(root, &["untested"; 3], &["a fourth — confirmed"]);
    refused("tested");

    let out = ferrule(root, &["run", "causes", "nosuch"]);
    assert!(out.starts_with("causes=refused reason=card hint="), "{out}");

    diagnosis(root, &["untested"; 3], &[]);
    assert_eq!(ferrule(root, &CAUSES), "causes=done n=3\nexit=0");
}

/// Writes run `r`'s file `name`.
fn run_file(root: &Path, name: &str, text: &str) {
    std::fs::write(root.join(".ferrule/runs/r").join(name), text).unwrap();
}

/// Writes `question.md` with `count` questions and shows it for `agent`.
fn asked(root: &Path, agent: &str, count: usize) {
    let mut text = String::from("# r — questions\n");
    for i in 1..=count {
        writeln!(text, "\n## {i}. Which way?\nAnswer: a · b").unwrap();
    }
    run_file(root, "question.md", &text);
    let out = ferrule(
        root,
        &[
            "prompt", "render", "r", "question", "--where", "gate1", "--agent", agent,
        ],
    );
    assert!(out.ends_with("exit=0"), "{out}");
}

/// Appends `count` answers of the user to `decisions.md`.
fn answered(root: &Path, count: usize) {
    let path = root.join(".ferrule/runs/r/decisions.md");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    for _ in 0..count {
        text.push_str("- a (user) [scope]\n");
    }
    std::fs::write(path, text).unwrap();
}

fn next(root: &Path, at: &str, status: &[&str]) -> String {
    let mut args = vec!["gate", "next", "r", at];
    args.extend(status);
    ferrule(root, &args)
}

/// `call` is refused with `want` and changes neither card nor log.
fn refused(root: &Path, want: &str, call: impl Fn() -> String) {
    let before = card(root);
    let out = call();
    assert!(out.starts_with(want), "{out}");
    assert!(out.ends_with("\nexit=1"), "{out}");
    assert_eq!(card(root), before, "{out}");
}

fn goes_through(out: &str) {
    assert!(out.ends_with("exit=0"), "{out}");
}

/// GA-R-257, GA-R-262, GA-R-275 — the author's, the architect's and the planner's `ready` wait
/// for one `(user)` line per question of their last batch.
#[test]
fn it_an_agent_is_ready_only_with_its_answers_recorded() {
    let dir = started();
    let root = dir.path();
    let step = "refused reason=step step=answers ";
    let at_next = format!("run-next={step}");

    asked(root, "fe-author", 2);
    for status in ["status=ready", "status=no-diff"] {
        refused(root, &at_next, || next(root, "gate1", &[status]));
    }
    answered(root, 1);
    refused(root, &at_next, || next(root, "gate1", &["status=ready"]));
    answered(root, 1);
    goes_through(&next(root, "gate1", &["status=ready"]));

    let ready = || ferrule(root, &["gate", "ready", "r", "arch"]);
    asked(root, "architect", 1);
    refused(root, &format!("ready={step}"), ready);
    answered(root, 1);
    goes_through(&ready());

    let planner = |at: &str| next(root, at, &["status=ready"]);
    asked(root, "fe-planner", 1);
    refused(root, &at_next, || planner("gate2"));
    answered(root, 1);
    goes_through(&planner("gate2"));

    seed_log(root, NOW, "r", &["replan", "from=s1"]);
    asked(root, "fe-planner", 1);
    refused(root, &at_next, || planner("replan"));
    answered(root, 1);
    goes_through(&planner("replan"));

    // Shown twice before any answer: the batch still counts once.
    asked(root, "fe-author", 2);
    asked(root, "fe-author", 2);
    answered(root, 2);
    goes_through(&next(root, "gate1", &["status=ready"]));

    // Shown again with fewer questions: only the last batch counts.
    asked(root, "fe-author", 2);
    asked(root, "fe-author", 1);
    answered(root, 1);
    goes_through(&next(root, "gate1", &["status=ready"]));
}

/// GA-R-257, GA-R-263, GA-R-275 — no gate 2 or re-plan stop or notice is rendered before a plan
/// review since the run or its last re-plan started.
#[test]
fn it_a_plan_stop_needs_a_plan_review() {
    let dir = started();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".ferrule")).unwrap();
    std::fs::write(
        root.join(".ferrule/ferrule.toml"),
        "[viewer]\ncommand = [\"true\"]\n",
    )
    .unwrap();
    run_file(
        root,
        "plan.md",
        "# r — plan\n## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | One | a | — | own | — |\n",
    );
    run_file(root, "plan.summary.md", "# r — plan summary (rev 1)\n");
    let prompts: [&[&str]; 4] = [
        &["gate2", "--issue", "new"],
        &["gate2-notice", "--issue", "new"],
        &["replan", "--from", "s1"],
        &["replan-notice", "--from", "s1"],
    ];
    let render = |prompt: &[&str]| {
        let mut args = vec!["prompt", "render", "r"];
        args.extend(prompt);
        ferrule(root, &args)
    };
    let all_refused = || {
        for p in prompts {
            refused(root, "render=refused reason=step step=plan-review ", || {
                render(p)
            });
        }
    };
    let all_render = || {
        for p in prompts {
            goes_through(&render(p));
        }
    };

    all_refused();
    seed_log(root, NOW, "r", &["plan-review=clean", "round=1"]);
    all_render();
    seed_log(root, NOW, "r", &["replan", "from=s1"]);
    all_refused();
    seed_log(root, NOW, "r", &["plan-review=clean", "round=1"]);
    all_render();
}

/// GA-R-257, GA-R-269, GA-R-275 — after a plan review with minors the planner's `ready` names how
/// many it fixed.
#[test]
fn it_the_planner_names_the_minors_it_fixed() {
    let dir = started();
    let root = dir.path();
    for at in ["gate2", "replan"] {
        if at == "replan" {
            seed_log(root, NOW, "r", &["replan", "from=s1"]);
        }
        goes_through(&next(root, at, &["status=findings", "count=0", "minors=2"]));
        for status in [&["status=ready"][..], &["status=ready", "minors=two"]] {
            refused(root, "run-next=refused reason=step step=minors ", || {
                next(root, at, status)
            });
        }
        goes_through(&next(root, at, &["status=ready", "minors=2"]));
    }
}

/// GA-R-257, GA-R-262, GA-R-275 — an unreadable `ferrule.toml` leaves the check of `gate next` in
/// place, with the default config.
#[test]
fn it_gate_next_checks_its_step_with_an_unreadable_config() {
    let dir = started();
    let root = dir.path();
    asked(root, "fe-author", 1);
    std::fs::create_dir_all(root.join(".ferrule")).unwrap();
    std::fs::write(root.join(".ferrule/ferrule.toml"), "not toml [").unwrap();
    refused(root, "run-next=refused reason=step step=answers ", || {
        next(root, "gate1", &["status=ready"])
    });
    answered(root, 1);
    goes_through(&next(root, "gate1", &["status=ready"]));
}

/// GA-E-069 — a run whose card has no `steps` field, as every run started
/// before the update, is never refused.
#[test]
fn it_a_run_without_the_steps_field_is_never_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "r", "open", &[]);
    assert_eq!(ferrule(root, &REPRODUCE), "exit=0");
}
