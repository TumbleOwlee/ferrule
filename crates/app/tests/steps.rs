//! The step checks: an important step leaves a line, and ferrule refuses
//! the step after it while the line is missing.

mod golden;

use std::fmt::Write as _;
use std::path::Path;

use golden::{Run, seed_card, seed_log, seed_set};

const NOW: &str = "2026-10-05T09:00";

/// The `axes=` of a review that checked every axis.
const AXES: &str = "axes=spec,standards,tests,docs,smells";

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
        "card-set=refused reason=step step=causes hint=resume fe-prober: list the causes in diagnosis.md, then `ferrule run causes r` logs causes=<n> on the run card, and it tests them before the bug counts as reproduced\nexit=1"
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

/// A run with one stage card per planned tier, each in review with a
/// committed and pushed stage.
fn staged(tiers: &[&str]) -> tempfile::TempDir {
    let dir = started();
    let root = dir.path();
    for (i, tier) in tiers.iter().enumerate() {
        let card = format!("r.s{}", i + 1);
        seed_card(root, &card, "inreview", &[&format!("tier={tier}")]);
        let sha = format!("abc000{}", i + 1);
        seed_log(root, NOW, &card, &[&format!("commit={sha}")]);
        seed_log(root, NOW, "r", &[&format!("pushed={sha}")]);
    }
    dir
}

/// Logs `words` on `card` as a ferrule command or an agent would.
fn logged(root: &Path, card: &str, words: &str) {
    let words: Vec<&str> = words.split(' ').collect();
    seed_log(root, NOW, card, &words);
}

fn done(root: &Path, stage: u32) -> String {
    ferrule(root, &["board", "move", &format!("r.s{stage}"), "done"])
}

/// The move of `stage` to done is refused for `step`, and neither its card
/// nor the run's changes.
fn waits(root: &Path, stage: u32, step: &str) {
    let show = || {
        let id = format!("r.s{stage}");
        card(root) + &ferrule(root, &["board", "show", &id])
    };
    let before = show();
    let out = done(root, stage);
    let want = format!("card-move=refused reason=step step={step} stage=s{stage} hint=");
    assert!(out.starts_with(&want), "{out}");
    assert!(out.ends_with("\nexit=1"), "{out}");
    assert_eq!(show(), before, "{out}");
}

fn tiered(root: &Path, stage: &str) -> String {
    ferrule(root, &["stage", "tier", "r", stage])
}

fn reviewed(root: &Path, at: &str, status: &[&str]) {
    let mut status = status.to_vec();
    status.push(AXES);
    goes_through(&next(root, at, &status));
}

/// GA-R-257, GA-R-264, GA-R-275 — a stage without a `tier=` line is not
/// done.
#[test]
fn it_done_needs_a_tier() {
    let dir = staged(&["batched", "batched"]);
    let root = dir.path();
    waits(root, 1, "tier");
    goes_through(&tiered(root, "s1"));
    assert_eq!(done(root, 1), "exit=0");
}

/// GA-R-257, GA-R-265, GA-R-275 — a stage with a review point is not done
/// until the last review that names it settles. A stage without one is.
#[test]
fn it_done_needs_a_settled_review() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    goes_through(&tiered(root, "s1"));
    waits(root, 1, "review");
    reviewed(
        root,
        "stage",
        &["reviewed=s1", "status=findings", "count=1", AXES],
    );
    waits(root, 1, "review");
    reviewed(root, "stage", &["reviewed=s1", "status=clean", "minors=0"]);
    logged(root, "r.s1", "auto=yes");
    assert_eq!(done(root, 1), "exit=0");
    // The branch review is the review of the last stage.
    goes_through(&tiered(root, "s2"));
    reviewed(root, "gate3", &["status=findings", "count=1"]);
    waits(root, 2, "review");
    reviewed(root, "gate3", &["status=clean", "minors=0"]);
    logged(root, "r.s2", "auto=yes");
    assert_eq!(done(root, 2), "exit=0");

    let batch = staged(&["batched", "batched"]);
    let root = batch.path();
    goes_through(&tiered(root, "s1"));
    assert_eq!(done(root, 1), "exit=0");
    goes_through(&tiered(root, "s2"));
    logged(root, "r.s2", "auto=yes");
    waits(root, 2, "review");
    reviewed(root, "stage", &["reviewed=s2", "status=clean", "minors=0"]);
    assert_eq!(done(root, 2), "exit=0");
}

