//! The step checks: an important step leaves a line, and ferrule refuses
//! the step after it while the line is missing.

mod golden;

use std::fmt::Write as _;
use std::path::Path;

use golden::{Run, seed_card};

fn ferrule(root: &Path, args: &[&str]) -> String {
    Run::new(args)
        .env("CLAUDE_PROJECT_DIR", root)
        .env("FERRULE_NOW", "2026-10-05T09:00")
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

/// GA-E-069 — a run whose card has no `steps` field, as every run started
/// before the update, is never refused.
#[test]
fn it_a_run_without_the_steps_field_is_never_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "r", "open", &[]);
    assert_eq!(ferrule(root, &REPRODUCE), "exit=0");
}