/// GA-R-257, GA-R-266, GA-R-275 — a reviewed stage is not done before its
/// stop decision.
#[test]
fn it_done_needs_a_stop_decision() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    goes_through(&tiered(root, "s1"));
    reviewed(root, "stage", &["reviewed=s1", "status=clean", "minors=0"]);
    waits(root, 1, "stop-decision");
    logged(root, "r.s1", "auto=yes");
    assert_eq!(done(root, 1), "exit=0");
}

/// GA-R-257, GA-R-267, GA-R-275 — a stage whose last stop decision stops is
/// not done before the approval that follows it.
#[test]
fn it_a_stopped_stage_needs_its_approval() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    goes_through(&tiered(root, "s1"));
    reviewed(root, "stage", &["reviewed=s1", "status=clean", "minors=0"]);
    logged(root, "r", "approved=stage");
    logged(root, "r.s1", "stop=4");
    waits(root, 1, "stage-approval");
    logged(root, "r", "approved=stage");
    assert_eq!(done(root, 1), "exit=0");
}

/// GA-R-257, GA-R-268, GA-R-275 — the minors of the last review that names
/// a stage are fixed before it is done, the branch review's too.
#[test]
fn it_done_needs_the_minors_fixed() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    goes_through(&tiered(root, "s1"));
    logged(root, "r.s1", "auto=yes");
    logged(root, "r.s1", "minors-fixed=1");
    reviewed(root, "stage", &["reviewed=s1", "status=clean", "minors=2"]);
    waits(root, 1, "minors");
    goes_through(&ferrule(root, &["board", "log", "r.s1", "minors-fixed=2"]));
    assert_eq!(done(root, 1), "exit=0");

    // The branch review's minors count, also for a stage without a review
    // point of its own.
    logged(root, "r.s2", "tier=own review=none");
    reviewed(root, "gate3", &["status=clean", "minors=1"]);
    waits(root, 2, "minors");
    logged(root, "r.s2", "minors-fixed=1");
    assert_eq!(done(root, 2), "exit=0");
}

/// GA-E-071 — the open question of the last stage's review waits for gate 4,
/// no other stop does.
#[test]
fn it_an_open_question_of_the_last_stage_waits_for_gate_4() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    for card in ["r.s1", "r.s2"] {
        logged(root, card, "tier=own review=none");
    }
    logged(root, "r.s1", "stop=1");
    waits(root, 1, "stage-approval");
    logged(root, "r.s2", "stop=4");
    waits(root, 2, "stage-approval");
    logged(root, "r.s2", "stop=1");
    assert_eq!(done(root, 2), "exit=0");
}

/// GA-E-076 — a stage without a commit is refused for that, not for a step.
#[test]
fn it_a_stage_without_a_commit_keeps_its_refusal() {
    let dir = started();
    let root = dir.path();
    seed_card(root, "r.s1", "inreview", &["tier=own"]);
    let out = done(root, 1);
    assert!(out.starts_with("card-move=refused reason=commit "), "{out}");
}

/// Commits and pushes `stage` as `sha`.
fn committed(root: &Path, stage: &str, sha: &str) {
    logged(root, &format!("r.{stage}"), &format!("commit={sha}"));
    logged(root, "r", &format!("pushed={sha}"));
}

/// GA-E-077 — a stage a re-plan replaced takes no review, and no minors,
/// from before that re-plan, also after a later re-plan of later stages.
#[test]
fn it_a_replaced_stage_needs_its_own_review() {
    let dir = started();
    let root = dir.path();
    seed_card(root, "r.s1", "inreview", &["tier=own"]);
    logged(root, "r", "review=clean scope=stage stage=s1 minors=2");
    logged(root, "r", "replan from=s1");
    committed(root, "s1", "abc0001");
    logged(root, "r", "replan from=s3");
    logged(root, "r.s1", "tier=own review=stage");
    logged(root, "r.s1", "auto=yes");
    waits(root, 1, "review");
    logged(root, "r", "review=clean scope=stage stage=s1");
    assert_eq!(done(root, 1), "exit=0");
}

/// GA-R-265, GA-E-077 — a committed stage a re-plan keeps, also above the
/// stage it starts from, keeps its review.
#[test]
fn it_a_kept_committed_stage_keeps_its_review() {
    let dir = staged(&["own", "own"]);
    let root = dir.path();
    logged(root, "r", "review=clean scope=stage stage=s2");
    logged(root, "r", "replan from=s1");
    logged(root, "r.s2", "tier=own review=stage");
    logged(root, "r.s2", "auto=yes");
    assert_eq!(done(root, 2), "exit=0");
}

/// A run with one `own` stage card per state, each with a committed and
/// pushed stage unless it is still open.
fn stages_in(states: &[&str]) -> tempfile::TempDir {
    let dir = started();
    let root = dir.path();
    for (i, state) in states.iter().enumerate() {
        let n = i + 1;
        seed_card(root, &format!("r.s{n}"), state, &["tier=own"]);
        if *state != "open" {
            committed(root, &format!("s{n}"), &format!("abc000{n}"));
        }
    }
    dir
}

/// Reviews `stage` clean and logs its stop decision, as the guides order it.
fn reviewed_stage(root: &Path, stage: &str) {
    goes_through(&tiered(root, stage));
    reviewed(
        root,
        "stage",
        &[&format!("reviewed={stage}"), "status=clean", "minors=0"],
    );
    logged(root, &format!("r.{stage}"), "auto=yes");
}

/// GA-R-265 — the review of a later stage counts for that stage while an
/// earlier one is still open.
#[test]
fn it_a_later_stage_takes_its_own_review_while_an_earlier_one_is_open() {
    let dir = stages_in(&["inreview", "open"]);
    let root = dir.path();
    reviewed_stage(root, "s1");
    for state in ["inprogress", "inreview"] {
        goes_through(&ferrule(root, &["board", "move", "r.s2", state]));
    }
    committed(root, "s2", "abc0002");
    reviewed_stage(root, "s2");
    assert_eq!(done(root, 2), "exit=0");
}

/// GA-R-268, GA-R-285 — the minors of a branch review over two reopened stages,
/// logged on the stage worked on last, let both be done.
#[test]
fn it_branch_minors_over_two_reopened_stages_let_both_be_done() {
    let dir = stages_in(&["inreview", "done", "inreview"]);
    let root = dir.path();
    for stage in ["s1", "s3"] {
        logged(
            root,
            "r",
            &format!("review=clean scope=stage stage={stage}"),
        );
        logged(root, &format!("r.{stage}"), "tier=own review=stage");
        logged(root, &format!("r.{stage}"), "auto=yes");
    }
    reviewed(root, "gate3", &["status=clean", "minors=1"]);
    logged(root, "r.s3", "minors-fixed=1");
    assert_eq!(done(root, 1), "exit=0");
    assert_eq!(done(root, 3), "exit=0");
}

/// The run card's `review=` lines.
fn review_lines(root: &Path) -> Vec<String> {
    card(root)
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(_, line)| line.to_owned()))
        .filter(|l| l.starts_with("review="))
        .collect()
}

/// GA-R-281, GA-R-265, RU-E-039 — a reopened stage reviewed while a later one is open
/// is named by its own review, which neither passes nor blocks the later one.
#[test]
fn it_a_stage_review_names_the_reviewed_stage() {
    let dir = stages_in(&["inreview", "done", "inreview"]);
    let root = dir.path();
    for card in ["r.s1", "r.s3"] {
        logged(root, card, "tier=own review=stage");
        logged(root, card, "auto=yes");
    }
    let stage_review = |stage: &str, status: [&str; 2]| {
        let reviewed_stage = format!("reviewed={stage}");
        let [result, count] = status;
        reviewed(root, "stage", &[&reviewed_stage, result, count]);
    };
    let clean = ["status=clean", "minors=0"];
    let open = ["status=findings", "count=1"];

    stage_review("s1", clean);
    waits(root, 3, "review");
    stage_review("s3", open);
    stage_review("s1", open);
    waits(root, 1, "review");
    stage_review("s3", clean);
    assert_eq!(done(root, 3), "exit=0");
    waits(root, 1, "review");
    stage_review("s1", clean);
    assert_eq!(done(root, 1), "exit=0");
    assert_eq!(
        review_lines(root),
        [
            "review=clean scope=stage stage=s1",
            "review=1-open scope=stage stage=s3 round=1",
            "review=1-open scope=stage stage=s1 round=1",
            "review=clean scope=stage stage=s3",
            "review=clean scope=stage stage=s1",
        ]
    );
}

/// GA-R-282, GA-R-283 — a stage status line that names no stage of the run is
/// refused, and nothing is logged.
#[test]
fn it_a_stage_review_without_its_stage_is_refused() {
    let dir = stages_in(&["inreview"]);
    let root = dir.path();
    let hint = "`ferrule gate next r stage reviewed=s<n> <status line>`";
    for named in [&[][..], &["reviewed=s9"], &["reviewed=1"], &["reviewed=sx"]] {
        let mut status = vec!["status=clean", "minors=0", AXES];
        status.extend(named);
        let before = card(root);
        let out = next(root, "stage", &status);
        assert!(
            out.starts_with("run-next=refused reason=reviewed at=stage hint="),
            "{out}"
        );
        assert!(out.contains(hint) && out.ends_with("\nexit=2"), "{out}");
        assert_eq!(card(root), before);
    }
}

/// GA-E-078 — a run without step checks takes a stage status line without
/// `reviewed=` and names the lowest stage not done. A named stage still has
/// to exist.
#[test]
fn it_an_older_run_reviews_without_naming_the_stage() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "r", "inprogress", &[]);
    for (card, state) in [("r.s1", "done"), ("r.s2", "inreview")] {
        seed_card(root, card, state, &["tier=own"]);
    }
    let out = next(root, "stage", &["status=clean", "minors=0", "reviewed=s9"]);
    assert!(
        out.starts_with("run-next=refused reason=reviewed "),
        "{out}"
    );
    reviewed(root, "stage", &["status=clean", "minors=0"]);
    assert_eq!(review_lines(root), ["review=clean scope=stage stage=s2"]);
}

/// GA-R-284 — a branch review names the highest stage while it is not done,
/// and no stage otherwise.
#[test]
fn it_a_branch_review_names_the_last_stage_while_it_is_open() {
    let dir = stages_in(&["inreview", "inreview"]);
    let root = dir.path();
    reviewed(root, "gate3", &["status=clean", "minors=0"]);
    assert_eq!(review_lines(root), ["review=clean stage=s2"]);

    let dir = stages_in(&["inreview", "done"]);
    let root = dir.path();
    reviewed(root, "gate3", &["status=clean", "minors=0"]);
    assert_eq!(review_lines(root), ["review=clean"]);
}

/// GA-R-257, GA-R-265, GA-R-275 — the hint of a missing review names the
/// branch review for the run's last stage and the stage review for any stage
/// with a later one, with a card or still only in the plan.
#[test]
fn it_the_review_hint_names_the_call_that_reviews_the_stage() {
    let step = "card-move=refused reason=step step=review";
    let stage_call = |n: u32| format!("`ferrule gate next r stage reviewed=s{n} <status line>`");
    let branch_call = "`ferrule gate next r gate3 <status line>`";

    let dir = stages_in(&["inreview", "inreview"]);
    let root = dir.path();
    for stage in ["s1", "s2"] {
        goes_through(&tiered(root, stage));
    }
    let earlier = done(root, 1);
    assert!(earlier.starts_with(step), "{earlier}");
    assert!(earlier.contains(&stage_call(1)), "{earlier}");
    let last = done(root, 2);
    assert!(last.starts_with(step), "{last}");
    assert!(last.contains(branch_call), "{last}");

    let dir = stages_in(&["inreview"]);
    let root = dir.path();
    logged(root, "r.s1", "tier=own review=stage");
    run_file(
        root,
        "plan.md",
        "# r — plan\n## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n| s1 | One | a | — | own | — |\n| s2 | Two | b | s1 | own | — |\n",
    );
    let planned = done(root, 1);
    assert!(planned.contains(&stage_call(1)), "{planned}");
}

/// GA-R-257, GA-R-264, GA-R-275 — an unreadable `ferrule.toml` leaves the
/// check of `board move` in place, with the default config.
#[test]
fn it_board_move_checks_its_step_with_an_unreadable_config() {
    let dir = staged(&["own"]);
    let root = dir.path();
    std::fs::create_dir_all(root.join(".ferrule")).unwrap();
    std::fs::write(root.join(".ferrule/ferrule.toml"), "not toml [").unwrap();
    waits(root, 1, "tier");
    logged(root, "r.s1", "tier=own review=none");
    assert_eq!(done(root, 1), "exit=0");
    let state = ferrule(root, &["board", "field", "r.s1", "state"]);
    assert_eq!(state, "done\nexit=0");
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

fn git(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A new commit of run `r`'s worktree. Its short sha.
fn commit(root: &Path) -> String {
    git(root, &["commit", "-q", "--allow-empty", "-m", "c"]);
    git(root, &["rev-parse", "--short", "HEAD"])
}

/// A started run `r` whose worktree is the project, with one commit.
fn finishing() -> tempfile::TempDir {
    let dir = started();
    let root = dir.path();
    git(root, &["init", "-q"]);
    commit(root);
    let worktree = format!("worktree={}", root.display());
    seed_set(root, "r", &[&worktree]);
    dir
}

fn gate4(root: &Path) -> String {
    ferrule(root, &["prompt", "render", "r", "gate4"])
}

/// The gate 4 stop is refused for `step` and nothing is logged.
fn holds(root: &Path, step: &str) {
    let want = format!("render=refused reason=step step={step} hint=");
    refused(root, &want, || gate4(root));
}

/// GA-R-257, GA-R-271 — with a `live-repo`, gate 4 waits for a
/// closed live check.
#[test]
fn it_gate_4_needs_a_closed_live_check() {
    let dir = finishing();
    let root = dir.path();
    logged(root, "r", "review=clean");
    goes_through(&gate4(root));

    seed_set(root, "r", &["live-repo=/tmp/live"]);
    holds(root, "live-check");
    // The review that was logged did not read what the check brings.
    let hint = gate4(root);
    assert!(
        hint.contains("live-check=closed, then spawn a fresh fe-reviewer, scope `branch`")
            && hint.contains("`ferrule gate next r gate3 <status line>`"),
        "{hint}"
    );
    for action in ["start", "end"] {
        goes_through(&ferrule(root, &["run", "live-check", "r", action]));
    }
    reviewed(root, "gate3", &["status=clean", "minors=0"]);
    goes_through(&gate4(root));
    logged(root, "r", "live-check=open");
    holds(root, "live-check");
}

/// GA-R-257, GA-R-279 — gate 4 waits for a settled branch review since the
/// last re-plan started.
#[test]
fn it_gate_4_needs_a_settled_branch_review() {
    let dir = finishing();
    let root = dir.path();
    holds(root, "branch-review");
    logged(root, "r", "review=clean scope=stage stage=s1");
    logged(root, "r", "review=clean scope=batch stage=s2");
    holds(root, "branch-review");
    logged(root, "r", "review=2-open scope=branch");
    holds(root, "branch-review");
    logged(root, "r", "review=2-resolved");
    goes_through(&gate4(root));
    logged(root, "r", "replan from=s2");
    holds(root, "branch-review");
    logged(root, "r", "review=clean");
    goes_through(&gate4(root));
}

/// GA-R-257, GA-R-280 — gate 4 waits for the fix of the last branch
/// review's minors, logged on any stage card after that review.
#[test]
fn it_gate_4_needs_the_branch_minors_fixed() {
    let dir = finishing();
    let root = dir.path();
    seed_card(root, "r.s1", "done", &["tier=own"]);
    seed_card(root, "r.s2", "done", &["tier=own"]);
    logged(root, "r.s1", "minors-fixed=2");
    logged(root, "r", "review=clean minors=2");
    holds(root, "minors");
    // The fix comes after the author's text, so the hint leads back to it.
    let hint = gate4(root);
    let steps = [
        "`ferrule pr push r`",
        "resume fe-author to sync spec-diff.md and write pr.md again",
        "`ferrule gate next r gate4 <status line>`",
    ];
    assert!(steps.iter().all(|step| hint.contains(step)), "{hint}");
    // The rest of that hint, as it is written.
    goes_through(&ferrule(root, &["board", "log", "r.s1", "minors-fixed=2"]));
    let head = commit(root);
    synced(root, &format!(" at {head}"));
    goes_through(&next(root, "gate4", &PR_TEXT));
    goes_through(&gate4(root));
    logged(root, "r", "review=clean minors=1");
    holds(root, "minors");
    logged(root, "r", "review=clean");
    goes_through(&gate4(root));
}

/// Gives the project a gauntlet step.
fn gauntlet_step(root: &Path) {
    let dir = root.join(".ferrule");
    std::fs::write(
        dir.join("ferrule.toml"),
        "[[gauntlet.step]]\nname = \"check\"\ncmd = [\"true\"]\n",
    )
    .unwrap();
}

/// GA-R-257, GA-R-272, GA-E-070 — with a gauntlet step configured, gate 4
/// waits for a `gauntlet=` line that names the head.
#[test]
fn it_gate_4_needs_a_full_gauntlet_on_the_head() {
    let dir = finishing();
    let root = dir.path();
    logged(root, "r", "review=clean");
    goes_through(&gate4(root));

    gauntlet_step(root);
    holds(root, "gauntlet");
    logged(root, "r", "gauntlet=pass cov=90 sha=0000000");
    holds(root, "gauntlet");
    let hint = gate4(root);
    assert!(
        hint.contains("a change no review has read a fresh branch review first")
            && hint.contains("`ferrule gate next r gate4 <status line>`"),
        "{hint}"
    );
    let head = commit(root);
    logged(root, "r", &format!("gauntlet=pass cov=90 sha={head}"));
    goes_through(&gate4(root));
    let head = commit(root);
    holds(root, "gauntlet");
    logged(root, "r", &format!("gauntlet=fail sha={head} step=check"));
    goes_through(&gate4(root));
    let full = git(root, &["rev-parse", "HEAD"]);
    logged(root, "r", &format!("gauntlet=pass cov=90 sha={full}"));
    goes_through(&gate4(root));
}

/// GA-R-278 — the stop names the step the full gauntlet failed on at the
/// head.
#[test]
fn it_gate_4_names_a_failed_gauntlet_step() {
    let dir = finishing();
    let root = dir.path();
    gauntlet_step(root);
    logged(root, "r", "review=clean");
    let head = commit(root);
    logged(root, "r", &format!("gauntlet=fail sha={head} step=check"));
    let out = gate4(root);
    goes_through(&out);
    assert!(
        out.contains("\nGauntlet: failed step=check\nApproving will:\n"),
        "{out}"
    );
    logged(root, "r", &format!("gauntlet=pass cov=90 sha={head}"));
    let out = gate4(root);
    assert!(!out.contains("Gauntlet:"), "{out}");
}

const PR_TEXT: [&str; 2] = ["status=ready", "follow-ups=0"];

/// The author's `ready` at gate 4 is refused for `step` and nothing is
/// logged.
fn unfinished(root: &Path, step: &str, status: &[&str]) {
    let want = format!("run-next=refused reason=step step={step} hint=");
    refused(root, &want, || next(root, "gate4", status));
}

/// Writes `spec-diff.md` with a sync line that names `sha`.
fn synced(root: &Path, sha: &str) {
    run_file(
        root,
        "spec-diff.md",
        &format!(
            "## Summary\n- rev 2 (2026-10-05) — synced from the branch{sha}: none (fe-author)\n"
        ),
    );
}

/// GA-R-257, GA-R-273, GA-E-072 — with a `spec-diff.md`, the PR text waits
/// for a sync of the specs as the branch has them.
#[test]
fn it_the_pr_text_needs_a_current_spec_sync() {
    let dir = finishing();
    let root = dir.path();
    goes_through(&next(root, "gate4", &PR_TEXT));
    goes_through(&next(root, "gate4", &["status=question"]));

    synced(root, "");
    goes_through(&next(root, "gate4", &["status=question"]));
    unfinished(root, "spec-sync", &PR_TEXT);
    let hint = next(root, "gate4", &PR_TEXT);
    assert!(
        hint.contains("fe-implementer commit any change under docs/specs/")
            && hint.contains("a change no review has read a fresh branch review first"),
        "{hint}"
    );
    synced(root, " at 0123abc");
    unfinished(root, "spec-sync", &PR_TEXT);
    let head = commit(root);
    synced(root, &format!(" at {head}"));
    goes_through(&next(root, "gate4", &PR_TEXT));

    std::fs::create_dir_all(root.join("docs/specs")).unwrap();
    std::fs::write(root.join("docs/specs/a.md"), "x").unwrap();
    unfinished(root, "spec-sync", &PR_TEXT);
    git(root, &["add", "docs/specs"]);
    let head = commit(root);
    unfinished(root, "spec-sync", &PR_TEXT);
    synced(root, &format!(" at {head}"));
    goes_through(&next(root, "gate4", &PR_TEXT));
}

/// GA-R-257, GA-R-274 — the PR text waits for a `follow-ups=` that matches
/// the drafts.
#[test]
fn it_the_pr_text_names_its_follow_ups() {
    let dir = finishing();
    let root = dir.path();
    unfinished(root, "follow-ups", &["status=ready"]);
    unfinished(root, "follow-ups", &["status=ready", "follow-ups=1"]);
    run_file(root, "follow-up-1.md", "title\n");
    unfinished(root, "follow-ups", &PR_TEXT);
    goes_through(&next(root, "gate4", &["status=ready", "follow-ups=1"]));
}

/// A finished run whose only step still open can be `split`.
fn branch_reviewed() -> tempfile::TempDir {
    let dir = finishing();
    logged(dir.path(), "r", "review=clean");
    dir
}

/// Logs a split line the way the split guide does.
fn split(root: &Path, value: &str, text: &str) {
    let value = format!("split={value}");
    goes_through(&ferrule(root, &["board", "log", "r", &value, "--", text]));
}

/// The line `ferrule issue post r --split` logs.
fn filed(root: &Path, issue: u32) {
    logged(
        root,
        "r",
        &format!("posted=split issue={issue} sum=abc{issue}"),
    );
}

/// GA-R-286 — a noted split holds gate 4 until it is filed, and the hint
/// names both ways out.
#[test]
fn it_gate_4_needs_every_noted_split_filed() {
    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    holds(root, "split");
    let hint = gate4(root);
    assert!(
        hint.contains("`ferrule issue post r --split` logs posted=split")
            && hint.contains("Only on the user's word")
            && hint.contains("`ferrule board log r split=settled -- <why>`"),
        "{hint}"
    );
    // Filing is not the end of a reviewer's split.
    let after = "A split a reviewer raised, once filed, then goes on with step 6 of \
                 `ferrule guide show split`, the gauntlet and a fresh branch review";
    assert!(hint.ends_with(&format!("{after}\nexit=1")), "{hint}");
    filed(root, 56);
    goes_through(&gate4(root));
}

/// GA-R-286 — a run without a split is not held.
#[test]
fn it_a_run_without_a_split_reaches_gate_4() {
    let dir = branch_reviewed();
    goes_through(&gate4(dir.path()));
}

/// GA-R-286 — a split noted before the plan's approval and filed after it
/// lets gate 4 go on.
#[test]
fn it_a_split_before_the_plan_reaches_gate_4() {
    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    logged(root, "r", "approved=gate2");
    filed(root, 56);
    goes_through(&gate4(root));
}

/// GA-R-286 — a split noted after the plan's approval.
#[test]
fn it_a_split_after_the_plan_reaches_gate_4() {
    let dir = branch_reviewed();
    let root = dir.path();
    logged(root, "r", "approved=gate2");
    split(root, "noted", "RTU clients reconnect");
    filed(root, 56);
    goes_through(&gate4(root));
}

/// GA-R-286 — a re-plan neither forgets a split nor counts it again.
#[test]
fn it_a_split_in_a_replan_reaches_gate_4() {
    let dir = branch_reviewed();
    let root = dir.path();
    logged(root, "r", "replan from=s2");
    logged(root, "r", "review=clean");
    split(root, "noted", "RTU clients reconnect");
    filed(root, 56);
    goes_through(&gate4(root));

    split(root, "noted", "TCP keepalive");
    logged(root, "r", "replan from=s2");
    logged(root, "r", "review=clean");
    holds(root, "split");
    filed(root, 57);
    goes_through(&gate4(root));
}

/// GA-R-286 — each of two waiting splits needs its own issue.
#[test]
fn it_two_waiting_splits_reach_gate_4() {
    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    split(root, "noted", "TCP keepalive");
    filed(root, 56);
    holds(root, "split");
    filed(root, 57);
    goes_through(&gate4(root));
}

/// GA-R-286 — `split=settled` stands for a split that needs no issue from
/// ferrule: dropped, folded in, filed by hand or noted twice.
#[test]
fn it_a_settled_split_reaches_gate_4() {
    for why in ["the user dropped it", "folded in", "filed by hand"] {
        let dir = branch_reviewed();
        let root = dir.path();
        split(root, "noted", "RTU clients reconnect");
        holds(root, "split");
        split(root, "settled", why);
        goes_through(&gate4(root));
    }

    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    split(root, "noted", "reconnect of RTU clients");
    filed(root, 56);
    holds(root, "split");
    split(root, "settled", "noted twice");
    goes_through(&gate4(root));
}

/// GA-R-286 — one split filed again, after its draft changed, is not too
/// many.
#[test]
fn it_a_split_filed_twice_reaches_gate_4() {
    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    filed(root, 56);
    logged(root, "r", "posted=split issue=56 sum=def");
    goes_through(&gate4(root));
}

/// GA-E-079 — the same note twice is one split, a second text is another.
#[test]
fn it_a_split_noted_twice_counts_once() {
    let dir = branch_reviewed();
    let root = dir.path();
    split(root, "noted", "RTU clients reconnect");
    split(root, "noted", "RTU clients reconnect");
    filed(root, 56);
    goes_through(&gate4(root));
    split(root, "noted", "TCP keepalive");
    holds(root, "split");
}

/// GA-R-290 — `board set` cannot clear the field that turns the step checks
/// on. Other fields ferrule sets still clear, and `board new` takes an empty
/// value.
#[test]
fn it_board_set_cannot_clear_the_steps_field() {
    let dir = started();
    let root = dir.path();
    let before = card(root);
    for args in [&["steps="][..], &["gate4=", "steps="]] {
        let mut call = vec!["board", "set", "r"];
        call.extend(args);
        assert_eq!(
            ferrule(root, &call),
            "card-set=reject reason=owned key=steps hint=steps stays set: it turns on the step \
             checks of the run\nexit=2"
        );
    }
    assert_eq!(card(root), before);
    let refusal = ferrule(root, &REPRODUCE);
    assert!(refusal.contains("reason=step step=causes"), "{refusal}");

    let others = [
        "gate2=",
        "gate4=",
        "live-repo=",
        "plan-stop=",
        "branch=",
        "worktree=",
        "issue=",
        "named-issue=",
        "milestone=",
        "slice=",
        "pr=",
    ];
    for key in others {
        assert_eq!(
            ferrule(root, &["board", "set", "r", key]),
            "exit=0",
            "{key}"
        );
    }
    seed_card(root, "r.s1", "open", &["tier=own"]);
    assert_eq!(ferrule(root, &["board", "set", "r.s1", "tier="]), "exit=0");
    let new = ["board", "new", "q", "steps="];
    assert_eq!(ferrule(root, &new), "exit=0");
}

/// GW-E-068, GW-E-069 — a card move stands when the config cannot be read.
/// The error goes to stderr, and only a run with a PR prints `pr-body=`.
#[test]
fn it_a_move_stands_with_an_unreadable_config() {
    for (pr, want) in [(Some("pr=34"), "pr-body=failed\n"), (None, "")] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let fields: Vec<&str> = pr.into_iter().collect();
        seed_card(root, "r", "inprogress", &fields);
        seed_card(root, "r.s1", "inreview", &[]);
        seed_log(root, NOW, "r.s1", &["commit=abc0001"]);
        seed_log(root, NOW, "r", &["pushed=abc0001"]);
        std::fs::write(root.join(".ferrule/ferrule.toml"), "not toml [").unwrap();
        let out = Run::new(["board", "move", "r.s1", "done"])
            .env("CLAUDE_PROJECT_DIR", root)
            .env("FERRULE_NOW", NOW)
            .cwd(root)
            .output();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), want);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.starts_with("pr body: ") && error.contains("ferrule.toml"),
            "{error}"
        );
        assert_eq!(
            ferrule(root, &["board", "field", "r.s1", "state"]),
            "done\nexit=0"
        );
    }
}

/// A plan whose stage table has one row per id in `stages`, in that order.
fn plan_with(stages: &[&str]) -> String {
    let mut plan = "# r — plan\n## Shared\n| Stage | Title | Files | Blocked by | Tier | Risk |\n|---|---|---|---|---|---|\n".to_owned();
    for stage in stages {
        writeln!(plan, "| {stage} | One | a | — | own | — |").unwrap();
    }
    plan
}

/// A new run whose planner answers at `at`, with the re-plan open for `replan`.
fn planning(at: &str) -> tempfile::TempDir {
    let dir = started();
    if at == "replan" {
        seed_log(dir.path(), NOW, "r", &["replan", "from=s1"]);
    }
    dir
}

/// GA-R-293, GA-R-294, GA-R-295, GA-R-296, GA-R-297 — the planner's `ready` on
/// stage numbers that do not rise is refused and logs nothing, after a minors
/// fix too.
#[test]
fn it_the_planners_ready_refuses_unordered_stage_numbers() {
    let gate2 = "run-next=refused reason=stage-order stage=s1 hint=s1 stands below s2 in \
                 plan.md's stage table; renumber the stages without a commit so that each number \
                 is higher than the one above";
    let replan = "run-next=refused reason=stage-order stage=s1 hint=s1 stands below s2 in \
                  plan.md's stage table; sort the rows of committed stages by number, leave out \
                  those numbered s2 or higher (their cards stay), and renumber the stages without \
                  a commit so that each number is higher than the one above";
    for (at, want) in [("gate2", gate2), ("replan", replan)] {
        let dir = planning(at);
        let root = dir.path();
        if at == "replan" {
            // A second re-plan: the hint names the newest start.
            seed_log(root, NOW, "r", &["replan", "from=s2"]);
        }
        run_file(root, "plan.md", &plan_with(&["s2", "s1"]));
        refused(root, want, || next(root, at, &["status=ready"]));

        run_file(root, "plan.md", &plan_with(&["s1", "s2"]));
        let out = next(root, at, &["status=ready"]);
        goes_through(&out);
        assert!(out.contains("next=review"), "{out}");
        goes_through(&next(root, at, &["status=findings", "count=0", "minors=1"]));
        run_file(root, "plan.md", &plan_with(&["s2", "s1"]));
        refused(root, want, || next(root, at, &["status=ready", "minors=1"]));
    }
}

/// GA-E-080, GA-E-082 — the planner's `ready` goes to the plan review with gaps
/// between the stage numbers, without a stage table and without a plan.
#[test]
fn it_the_planners_ready_accepts_gaps_and_a_missing_table() {
    let gaps = plan_with(&["s0", "s2", "s5"]);
    for at in ["gate2", "replan"] {
        for plan in [None, Some("# r — plan\n"), Some(gaps.as_str())] {
            let dir = planning(at);
            let root = dir.path();
            if let Some(plan) = plan {
                run_file(root, "plan.md", plan);
            }
            let out = next(root, at, &["status=ready"]);
            goes_through(&out);
            assert!(out.contains("next=review"), "{at} {plan:?}: {out}");
        }
    }
}
