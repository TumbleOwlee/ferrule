//! `ferrule guide`: topics cut to the run's card, project overrides, the
//! soundness check.

mod golden;

use std::path::Path;

use ferrule_core::artifacts::Artifact;
use golden::{Run, seed_card, seed_log, seed_set};

fn ferrule(root: &Path, cwd: &Path, args: &[&str]) -> String {
    Run::new(args)
        .env("CLAUDE_PROJECT_DIR", root)
        .env("FERRULE_NOW", "2026-10-05T09:00")
        .cwd(cwd)
        .text()
}

fn ok(root: &Path, args: &[&str]) -> String {
    let out = ferrule(root, root, args);
    assert!(out.ends_with("exit=0"), "{args:?}: {out}");
    out
}

/// GA-R-120 — `guide show` has no `--lane` flag.
#[test]
fn it_guide_show_has_no_lane_flag() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = ferrule(root, root, &["guide", "stages", "--lane", "full"]);
    assert!(out.ends_with("exit=2"), "{out}");
}

#[test]
fn it_guide_marks_the_cards_done_steps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "demo", "open", &["pr=34"]);

    let stages = ok(root, &["guide", "stages", "--slug", "demo"]);
    assert!(!stages.contains("lane"), "{stages}");
    let run_dir = root.join(".ferrule/runs/demo").display().to_string();
    assert!(stages.contains(&format!("`{run_dir}/plan.md`")), "{stages}");
    assert!(stages.contains("`ferrule pr push demo`"), "{stages}");

    let bare = ok(root, &["guide", "stages"]);
    assert!(bare.contains("`ferrule pr push <slug>`"), "{bare}");

    let gate4 = ok(root, &["guide", "gate4", "--slug", "demo"]);
    assert!(!gate4.contains("(done)"), "{gate4}");
    seed_log(root, "2026-10-05T09:00", "demo", &["pr=ready"]);
    let gate4 = ok(root, &["guide", "gate4", "--slug", "demo"]);
    assert!(
        gate4.contains("(done)\n- **Approved** → `ferrule gate approve demo gate4`"),
        "{gate4}"
    );
    assert!(!gate4.contains("(done)\n- **CI**"), "{gate4}");

    assert!(!gate4.starts_with("# "), "{gate4}");
    let one = ok(root, &["guide", "stages", "--section", "stage steps"]);
    assert!(one.starts_with("## Stage steps"), "{one}");
    assert!(!one.contains("## Stage rules"), "{one}");
    let missing = ferrule(root, root, &["guide", "stages", "--section", "Nope"]);
    assert!(
        missing
            .starts_with("guide=refused reason=unknown-section topic=stages section=Nope hint=pick a heading from the section= lines that follow\nsection=Stage rules\n"),
        "{missing}"
    );
    assert!(missing.ends_with("exit=1"), "{missing}");
}

#[test]
fn it_guide_reads_the_slug_and_stage_of_a_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let wt = root.join(".ferrule/worktrees/demo/src");
    std::fs::create_dir_all(&wt).unwrap();
    let out = ferrule(root, &wt, &["guide", "implementer", "--stage", "s2"]);
    assert!(out.ends_with("exit=0"), "{out}");
    assert!(
        out.contains("`ferrule spec next <PREFIX> --run demo`"),
        "{out}"
    );
    assert!(!out.contains("<slug>"), "{out}");
}

#[test]
fn it_guide_overrides_merge_by_heading() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let guide = root.join(".ferrule/guide");
    std::fs::create_dir_all(&guide).unwrap();
    std::fs::write(
        guide.join("implementer.md"),
        "## Checks\n\n- `cargo fmt --check`\n- `cargo test -p <crate>`\n",
    )
    .unwrap();
    let out = ok(root, &["guide", "implementer"]);
    assert!(
        out.contains("## Checks\n\n- `cargo fmt --check`\n"),
        "{out}"
    );
    assert!(!out.contains("the formatter, in check mode"), "{out}");
    assert!(out.contains("## Stage completion"), "the rest stays: {out}");

    let list = ok(root, &["guide", "--list"]);
    assert!(
        list.contains("implementer         Implementing a stage under TDD (project override)\n"),
        "{list}"
    );
}

#[test]
fn it_guide_check_flags_unknown_topics_and_bad_tags() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert_eq!(ok(root, &["guide", "--check"]), "guide-check=ok\nexit=0");
    let guide = root.join(".ferrule/guide");
    std::fs::create_dir_all(&guide).unwrap();
    std::fs::write(
        guide.join("deploy.md"),
        "# deploy — Shipping a release\n\nThen `ferrule guide show releases`, `ferrule guide show stages --section 'Nope'`.\n\n<!-- lane: fast -->\nx\n",
    )
    .unwrap();
    assert_eq!(
        ferrule(root, root, &["guide", "--check"]),
        "guide-check=fail topic=deploy names-unknown=releases hint=fix the name or add the topic\nguide-check=fail topic=deploy names-unknown=stages#Nope hint=add the heading to the topic or fix the reference\nguide-check=fail topic=deploy bad-tag=<!-- lane: fast --> hint=a tag is <!-- done: pr=ready -->\nexit=1"
    );
    assert!(
        ok(root, &["guide", "--list"])
            .contains("Project:\n  deploy              Shipping a release\n")
    );
    assert_eq!(
        ferrule(root, root, &["guide", "nosuch"]),
        "guide=refused reason=unknown topic=nosuch hint=`ferrule guide list` names the topics\nexit=1"
    );
    assert!(ferrule(root, root, &["guide"]).ends_with("exit=2"));
}

/// GA-R-004 — the last stage's approved stop commits and pushes before gate 4.
#[test]
fn it_stage_review_guide_pushes_before_gate4() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(
        root,
        &[
            "guide",
            "stage-review",
            "--slug",
            "demo",
            "--section",
            "Stage stop",
        ],
    );
    assert!(
        text.contains(
            "approved → `ferrule gate approve demo stage`, commit, `ferrule pr push demo`, gate 4"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "commits and pushes the stage, or its review fixes when it closes a batch, before gate 4, whether or not its stop is shown"
        ),
        "{text}"
    );
}

/// GA-E-018 — a plan-marked stage stops after its review even with nothing to decide.
#[test]
fn it_stage_review_guide_stops_a_plan_marked_stage() {
    says(
        "stage-review",
        &["A plan-marked stage stops after its review even with nothing to decide."],
    );
}

/// RU-R-073 — the live check runs after the last code stage is pushed and before the branch review.
#[test]
fn it_guides_run_the_live_check_before_the_branch_review() {
    says(
        "stage-review",
        &[
            "With `live-repo` on the run card:\n  1. The implementer commits the last code stage first.\n  2. `ferrule pr push demo`\n  3. The card stays `inreview`.\n  4. `ferrule run live-check demo start`\n  5. the live check\n  6. `ferrule run live-check demo end`\n  7. Then the branch review.",
            "`live-check=refused reason=open-stage` → commit and push the stage it names first.",
        ],
    );
    says(
        "gate3",
        &[
            "With `live-repo` set the live check runs before this review, after the last code stage is committed and pushed",
            "`ferrule run live-check demo start`, the live check, `ferrule run live-check demo end`",
        ],
    );
}

/// RU-R-072, RU-E-035 — gate 1 and resume run the preflight first and relay a refusal.
#[test]
fn it_guides_run_the_preflight_first() {
    says(
        "gate1",
        &[
            "1. Run `ferrule run preflight` first.\n   - `preflight=refused` → stop and relay its `hint=` to the user. No card is made.\n2. Then run `ferrule run init",
        ],
    );
    says(
        "resume",
        &["Then `ferrule run preflight`: `preflight=refused` → stop and relay its `hint=`."],
    );
}

/// GA-R-258 — the principles guide resumes the agent that skipped a step,
/// without a stop for the user.
#[test]
fn it_principles_guide_sends_a_skipped_step_back() {
    says(
        "principles",
        &[
            "**A skipped step goes back to its agent.** `reason=step` names the step, and the hint names who does it.",
            "Resume that agent, or do the step yourself when it is yours.",
            "Then repeat the refused command.",
            "The user gets no stop for it.",
        ],
    );
}

/// GA-R-262 — a question without a real reason goes back to its agent before
/// the render, which counts the answers `gate next` expects.
#[test]
fn it_question_guide_sends_a_question_back_before_the_render() {
    says(
        "question",
        &[
            "`grep -E '^## [0-9]+\\.|^Why you:'",
            "This is the one look into the file before the render.",
            "A question without a real `Why you:` → send it back before the render.",
            "rewrites `question.md` without it",
            "Always pass `--agent`, because the check of the answers reads it.",
            "the render logs `count=`. `ferrule gate next`, or `ferrule gate ready` for the architect, expects that many `(user)` lines",
        ],
    );
}

/// GA-R-266, GA-R-267 — `s0` takes a stop decision too, and a waived stop
/// skips the prompt only.
#[test]
fn it_stage_review_guide_passes_a_waived_stop() {
    says(
        "stage-review",
        &[
            "For `s0`, `ferrule stage stop` always answers `auto`. Run it too.",
            "Waived in advance by the user → skip the prompt, run `ferrule gate approve demo stage`, then commit and push.",
            "A waiver skips only the prompt. For `reason=verification` the by-hand check still runs and its outcome is reported.",
            "A general waiver never covers a `Needs user` item.",
        ],
    );
}

/// The topic as the full-lane run `demo` reads it.
fn topic(name: &str) -> String {
    let tmp = tempfile::tempdir().unwrap();
    seed_card(tmp.path(), "demo", "open", &[]);
    ok(tmp.path(), &["guide", "show", name, "--slug", "demo"])
}

fn says(name: &str, phrases: &[&str]) {
    let text = topic(name);
    for p in phrases {
        assert!(text.contains(p), "{name}: missing {p}\n{text}");
    }
}

/// The top-level bullet of `text` that holds `needle`, with its sub-items.
fn bullet<'a>(text: &'a str, needle: &str) -> &'a str {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("no {needle}: {text}"));
    let rest = &text[text[..at].rfind("\n- ").map_or(0, |i| i + 1)..];
    let end = rest
        .match_indices('\n')
        .find(|(i, _)| !rest[i + 1..].starts_with(' '))
        .map_or(rest.len(), |(i, _)| i);
    &rest[..end]
}

/// GA-R-069 — the planner's stage table carries a tier and a risk per stage.
#[test]
fn it_planner_guide_proposes_a_tier_per_stage() {
    says(
        "planner",
        &[
            "| Stage | Title | Files | Blocked by | Tier | Risk |",
            "`Tier` is `own`, `batched` or `skipped`",
            "A stage with a risk is never `skipped`. A stage marked `Stop` is `own`.",
        ],
    );
}

/// GA-R-075 — a batched stage without a stop is committed and pushed, its card stays inreview.
#[test]
fn it_stages_guide_commits_a_batched_stage_without_a_stop() {
    says(
        "stages",
        &[
            "**`review=batch stages=s<a>,s<b>`**:\n1. Settle open questions (below).\n2. Resume the implementer to commit.\n3. `ferrule pr push demo`\n4. The card stays `inreview`.",
        ],
    );
}

/// GA-R-088 — a skipped or unbatched stage runs through: commit, push, done, next stage.
#[test]
fn it_stages_guide_runs_a_skipped_stage_through() {
    says(
        "stages",
        &[
            "**`review=none`** → no review, no stop:\n1. Settle open questions (below).\n2. Resume the implementer to commit.\n3. `ferrule pr push demo`\n4. Card → `done`, then the next stage.",
        ],
    );
}

/// GA-R-104, GA-R-105 — the implementer batches open questions before `inreview`.
#[test]
fn it_implementer_guide_batches_questions_before_review() {
    says(
        "implementer",
        &[
            "Collect your open questions as you work and ask them in one batch before `status=inreview`. Ask at once only when you are blocked: the stage cannot go on until the answer comes.",
        ],
    );
}

/// GA-R-075, GA-R-088 — open implementer questions stop once before a batched or skipped commit.
#[test]
fn it_stages_guide_asks_before_a_batched_or_skipped_commit() {
    says(
        "stages",
        &["Open implementer questions → one question stop before the commit"],
    );
}

/// GA-R-131 — the stages guide reruns the tier after question answers.
#[test]
fn it_stages_guide_retiers_after_answers() {
    says("stages", &["again, then `ferrule stage tier"]);
}

/// The spec-changes guide names the review a spec change promotes a stage to.
#[test]
fn it_spec_changes_guide_names_the_promoted_review() {
    says(
        "spec-changes",
        &["its own review, or the batch review that covers it"],
    );
}

/// GA-R-106, GA-R-110 — first-pass `Needs user` items reach the user before any fix round.
#[test]
fn it_stage_review_guide_relays_needs_user_after_the_first_pass() {
    says(
        "stage-review",
        &[
            "First-pass `Needs user` items → relayed to the user at once, as a question batch, before any fix round. Each answer is appended to `decisions.md` as a `(user)` line.",
        ],
    );
}

/// GA-R-107, GA-R-108 — a code-changing answer is committed first and rechecked on its diff only.
#[test]
fn it_stage_review_guide_rechecks_only_a_code_changing_answer() {
    says(
        "stage-review",
        &[
            "An answer that changes code:\n  1. The implementer commits the reviewed stage first.\n  2. Then it applies the answer.\n  3. The same reviewer's follow-up pass reads only the diff from that commit (`recheck <sha>`).",
            "An answer that changes no code → no review rerun",
        ],
    );
}

/// GA-R-109 — a spec change logged `origin=user` counts as kept.
#[test]
fn it_reviewer_guide_keeps_user_spec_changes() {
    says(
        "reviewer",
        &["A change logged `origin=user` counts as kept: listed, never a `Needs user` item."],
    );
    says(
        "spec-changes",
        &["- **origin=user** → kept: the user asked for it. No `Needs user` item."],
    );
}

/// GA-R-110, GA-R-107 — a settled item is never raised again; a recheck reads only its diff.
#[test]
fn it_reviewer_guide_never_reraises_a_settled_item() {
    says(
        "reviewer",
        &[
            "Never re-raise an item a `(user)` line of `decisions.md` settles.\n\n- Resumed with `recheck <sha>`: read only `ferrule run diff demo --base <sha>` and `ferrule run diff demo --uncommitted` (the applied answer is uncommitted) and review that change alone.",
        ],
    );
}

/// GA-R-108, GA-R-110 — answers that change no code settle the verdict without a review.
#[test]
fn it_reviewer_guide_settles_answered_items_without_review() {
    says(
        "reviewer",
        &[
            "Resumed with `settle` and the user's answers: re-read nothing, review nothing.\n  1. Rewrite `review.verdict.md` with each answered item moved off `Needs user`",
        ],
    );
    says(
        "stage-review",
        &["resume the same reviewer with the answers to settle the verdict"],
    );
}

/// GA-R-076 — a batch's review fixes are committed once, on the last stage's card.
#[test]
fn it_stage_review_guide_commits_batch_fixes_once() {
    says(
        "stage-review",
        &["A batch's fixes are committed once, when clean, on the last stage's card, and pushed"],
    );
}

/// GA-R-077 — minors are fixed by the stage's implementer before its commit.
#[test]
fn it_minors_are_fixed_before_the_commit() {
    says("verify", &["that stage's implementer fixes every one"]);
    says(
        "implementer",
        &["Minors in your brief are fixed before the commit"],
    );
    says(
        "reviewer",
        &["always `fixed before commit`, by that stage's implementer"],
    );
    says("stage-review", &["no review after the fix"]);
}

/// GA-R-078 — gate 3 reviews the branch whatever the tiers.
#[test]
fn it_gate3_guide_always_reviews_the_branch() {
    says(
        "gate3",
        &["Always a whole-branch review, whatever the stage tiers"],
    );
}

/// GA-R-079 — each pass of the branch review is a fresh reviewer.
#[test]
fn it_gate3_guide_takes_a_fresh_reviewer_per_pass() {
    says("gate3", &["each pass a fresh reviewer"]);
    says("stage-review", &["each pass a fresh reviewer"]);
}

/// GA-R-080 — a batch scope reads every listed stage from the commit before the first.
#[test]
fn it_reviewer_guide_batch_scope_reads_every_stage() {
    says(
        "reviewer",
        &[
            "`batch s<a>,s<b>`: base = the commit before `s<a>`. The review reads the commits of every listed stage and the uncommitted fixes",
        ],
    );
}

/// GA-R-085 — the implementer reruns no suite the workflow runs.
#[test]
fn it_implementer_guide_reruns_no_workflow_suite() {
    says(
        "implementer",
        &[
            "Run a suite only to see a failure the workflow reported go green, never again before your answer",
        ],
    );
}

/// GA-R-092 — stage and batch review status lines carry the blocker and minor counts.
#[test]
fn it_reviewer_status_line_reports_blockers_and_minors() {
    says(
        "reviewer",
        &["count=<blockers+majors> blockers=<n> user=<Needs user items> minors=<n>"],
    );
}

/// GA-R-094 — the branch scope's status line carries the minor count.
#[test]
fn it_reviewer_branch_status_line_reports_minors() {
    says(
        "reviewer",
        &[
            "`minors=<n>` (the lines under `Minors`, 0 for none) on `stage`, `batch` and `branch` scopes",
        ],
    );
}

/// GA-R-138 — the plan scopes' clean and count=0 status lines carry the minor count.
#[test]
fn it_reviewer_plan_status_line_reports_minors() {
    says(
        "reviewer-plan",
        &[
            "The `plan` and `plan from s<n>` scopes put `minors=<n>` on their `clean` and `count=0` status lines too",
        ],
    );
}

/// GA-R-082, GA-R-083, GA-R-084 — the guides call each check level where it applies.
#[test]
fn it_guides_call_each_check_level() {
    says(
        "stages",
        &["`ferrule ci gauntlet demo --level push --stage s<n>`"],
    );
    says(
        "stage-review",
        &["`ferrule ci gauntlet demo --level review`"],
    );
    says("gate3", &["`ferrule ci gauntlet demo` (the full level"]);
}

/// GA-R-115 — the guides say a stage that commits before any review also gets
/// the review-level steps at its checks.
#[test]
fn it_guides_widen_checks_before_an_unreviewed_commit() {
    says(
        "stages",
        &[
            "For a batched or skipped stage it also runs the review-level steps over the crates its diff touches.",
        ],
    );
    says(
        "implementer",
        &["also clippy and your changed packages' tests when the stage commits before any review"],
    );
    says(
        "verify",
        &["with the review-level steps for a stage that commits before any review"],
    );
}

/// GW-R-036 — an adopted commit takes the stage checks, its tier and its review point.
#[test]
fn it_blocked_guide_routes_an_adopted_commit_through_its_tier() {
    says(
        "blocked",
        &[
            "The adopted commit then takes the stage checks, `ferrule stage tier` and its review point like any commit",
        ],
    );
}

/// GW-R-014, GW-R-016 — a diverged push refusal goes to the blocked stop with both heads, never to a re-plan.
#[test]
fn it_stages_guide_sends_a_diverged_refusal_to_the_blocked_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "stages", "--slug", "demo"]);
    let line = text
        .lines()
        .find(|l| l.contains("reason=diverged local=<sha> remote=<sha>"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("ferrule guide show blocked"), "{line}");
    assert!(!line.contains("guide show replan"), "{line}");
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "--local <sha> --remote <sha>");
    assert!(
        bullet.contains("ferrule prompt render demo blocked"),
        "{bullet}"
    );
    assert!(!bullet.contains("guide show replan"), "{bullet}");
    assert!(bullet.contains("rebase through ferrule"), "{bullet}");
    assert!(bullet.contains("merge through ferrule"), "{bullet}");
    assert!(bullet.contains("resolve it outside ferrule"), "{bullet}");
    assert!(bullet.contains("never force-push by hand"), "{bullet}");
}

/// GW-R-016, GW-R-152, GW-R-155 — the blocked stop's `1: a` rebases, `1: b` merges the remote head, `1: c` pushes again, `1: d` halts the run.
#[test]
fn it_blocked_guide_rebases_or_pushes_again_after_a_divergence() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "--local <sha> --remote <sha>");
    assert!(
        bullet.contains("`1: a` → `ferrule run rebase demo --onto <remote>`"),
        "{bullet}"
    );
    assert!(
        bullet.contains("`1: b` → `ferrule run merge demo --base <remote>`"),
        "{bullet}"
    );
    assert!(
        bullet.contains("`1: c` → `ferrule pr push demo` again"),
        "{bullet}"
    );
    assert!(bullet.contains("`1: d` → the run halts"), "{bullet}");
}

/// GW-R-082 — a sha push refusal goes to the sha stop with the refusal's `mismatch=`, never to a re-plan.
#[test]
fn it_stages_guide_sends_a_sha_refusal_to_the_sha_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "stages", "--slug", "demo"]);
    let line = text
        .lines()
        .find(|l| l.contains("reason=sha mismatch=<why>"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("ferrule guide show blocked"), "{line}");
    assert!(line.contains("never a re-plan"), "{line}");
    assert!(!line.contains("guide show replan"), "{line}");
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "--mismatch <why>");
    assert!(bullet.starts_with("- A sha push refusal"), "{bullet}");
    assert!(
        bullet.contains("ferrule prompt render demo blocked"),
        "{bullet}"
    );
    assert!(!bullet.contains("guide show replan"), "{bullet}");
}

/// GW-R-090, GW-R-091, S4 — the sha stop's `1: a` continues with the first uncommitted stage and pushes after its commit, `1: b` pushes again, `1: c` halts the run.
#[test]
fn it_blocked_guide_continues_or_pushes_again_after_a_sha_refusal() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "--mismatch <why>");
    assert!(bullet.starts_with("- A sha push refusal"), "{bullet}");
    assert!(bullet.contains("`1: a` →"), "{bullet}");
    assert!(
        bullet.contains("first stage in plan order whose card has no `commit=`"),
        "{bullet}"
    );
    assert!(
        bullet.contains("`ferrule pr push demo` after its commit"),
        "{bullet}"
    );
    assert!(
        bullet.contains("`1: b` → `ferrule pr push demo` again"),
        "{bullet}"
    );
    assert!(
        bullet.contains("the same refusal returning to the same stop"),
        "{bullet}"
    );
    assert!(bullet.contains("`1: c` → the run halts"), "{bullet}");
}

/// GW-R-058 — a rebase conflict goes to the implementer of the newest committed stage.
#[test]
fn it_blocked_guide_sends_a_rebase_conflict_to_the_implementer() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = text
        .lines()
        .find(|l| l.contains("`rebase=conflict paths=<n>`"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(bullet.contains("newest"), "{bullet}");
    assert!(bullet.contains("commit="), "{bullet}");
    assert!(bullet.contains("status=rebased"), "{bullet}");
}

/// GW-R-060 — `status=rebased` reruns the rebase command, then pushes.
#[test]
fn it_blocked_guide_reruns_the_rebase_after_status_rebased() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = text
        .lines()
        .find(|l| l.contains("`status=rebased` →"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        bullet.contains("the same `ferrule run rebase demo` again, with the same base"),
        "{bullet}"
    );
    assert!(bullet.contains("`ferrule pr push demo`"), "{bullet}");
    assert!(bullet.contains("rebase=refused"), "{bullet}");
}

/// GW-R-147 — a merge conflict goes to the implementer of the newest committed stage.
#[test]
fn it_blocked_guide_sends_a_merge_conflict_to_the_implementer() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = text
        .lines()
        .find(|l| l.contains("`merge=conflict paths=<n>`"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(bullet.contains("newest on the run's cards"), "{bullet}");
    assert!(bullet.contains("status=merged"), "{bullet}");
}

/// GW-R-150 — `status=merged` reruns the merge command, then pushes.
#[test]
fn it_blocked_guide_reruns_the_merge_after_status_merged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = text
        .lines()
        .find(|l| l.contains("`status=merged` →"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        bullet.contains("`ferrule run merge demo` again"),
        "{bullet}"
    );
    assert!(bullet.contains("`ferrule pr push demo`"), "{bullet}");
    assert!(bullet.contains("merge=refused"), "{bullet}");
}

/// GW-R-148 — the implementer resolves a merge conflict without concluding it and ends on `status=merged`.
#[test]
fn it_implementer_guide_resolves_a_merge_without_concluding_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = ok(
        root,
        &[
            "guide",
            "show",
            "implementer-resume",
            "--slug",
            "demo",
            "--section",
            "Merge conflict",
        ],
    );
    assert!(section.contains("--diff-filter=U"), "{section}");
    assert!(section.contains("status=merged"), "{section}");
    assert!(!section.contains("git commit"), "{section}");
    assert!(!section.contains("git merge --continue"), "{section}");
}

/// GW-R-153 — both review guides take the newest merge head as a stage's base.
#[test]
fn it_review_guides_take_the_merge_head_as_the_stage_base() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let review = ok(root, &["guide", "show", "stage-review", "--slug", "demo"]);
    let line = review
        .lines()
        .find(|l| l.contains("base = the previous stage's commit"))
        .unwrap_or_else(|| panic!("{review}"));
    assert!(line.contains("newest `merge=` head"), "{line}");
    let reviewer = ok(root, &["guide", "show", "reviewer", "--slug", "demo"]);
    let line = reviewer
        .lines()
        .find(|l| l.contains("base = previous stage's commit"))
        .unwrap_or_else(|| panic!("{reviewer}"));
    assert!(line.contains("newest `merge=` head"), "{line}");
}

/// GW-R-059 — the implementer resolves only the conflicted files and ends on `status=rebased`.
#[test]
fn it_implementer_guide_resolves_only_the_conflicted_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = ok(
        root,
        &[
            "guide",
            "show",
            "implementer-resume",
            "--slug",
            "demo",
            "--section",
            "Rebase conflict",
        ],
    );
    assert!(section.contains("--diff-filter=U"), "{section}");
    assert!(
        section.contains("GIT_EDITOR=true git rebase --continue"),
        "{section}"
    );
    assert!(section.contains("status=rebased"), "{section}");
}

/// GW-R-052 — a run whose PR conflicts with its base is rebased through ferrule.
#[test]
fn it_resume_guide_rebases_a_pr_conflicting_with_its_base() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "resume", "--slug", "demo"]);
    let line = text
        .lines()
        .find(|l| l.contains("conflicts with its base"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("`ferrule run rebase demo`"), "{line}");
    assert!(line.contains("`ferrule run merge demo`"), "{line}");
    assert!(line.contains("`ferrule pr push demo`"), "{line}");
}

/// GW-R-020 — resume names a diverged row and resolves it by rebase or outside ferrule.
#[test]
fn it_resume_guide_resolves_a_diverged_row_outside_ferrule() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "resume", "--slug", "demo"]);
    let row = text
        .lines()
        .find(|l| l.contains("`diverged <b> local=<sha> remote=<sha>`"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(row.contains("outside ferrule"), "{row}");
    assert!(
        row.contains("`ferrule run rebase demo --onto <remote>`"),
        "{row}"
    );
    assert!(
        row.contains("`ferrule run merge demo --base <remote>`"),
        "{row}"
    );
    assert!(row.contains("never by a force-push by hand"), "{row}");
}

/// GA-R-008, GA-R-009, GA-R-010 — the branch review reads an uncommitted last stage and its spec changes.
#[test]
fn it_reviewer_guide_reads_the_uncommitted_stage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = |name| {
        ok(
            root,
            &["guide", "reviewer", "--slug", "demo", "--section", name],
        )
    };
    let scope = section("Scope");
    assert!(
        scope.contains(
            "`ferrule run diff demo --base <base>` and `ferrule run diff demo --uncommitted`"
        ),
        "{scope}"
    );
    assert!(scope.contains("Read every `??` path whole"), "{scope}");
    let specs = section("Spec changes");
    assert!(
        specs.contains("`ferrule run diff demo --uncommitted --specs`"),
        "{specs}"
    );
    assert!(specs.contains("a `??` path under `docs/specs/`"), "{specs}");
}

/// GA-R-011, GA-R-012, GA-R-013 — the per-stage review reads its uncommitted stage and its spec changes.
#[test]
fn it_reviewer_guide_reads_the_uncommitted_stage_in_stage_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = |name| {
        ok(
            root,
            &["guide", "reviewer", "--slug", "demo", "--section", name],
        )
    };
    let scope = section("Scope");
    let at = scope
        .find("**Scope `stage s<n>` or `branch`:**")
        .expect("the stage scope's paragraph");
    let line = scope[at..].split("\n\n").next().unwrap_or_default();
    assert!(
        line.contains(
            "`ferrule run diff demo --base <base>` and `ferrule run diff demo --uncommitted`"
        ),
        "{line}"
    );
    assert!(line.contains("Read every `??` path whole"), "{line}");
    let specs = section("Spec changes");
    assert!(
        specs.contains(
            "Scopes `stage s<n>`, `batch` and `branch` also read `ferrule run diff demo --uncommitted --specs`"
        ),
        "{specs}"
    );
}

/// GA-R-014 — the review's read of the spec rules succeeds on the shipped README.
#[test]
fn it_reviewer_guide_reads_only_sections_the_shipped_readme_has() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    std::fs::create_dir_all(root.join("docs/specs")).unwrap();
    std::fs::write(
        root.join("docs/specs/README.md"),
        include_str!("../../core/install/specs-readme.md"),
    )
    .unwrap();
    let rules = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Project rules",
        ],
    );
    assert!(
        rules.contains("`ferrule file section 'Rules for writing specs' docs/specs/README.md`"),
        "{rules}"
    );
    assert!(
        !rules.contains("Requirements intentionally not unit-tested"),
        "{rules}"
    );
    let read = ok(
        root,
        &[
            "file",
            "section",
            "Rules for writing specs",
            "docs/specs/README.md",
        ],
    );
    assert!(read.contains("**Requirements are testable.**"), "{read}");
}

/// GA-R-015, GA-R-017, GA-R-018, GA-R-019, GA-R-064 — each guide states the rules its agent works or reviews by.
#[test]
fn it_guides_state_the_tdd_and_standards_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let tdd = ok(
        root,
        &["guide", "implementer", "--slug", "demo", "--section", "TDD"],
    );
    assert!(tdd.contains("1. Write the stage's tests first.\n2. Once each test compiles (with a stub of the code under test where needed), record its failure with `ferrule stage red demo <test>`. The command runs the test and logs the named test's failure."), "{tdd}");
    assert!(
        tdd.contains("3. Write the code until the tests pass, then log `green`."),
        "{tdd}"
    );
    assert!(
        tdd.contains(
            "- Never change a test or a spec entry to pass when the code is what is wrong."
        ),
        "{tdd}"
    );
    assert!(tdd.contains("- A test that passes from the start pins existing behavior. Mark it with `ferrule stage pins demo <test> -- <what it pins>`."), "{tdd}");
    assert!(tdd.contains("For a test command declaring its test files and declaration pattern, `ferrule stage commit` refuses:\n- a new test without a proof → `reason=test-unproven`\n- a removed or rewritten test without `--replaced <old>=<new>` → `reason=test-unreplaced`\n\nA rewritten test may name itself and then needs a proof."), "{tdd}");
    let axes = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Axes, reported separately",
        ],
    );
    assert!(!axes.contains("TDD honesty"), "{axes}");
    assert!(!axes.contains("test-red"), "{axes}");
    for topic in ["reviewer", "reviewer-plan"] {
        let whole = ok(root, &["guide", topic, "--slug", "demo"]);
        assert!(!whole.contains("TDD honesty"), "{topic}: {whole}");
    }
    assert!(
        axes.contains("every rule `AGENTS.md` states, under any heading"),
        "{axes}"
    );
    assert!(!axes.contains("## Conventions — code"), "{axes}");
    assert!(
        axes.contains("a comment rule the project states sets its own severity, otherwise a minor"),
        "{axes}"
    );
}

/// GA-R-020 — the agent guides name no category of rule.
#[test]
fn it_agent_guides_take_the_rules_agents_md_states() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let rules = |topic| {
        ok(
            root,
            &[
                "guide",
                topic,
                "--slug",
                "demo",
                "--section",
                "Project rules",
            ],
        )
    };
    for topic in ["author", "architect", "planner", "implementer"] {
        let text = rules(topic);
        assert!(
            text.contains("The rules it states bind you here."),
            "{text}"
        );
        assert!(!text.contains("rules on the spec"), "{text}");
    }
    let text = rules("reviewer");
    assert!(
        text.contains("The Standards axis is checked against the rules it states."),
        "{text}"
    );
    assert!(!text.contains("rules on the spec"), "{text}");
}

/// GA-R-023, GA-R-024, GA-R-025, GA-R-027, GA-R-028 — each guide states what its own reader needs.
#[test]
fn it_guides_state_what_their_reader_needs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let guide = |topic| ok(root, &["guide", topic, "--slug", "demo"]);
    let principles = guide("principles");
    assert!(principles.contains("**A non-behavior change, a change that needs no observable behavior to change, skips gate 1**"), "{principles}");
    for topic in ["author", "architect", "planner"] {
        let text = guide(topic);
        assert!(
            text.contains("`R<n>` for a requirement, `E<n>` for an edge case, each series from 1"),
            "{topic}"
        );
    }
    let implementer = guide("implementer");
    assert!(
        implementer.contains("A stage's `files` list is advisory: a file outside it is noted on the card by `ferrule stage commit`."),
        "{implementer}"
    );
    let author = guide("author");
    assert!(
        author.contains("`ferrule issue view <n>`: the body, then one line per comment"),
        "{author}"
    );
    let planner = guide("planner");
    assert!(
        planner.contains("split so each entry holds one rule"),
        "{planner}"
    );
}

/// GA-R-031 — every agent that asks states the question batch itself, in the same text.
#[test]
fn it_asking_agents_state_the_question_batch() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = |topic| {
        ok(
            root,
            &["guide", topic, "--slug", "demo", "--section", "Questions"],
        )
    };
    let body = |text: &str| {
        text.lines()
            .filter(|line| !line.starts_with("Title line of ") && !line.starts_with("exit="))
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_owned()
    };
    let author = section("author");
    for needle in [
        "Collect every decision you can state without knowing another's answer into one file.",
        "One block per decision:",
        "## 1. <decision, one line, as a question>",
        "`Why you:` is mandatory.",
    ] {
        assert!(author.contains(needle), "{author}");
    }
    for (topic, title) in [
        ("architect", "architecture"),
        ("planner", "gate 2"),
        ("implementer", "s<n>"),
    ] {
        let text = section(topic);
        assert!(
            text.contains(&format!("# demo — questions ({title})")),
            "{text}"
        );
        for needle in [
            "Collect every decision you can state without knowing another's answer into one file.",
            "One block per decision:",
            "`Why you:` is mandatory.",
        ] {
            assert!(text.contains(needle), "{topic}: {needle}");
        }
        assert_eq!(body(&text), body(&author), "{topic}");
    }
}

/// GA-R-032 — the plan review states the title rules it checks.
#[test]
fn it_plan_review_states_the_stage_title_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "reviewer-plan", "--slug", "demo"]);
    assert!(text.contains("- every stage title:\n  - is imperative, verb first\n  - has ≤ 3 words and ≤ 20 characters\n  - has letters, digits, hyphens and spaces only\n  - is unique within the plan\n  - has no stage id\n"), "{text}");
    assert!(
        text.contains("`s0`, when present, is always `Land spec`"),
        "{text}"
    );
}

/// GA-R-033 — the follow-up pass names a topic a reader can open.
#[test]
fn it_reviewer_follow_up_names_the_plan_checks_topic() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Follow-up pass",
        ],
    );
    assert!(
        text.contains("every check of `ferrule guide show reviewer-plan`"),
        "{text}"
    );
    assert!(!text.contains("fe-reviewer-plan.md"), "{text}");
}

/// GA-R-034, GA-R-035 — the implementer and its review get the same ID citation rule.
#[test]
fn it_implementer_and_reviewer_state_the_id_citation_rule() {
    const RULE: &str = "test's doc comment lists every requirement or edge-case ID its assertions directly verify, and only those. The IDs stand before the summary (`/// AB-R-012, AB-R-157 — …`).";
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let tdd = ok(
        root,
        &["guide", "implementer", "--slug", "demo", "--section", "TDD"],
    );
    assert!(tdd.contains(RULE), "{tdd}");
    let axes = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Axes, reported separately",
        ],
    );
    assert!(axes.contains(RULE), "{axes}");
    assert!(!axes.contains("ID citation placement"), "{axes}");
}

/// GA-R-036 — the implementer reads the rules that bind a spec change.
#[test]
fn it_implementer_reads_the_spec_rules_before_a_spec_change() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(
        root,
        &[
            "guide",
            "implementer",
            "--slug",
            "demo",
            "--section",
            "Spec changes",
        ],
    );
    assert!(text.contains("Before a spec change, read the rules that bind the text: `ferrule file section 'Rules for writing specs' docs/specs/README.md`"), "{text}");
}

/// GA-R-060, GA-R-061 — the planner and re-plan guides read the rules that bind a spec edit first.
#[test]
fn it_planner_guides_read_the_spec_rules_before_a_spec_edit() {
    const READ: &str = "Before you edit an entry, read the rules that bind the text: `ferrule file section 'Rules for writing specs' docs/specs/README.md`.";
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    for guide in ["planner", "planner-replan"] {
        let text = ok(
            root,
            &[
                "guide",
                guide,
                "--slug",
                "demo",
                "--section",
                "Interview before drafting",
            ],
        );
        let read = text.find(READ).unwrap_or_else(|| panic!("{guide}: {text}"));
        let edit = text
            .find("edit `spec-diff.md` in place")
            .unwrap_or_else(|| panic!("{guide}: {text}"));
        assert!(read < edit, "{guide}: {text}");
    }
}

/// GA-R-037 — the bootstrap suggests only the override that keeps the guide's text.
#[test]
fn it_bootstrap_suggests_no_project_rules_override() {
    let skill = include_str!("../../core/install/claude/skills/fe-bootstrap.md");
    assert!(!skill.contains("## Project rules"), "{skill}");
    assert!(skill.contains("with a `## Checks` section"), "{skill}");
}

/// GA-R-038 — the re-plan guide states the question format itself.
#[test]
fn it_replan_guide_states_the_question_format() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "planner-replan", "--slug", "demo"]);
    for needle in [
        "# demo — questions (gate 2)",
        "One block per decision:",
        "`Why you:` is mandatory.",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    assert!(!text.contains("ferrule guide show planner"), "{text}");
}

/// GA-R-196, GA-R-197, GA-R-198 — the re-plan guide states the removal-only re-plan, its gate 3 step and that a card is never moved to drop a stage.
#[test]
fn it_replan_guide_states_removal_only_replans() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "replan", "--slug", "demo"]);
    for needle in [
        "only drops stages ends its stage table before `from`",
        "is approved the same way",
        "stages=0",
        "spawn no implementer",
        "the next step is gate 3's branch review",
        "never by moving its card",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
}

/// GW-R-006, S2 — the implementer guide blocks a clean-worktree nothing-staged refusal with `head=` and an `--adopt` suggestion.
#[test]
fn it_implementer_guide_blocks_a_clean_nothing_staged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(
        root,
        &[
            "guide",
            "implementer",
            "--slug",
            "demo",
            "--section",
            "Ask or stop — never improvise",
        ],
    );
    assert!(
        text.contains("`commit=refused reason=nothing-staged` on a clean worktree"),
        "{text}"
    );
    assert!(text.contains("`head=<sha>` in the reason"), "{text}");
    assert!(text.contains("--adopt <sha>"), "{text}");
    assert!(!text.contains("reason=files"), "{text}");
    assert!(text.contains("`reason=merge`"), "{text}");
    assert!(text.contains("`reason=unlogged`"), "{text}");
    assert!(text.contains("`reason=no-merge-base`"), "{text}");
}

/// GW-R-038, S2 — a blocked reason that suggests `--adopt` takes the blocked stop, and `1: a` adopts.
#[test]
fn it_blocked_guide_routes_an_adopt_suggestion_to_the_blocked_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let section = ok(
        root,
        &[
            "guide",
            "blocked",
            "--slug",
            "demo",
            "--section",
            "Question and blocked stage",
        ],
    );
    let line = section
        .lines()
        .find(|l| l.contains("--adopt"))
        .unwrap_or_else(|| panic!("{section}"));
    assert!(line.contains("1: a"), "{line}");
    assert!(!line.contains("guide show replan"), "{line}");
}

/// RU-R-008, RU-R-009, RU-R-010 — the cleanup guide states the CI exemptions
/// beside the epic's, the issue refusals and the closing notices.
#[test]
fn it_cleanup_guide_states_exemptions_and_notices() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "cleanup", "--slug", "demo"]);
    for want in [
        "Done · demo · issue #<n> · cleaned up · archived",
        "Done · demo · issue <KEY> · cleaned up · archived",
        "Done · demo · cleaned up · archived",
        "issue-waived",
        "request run",
        "an epic",
        "without a PR whose issue is not open",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

/// RU-R-066, GA-R-259 — the cleanup guide states the waived notice and does not
/// repeat what the `no-ci` refusal's hint prints.
#[test]
fn it_cleanup_guide_states_the_ci_waiver() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "cleanup", "--slug", "demo"]);
    for want in [
        "Done · demo · PR #<pr> ready · CI waived · cleaned up · archived",
        "no-ci",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert!(
        !text.contains("also lets through a PR run with no ci= line"),
        "{text}"
    );
}

/// S4, RU-R-068 — the gate 4 guide has the workflow tell the user when checks
/// never arrive and log `ci-waived` only on the user's word.
#[test]
fn it_gate4_guide_waives_missing_checks_on_the_users_word() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "gate4", "--slug", "demo"]);
    let from = text
        .find("reason=no-checks")
        .unwrap_or_else(|| panic!("no no-checks bullet: {text}"));
    let to = text[from..]
        .find("\n  - ")
        .unwrap_or_else(|| panic!("no bullet after no-checks: {text}"));
    let bullet = &text[from..from + to];
    for want in [
        "after retries",
        "tell the user",
        "On the user's word only",
        "ferrule board log demo ci-waived -- <why>",
    ] {
        assert!(bullet.contains(want), "{want}: {bullet}");
    }
}

/// RU-R-112, RU-R-113, RU-R-114 — the gate 4 guide has the workflow wait
/// again for running checks, move no card, and log `ci-waived` only on the
/// user's word.
#[test]
fn it_gate4_guide_waits_again_for_running_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "gate4", "--slug", "demo"]);
    let from = text
        .find("reason=running")
        .unwrap_or_else(|| panic!("no running bullet: {text}"));
    let to = text[from..]
        .find("\n  - ")
        .unwrap_or_else(|| panic!("no bullet after running: {text}"));
    let bullet = &text[from..from + to];
    for want in [
        "No stage card moves",
        "ferrule ci wait demo",
        "tell the user",
        "On the user's word only",
        "ferrule board log demo ci-waived -- <why>",
    ] {
        assert!(bullet.contains(want), "{want}: {bullet}");
    }
}

/// RU-R-056, RU-R-057, RU-R-058 — the cleanup guide names abandon, its
/// confirmation on the user's word and its two notices.
#[test]
fn it_cleanup_guide_names_abandon_and_its_notices() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "cleanup", "--slug", "demo"]);
    for want in [
        "ferrule run abandon demo",
        "ferrule run abandon demo --confirm",
        "only on the user's word",
        "Abandoned · demo · issue #<n> open · archived",
        "Abandoned · demo · issue <KEY> open · archived",
        "Abandoned · demo · archived",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

/// The principles guide names both endings of a run: a ready PR
/// with green CI, or cleanup of a run without a PR under its CI exemption.
#[test]
fn it_principles_guide_names_the_run_without_a_pr_ending() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let principles = ok(root, &["guide", "principles", "--slug", "demo"]);
    assert!(
        principles.contains("a run without a PR ends at `ferrule run cleanup`"),
        "{principles}"
    );
}

/// GA-R-044, GA-R-111 — each guide that records decisions states the line shape and its rules.
#[test]
fn it_guides_state_the_decision_line_shape() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    for topic in ["author", "architect", "planner", "implementer"] {
        let text = ok(
            root,
            &[
                "guide",
                topic,
                "--slug",
                "demo",
                "--section",
                "Decision lines",
            ],
        );
        for needle in [
            "- <choice> (<user | chosen>) [",
            "Append only",
            "A reversal line's why starts `supersedes \"<earlier choice>\"`",
        ] {
            assert!(text.contains(needle), "{topic}: {text}");
        }
        assert!(!text.contains("{run_dir}"), "{topic}: {text}");
    }
}

/// GA-R-048, GA-R-049 — the `decisions` topic no longer ships.
#[test]
fn it_guide_decisions_topic_is_gone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let out = ferrule(root, root, &["guide", "show", "decisions"]);
    assert!(!out.ends_with("exit=0"), "{out}");
    assert!(
        out.contains("guide=refused reason=unknown topic=decisions"),
        "{out}"
    );
    let list = ok(root, &["guide", "list"]);
    assert!(
        !list
            .lines()
            .any(|l| l.split_whitespace().next() == Some("decisions")),
        "{list}"
    );
}

/// GA-E-002 — an override of a section holding shared text changes that guide only.
#[test]
fn it_guide_override_of_shared_text_stays_in_that_guide() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let guide = root.join(".ferrule/guide");
    std::fs::create_dir_all(&guide).unwrap();
    std::fs::write(guide.join("planner.md"), "## Decision lines\n\nmine\n").unwrap();
    let planner = ok(root, &["guide", "planner", "--slug", "demo"]);
    assert!(
        planner.contains("mine") && !planner.contains("Append only"),
        "{planner}"
    );
    let author = ok(root, &["guide", "author", "--slug", "demo"]);
    assert!(author.contains("Append only"), "{author}");
}

/// GA-E-003 — a project's own `decisions` file is a project topic.
#[test]
fn it_project_decisions_file_is_a_project_topic() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let guide = root.join(".ferrule/guide");
    std::fs::create_dir_all(&guide).unwrap();
    std::fs::write(guide.join("decisions.md"), "# decisions — ours\n\nbody\n").unwrap();
    let list = ok(root, &["guide", "list"]);
    let (_, project) = list.split_once("Project:").expect("a Project heading");
    assert!(project.contains("decisions"), "{list}");
    let shown = ok(root, &["guide", "show", "decisions"]);
    assert!(shown.contains("body"), "{shown}");
}

/// GA-R-045 — a job guide cites no other guide.
#[test]
fn it_job_guides_cite_no_other_guide() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    for topic in [
        "author-late",
        "architect-epic",
        "planner-replan",
        "reviewer-plan",
        "architect-draft",
    ] {
        let text = ok(root, &["guide", topic, "--slug", "demo"]);
        assert!(!text.contains("ferrule guide show "), "{topic}: {text}");
    }
}

/// GA-R-046, GA-R-052, GA-R-053, GA-R-054 — a job guide states what its job needs, read alone.
#[test]
fn it_job_guides_state_what_their_job_needs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let shape = "- <choice> (<user | chosen>) [";
    let mut missing = Vec::new();
    for (topic, needles) in [
        (
            "author-late",
            &[
                "**Concise, compact, facts only.**",
                "Orchestrator relays between you and the user",
                "`AGENTS.md` is already in your context",
                "the brief carries the reason and the entry it narrows",
            ][..],
        ),
        (
            "architect-epic",
            &[
                "Lay down the structure the change is built on",
                "Look up facts yourself",
                shape,
                "# demo — architecture (rev N)",
                "Every decision of the run",
            ][..],
        ),
        (
            "planner-replan",
            &[
                "Draft the implementation plan",
                "Look up facts yourself",
                shape,
                "## Stage title",
                "| Stage | Title | Files | Blocked by |",
                "Never create/move task cards",
                "Every decision of the run",
            ][..],
        ),
        (
            "reviewer-plan",
            &[
                "`AGENTS.md` is already in your context",
                "**`plan.md`:**",
                "**`decisions.md`**",
                "You are resumed in the same scope",
                "Never approve a fix because it matches",
                "Verdict: <clean — ready for approval",
            ][..],
        ),
    ] {
        let text = ok(root, &["guide", topic, "--slug", "demo"]);
        for needle in needles {
            if !text.contains(needle) {
                missing.push(format!("{topic}: {needle}"));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// S8 — a tripped size guard hands the architect to the epic guide.
#[test]
fn it_architect_guide_hands_a_tripped_size_guard_to_the_epic_guide() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(
        root,
        &[
            "guide",
            "architect",
            "--slug",
            "demo",
            "--section",
            "Epics, slices, size guard",
        ],
    );
    assert!(text.contains("ferrule guide show architect-epic"), "{text}");
    assert!(text.contains("replaces this guide"), "{text}");
}

/// RU-R-031 — the epic guide states that a GitHub epic is a milestone and
/// that slices are the issues in it.
#[test]
fn it_epic_guide_states_a_github_epic_is_a_milestone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "epic", "--slug", "demo"]);
    for want in [
        "a GitHub epic is a milestone",
        "slices are the issues in it",
        "milestone-change.md",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

/// RU-R-035 — the epic guide's closing notice names the milestone.
#[test]
fn it_epic_guide_closing_notice_names_the_milestone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "epic", "--slug", "demo"]);
    assert!(
        text.contains(
            "Epic · demo · milestone #<m> · slices #a, #b, … filed · start with /fe-feature on #a"
        ),
        "{text}"
    );
}

/// GA-R-201 — the epic notice and the reconcile rows name a Jira issue by its
/// bare key.
#[test]
fn it_guides_cite_a_jira_issue_by_its_bare_key() {
    says(
        "epic",
        &["Epic · demo · KEY-1 · slices KEY-2, KEY-3, … filed · start with /fe-feature on KEY-2"],
    );
    says(
        "resume",
        &["a Jira issue stands as its bare key: `issue KEY-1 is not open`"],
    );
}

fn rendered(root: &Path, topic: &str) -> String {
    ok(root, &["guide", topic, "--slug", "demo"])
}

/// GA-R-063 — the implementer checks that each cited spec ID is asserted before answering.
#[test]
fn it_implementer_guide_checks_cited_ids_before_review() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = rendered(root, "implementer");
    assert!(
        text.contains(
            "check that each spec ID a test's doc comment cites is asserted by that test"
        ),
        "{text}"
    );
}

/// GA-R-065 — the reviewer is pointed at the card's notes, which never block.
#[test]
fn it_reviewer_guide_hands_over_the_card_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = rendered(root, "reviewer");
    assert!(text.contains("The stage card's notes (`ferrule board show demo.s<n>`) point at changes worth a look: `files-outside=`, `test-pins` and `test-replaced` lines."), "{text}");
    assert!(
        text.contains("the note itself never blocks and never reaches a user stop"),
        "{text}"
    );
    assert!(!text.contains("is a blocker**."), "{text}");
}

/// GA-R-066 — a plan bookkeeping gap is noted on the card, never a stop.
#[test]
fn it_implementer_guide_logs_bookkeeping_gaps() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = rendered(root, "implementer");
    assert!(
        text.contains("is no stop: log `note -- bookkeeping: <gap>` on the card and go on"),
        "{text}"
    );
    assert!(!text.contains("a file outside your set"), "{text}");
    assert!(
        text.contains("`reason=test-unproven` and `reason=test-unreplaced` are fixed per their hint, not a stop"),
        "{text}"
    );
}

/// GA-R-067 — a plan bookkeeping gap is no review finding.
#[test]
fn it_reviewer_guide_rates_no_finding_for_bookkeeping() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = rendered(root, "reviewer");
    assert!(
        text.contains("is a finding when it is scope creep"),
        "{text}"
    );
    assert!(text.contains("is no finding"), "{text}");
    let plan = rendered(root, "reviewer-plan");
    assert!(!plan.contains("covers what its steps touch"), "{plan}");
}

/// GA-R-068 — only what `## Public surface` lists binds the plan and the code.
#[test]
fn it_guides_bind_only_the_public_surface_of_sketches() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let reviewer = rendered(root, "reviewer");
    assert!(
        reviewer.contains("A sketch in `## Interfaces` binds only what `## Public surface` lists"),
        "{reviewer}"
    );
    assert!(
        !reviewer.contains("a method added, dropped or re-typed"),
        "{reviewer}"
    );
    assert!(
        !reviewer.contains("A signature that differs from `## Interfaces`"),
        "{reviewer}"
    );
    let plan = rendered(root, "reviewer-plan");
    assert!(plan.contains("every signature of what `## Public surface` lists appears as written in the step that builds it"), "{plan}");
    let planner = rendered(root, "planner");
    assert!(
        planner.contains("only what its `## Public surface` lists binds"),
        "{planner}"
    );
    assert!(
        !planner.contains("a signature in `## Interfaces` changed,"),
        "{planner}"
    );
    let architect = rendered(root, "architect");
    assert!(architect.contains("Only what `## Public surface` lists binds the plan and the code. The rest of a sketch guides them."), "{architect}");
}

/// GA-R-134 — no guide topic names a `delta` review scope, stop or gate.
#[test]
fn it_no_guide_names_delta() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let list = ok(root, &["guide", "list"]);
    let mut seen = 0;
    for line in list.lines().filter(|l| l.starts_with("  ")) {
        let topic = line.split_whitespace().next().unwrap();
        let body = ok(root, &["guide", "show", topic])
            .replace("spec-delta", "")
            .replace("delta=", "");
        assert!(!body.contains("delta"), "topic {topic} names delta");
        seen += 1;
    }
    assert!(seen > 0, "{list}");
}

/// GA-R-163, GA-E-028 — the comprehension check reads the two documents, or
/// `architecture.md` alone, plus the marked findings and `GLOSSARY.md`.
#[test]
fn it_comprehension_guide_reads_only_the_two_documents() {
    says(
        "check-comprehension",
        &[
            "Read only the two documents your brief names",
            "`architecture.md` alone",
            "The `Needs user:` list and `GLOSSARY.md` are read in that run too.",
        ],
    );
}

/// GA-R-145, GA-R-146 — the comprehension check paraphrases and reports what it cannot.
#[test]
fn it_comprehension_guide_paraphrases_and_reports_gaps() {
    says(
        "check-comprehension",
        &[
            "## Paraphrase",
            "each section you cannot paraphrase",
            "each term the documents use without defining it",
        ],
    );
}

/// GA-R-148, GA-R-149, GA-R-150 — the zoom-out check reads the code and names
/// what to cut or reuse.
#[test]
fn it_zoom_out_guide_reads_the_code_and_names_what_to_cut() {
    says(
        "check-zoom-out",
        &[
            "the project's code",
            "not needed, could be simpler, or is already covered",
            "names what could be removed or what to reuse",
        ],
    );
}

/// Both check guides write a result stamped with the revisions
/// read and hand off one status line.
#[test]
fn it_checker_guides_write_a_rev_stamped_result() {
    for name in ["check-comprehension", "check-zoom-out"] {
        says(
            name,
            &[
                "Checked: spec-diff.md rev",
                "Findings:",
                "status=done file=",
            ],
        );
    }
}

/// GA-R-162, GA-R-147, GA-R-154 — the architecture guide spawns both checks
/// before the stop and adds no stop.
#[test]
fn it_architecture_guide_runs_both_checks_before_the_stop() {
    says(
        "architecture",
        &[
            "`status=ready` → `ferrule gate ready demo arch`, then the design checks, then `ferrule prompt render demo arch`",
            "spawn two `fe-checker` agents in parallel",
            "the checks add no stop",
        ],
    );
}

/// S3 — the architecture guide records a `change` answer before relaying it.
#[test]
fn it_architecture_guide_records_a_change_answer() {
    says(
        "architecture",
        &["ferrule gate change demo arch -- <the user's answer>`, then relay"],
    );
}

/// S3 — the epic guide records a `change` answer at the epic stop.
#[test]
fn it_epic_guide_records_a_change_answer() {
    says(
        "epic",
        &["ferrule gate change demo epic -- <the user's answer>"],
    );
}

/// GA-R-172, S3 — the stop topics clear the check results on the architect's `ready`.
#[test]
fn it_stop_topics_clear_check_results_on_ready() {
    says(
        "architecture",
        &[
            "ferrule gate ready demo arch",
            "then relay its `do:` line verbatim",
        ],
    );
    says("epic", &["ferrule gate ready demo epic"]);
}

/// GA-R-156 — the checks run again each time the stop is reached, also on resume.
#[test]
fn it_design_checks_rerun_each_time_the_stop_is_reached() {
    says(
        "architecture",
        &[
            "every time it is reached",
            "2. After its next `ready`, run `ferrule gate ready demo arch`.\n  3. Then run the design checks again.",
        ],
    );
    says("resume", &["spawns both `fe-checker` agents again"]);
}

/// GA-R-155, GA-R-160 — a run without an architecture step runs neither check.
#[test]
fn it_design_checks_skip_a_run_without_an_architecture_step() {
    says("architecture", &["runs neither check"]);
    for name in ["gate1", "gate2"] {
        assert!(
            !topic(name).contains("fe-checker"),
            "{name} names fe-checker"
        );
    }
}

/// GA-R-161 — the epic guide runs the checks after the skeleton.
#[test]
fn it_epic_guide_runs_the_checks_after_the_skeleton() {
    says(
        "epic",
        &[
            "then the design checks below, before step 3",
            "spawn two `fe-checker` agents in parallel",
        ],
    );
}

/// GA-R-157 — a check without a current result is shown as `did not run`.
#[test]
fn it_design_check_result_without_a_current_result_says_did_not_run() {
    says("architecture", &["`did not run`"]);
}

/// GA-R-154 — the design checks end on the `checks` position, which adds no
/// stop of its own.
#[test]
fn it_design_checks_end_on_the_checks_position() {
    says(
        "architecture",
        &[
            "ferrule gate next demo checks",
            "add no stop of their own",
            "`next=pass-back`",
            "`next=stop`",
        ],
    );
}

/// GA-R-156 — every architect `ready` runs `gate ready`, with the verdict
/// flags after a pass-back.
#[test]
fn it_design_checks_run_on_every_ready() {
    says(
        "architecture",
        &[
            "`--fixed <IDs|->`",
            "`--needs-user <IDs|->`",
            "at most 3 check runs",
        ],
    );
}

/// GA-R-163 — the comprehension check also reads the marked findings of
/// `check-loop.md`.
#[test]
fn it_comprehension_check_reads_the_marked_findings() {
    says("check-comprehension", &["`check-loop.md`", "`Needs user:`"]);
}

/// GA-R-184 — neither checker reports a finding already marked for the user.
#[test]
fn it_checkers_skip_marked_findings() {
    for name in ["check-comprehension", "check-zoom-out"] {
        says(name, &["Never report a finding listed under `Needs user:`"]);
    }
}

/// GA-E-045 — a checker that fails is not respawned in that check run.
#[test]
fn it_design_checks_do_not_respawn_a_failed_check() {
    says("architecture", &["not respawned in that check run"]);
}

/// A resumed run with a pass-back pending reruns no checker and repeats the
/// pass-back from the loop file.
#[test]
fn it_resume_repeats_a_pending_pass_back() {
    says(
        "resume",
        &[
            "`Passed back:`",
            "ferrule gate next demo checks status=none",
        ],
    );
}

/// The `status=ready slices=…` bullet runs `gate ready` on the epic before
/// the design checks.
#[test]
fn it_epic_bullet_runs_gate_ready_before_the_checks() {
    let text = topic("architecture");
    let kind = text.find("kind=epic").expect("kind=epic");
    let ready = text[kind..]
        .find("ferrule gate ready demo epic")
        .expect("gate ready epic");
    let checks = text[kind..].find("the design checks").expect("checks");
    assert!(ready < checks, "{text}");
}

/// Both architect guides answer a pass-back with the verdict.
#[test]
fn it_architect_guides_answer_a_pass_back() {
    for name in ["architect", "architect-epic"] {
        says(name, &["## Pass-back", "fixed=<IDs|-> needs-user=<IDs|->"]);
    }
}

/// The implementer guide's `section`, for a seeded run.
fn implementer_section(section: &str) -> String {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    ok(
        root,
        &[
            "guide",
            "implementer",
            "--slug",
            "demo",
            "--section",
            section,
        ],
    )
}

/// GW-R-127 — the implementer guide stages through `ferrule stage commit --add`.
#[test]
fn it_implementer_guide_stages_through_add() {
    let text = implementer_section("Stage flow");
    assert!(text.contains("-m <msg> --add"), "{text}");
    assert!(!text.contains("`git add` your stage's files"), "{text}");
}

/// GW-R-128, S4 — the implementer guide never chains a `git add` with `&&` or a `cd` into the commit call.
#[test]
fn it_implementer_guide_forbids_chained_staging() {
    let text = implementer_section("Stage flow");
    assert!(text.contains("never chained with"), "{text}");
    assert!(text.contains("`&&`"), "{text}");
    assert!(text.contains("`cd`"), "{text}");
}

/// GW-R-129, S5 — the implementer guide checks `git status` before a blocked report states that anything is staged.
#[test]
fn it_implementer_guide_checks_git_status_before_blocked() {
    let text = implementer_section("Ask or stop — never improvise");
    let bullet = text
        .lines()
        .find(|l| l.contains("`git status`"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(bullet.contains("`status=blocked`"), "{bullet}");
}

/// The issue and author guides state which text a reused issue gives as its
/// original request.
#[test]
fn it_issue_guides_state_the_original_request() {
    says(
        "issue",
        &[
            "the text of its \"Original request\" block. Without that block: the body as filed, or nothing when ferrule wrote it.",
            "Ferrule recognises its own body by numbered scenario items (`- **S1** — …`) or a `## Spec (rev` heading",
        ],
    );
    says(
        "author",
        &[
            "A reused body with an \"Original request\" block keeps that request. A body ferrule wrote without the block gives none.",
        ],
    );
}

/// GA-R-205 — the plan summary's stage table never groups stages.
#[test]
fn it_planner_guide_wants_a_row_per_stage() {
    for guide in ["planner", "planner-replan"] {
        says(
            guide,
            &[
                "The stage table has one row per stage of the plan, never a range such as s3–s8, however many stages there are.",
            ],
        );
    }
}

/// The worktree path the gate4 guide of run `demo` hands on.
fn handed_worktree(root: &Path, path: &str) -> (String, bool) {
    let gate4 = ok(root, &["guide", "show", "gate4", "--slug", "demo"]);
    let has = gate4.contains(&format!("the worktree path `{path}`"));
    (gate4, has)
}

/// GA-R-208 — a guide shows the worktree the run's `worktree` field names.
#[test]
fn it_guide_shows_the_worktree_of_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "demo", "inprogress", &["worktree=/elsewhere/demo"]);

    let (gate4, has) = handed_worktree(root, "/elsewhere/demo");
    assert!(has, "{gate4}");
    assert!(!gate4.contains(".ferrule/worktrees/demo"), "{gate4}");

    seed_set(root, "demo", &["worktree=work/two"]);
    let two = root.join("work/two").display().to_string();
    let (gate4, has) = handed_worktree(root, &two);
    assert!(has, "{gate4}");
}

/// GA-E-057 — an empty `worktree` field shows the project root.
#[test]
fn it_guide_shows_the_root_for_an_empty_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed_card(root, "demo", "inprogress", &["worktree="]);

    let (gate4, has) = handed_worktree(root, &root.display().to_string());
    assert!(has, "{gate4}");
}

/// GA-E-058 — a run without a `worktree` field, a card or a board shows the
/// default worktree.
#[test]
fn it_guide_shows_the_default_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join(".ferrule/worktrees/demo").display().to_string();

    let (gate4, has) = handed_worktree(root, &path);
    assert!(has, "no board: {gate4}");

    seed_card(root, "other", "inprogress", &[]);
    let (gate4, has) = handed_worktree(root, &path);
    assert!(has, "no card: {gate4}");

    seed_card(root, "demo", "inprogress", &[]);
    let (gate4, has) = handed_worktree(root, &path);
    assert!(has, "no field: {gate4}");
}

/// GA-R-209, GA-R-211, GA-R-212 — agents that write for people get the writing rules, the implementer keeps the docs current, and the reviewer checks the text.
#[test]
fn it_guides_state_the_rules_for_text_people_read() {
    const RULE: &str = "Never join statements with `;` or a dash aside";
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let whole = |topic: &str| ok(root, &["guide", topic, "--slug", "demo"]);
    for topic in [
        "author",
        "author-late",
        "architect",
        "architect-epic",
        "architect-draft",
        "planner",
        "planner-replan",
        "implementer",
        "reviewer",
        "reviewer-plan",
    ] {
        let text = whole(topic);
        assert_eq!(text.matches("## Text for people\n").count(), 1, "{topic}");
        assert!(text.contains(RULE), "{topic}: {text}");
    }
    let implementer = whole("implementer");
    assert!(
        implementer.contains("updates that doc in the same commit"),
        "{implementer}"
    );
    let reviewer = whole("reviewer");
    assert!(
        reviewer.contains("follows `## Text for people`. A violation is a minor"),
        "{reviewer}"
    );
}

/// GA-R-213, GA-R-214 — text for a feedback round, a conflict or a stop sits in a topic of its own, named where it applies.
#[test]
fn it_guides_load_rare_steps_on_demand() {
    says(
        "implementer",
        &[
            "a `pr-feedback.md` path → `ferrule guide show implementer-resume --section 'PR feedback'`",
            "a `rebase=conflict` line → `ferrule guide show implementer-resume --section 'Rebase conflict'`",
            "a `merge=conflict` line → `ferrule guide show implementer-resume --section 'Merge conflict'`",
        ],
    );
    says(
        "stages",
        &[
            "`status=question`, `status=blocked`, `status=rebased`, `status=merged`, a refused push that names a stop, `rebase=conflict` or `merge=conflict` → `ferrule guide show blocked`",
        ],
    );
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let implementer = ok(root, &["guide", "implementer", "--slug", "demo"]);
    assert!(!implementer.contains("--diff-filter=U"), "{implementer}");
    let stages = ok(root, &["guide", "stages", "--slug", "demo"]);
    assert!(!stages.contains("--mismatch <why>"), "{stages}");
}

/// GA-R-216 — the hand-off topic lists every agent, their statuses and every position of `gate next`.
#[test]
fn it_handoff_guide_lists_every_agent_status_and_position() {
    says(
        "handoff",
        &[
            "| fe-author |",
            "| fe-architect |",
            "| fe-checker | `done`",
            "| fe-planner |",
            "| fe-implementer |",
            "| fe-reviewer |",
            "| fe-prober | `ready` (`reproduced=` yes or no) · `question`",
            "`rebased` · `merged`",
            "<gate1|checks|gate2|replan|stage|gate3|gate4|ci>",
        ],
    );
}

/// GA-R-217, GA-E-059 — a bug fix is diagnosed before the author is spawned,
/// unless the user skips it. `/fe-request` never diagnoses.
#[test]
fn it_gate1_guide_diagnoses_a_bug_before_the_author() {
    says(
        "gate1",
        &[
            "**Bug:** a `/fe-feature` run whose goal or named issue describes wrong behavior",
            "→ read `ferrule guide show diagnosis` once the card exists, before you spawn `fe-author`.",
            "`/fe-request` skips this.",
        ],
    );
    says(
        "diagnosis",
        &[
            "describes a bug gets a diagnosis before `fe-author` is spawned.",
            "The user said to skip it → `ferrule board set demo diagnosis=skipped`",
            "A `/fe-request` run never diagnoses.",
            "`ferrule run scratch demo`",
        ],
    );
}

/// GA-R-218, GA-R-219, GA-R-220, GA-E-060 — the prober reproduces with one
/// command it ran, reduces it and lists causes before testing any.
#[test]
fn it_prober_diagnosis_guide_reproduces_reduces_and_lists_causes() {
    says(
        "prober-diagnosis",
        &[
            "Find one command that fails on the symptom the user described, and run it.",
            "let the command repeat the trigger until it fails reliably.",
            "Stop when dropping any remaining part makes the bug disappear.",
            "Write 3 to 5 possible causes into `diagnosis.md`, each with a prediction a test can refute, before you test any of them.",
        ],
    );
}

/// GA-R-221, GA-E-061 — `diagnosis.md` states the cause and the place for the
/// regression test, or why no test can reach the bug.
#[test]
fn it_diagnosis_file_states_cause_and_regression_test() {
    says(
        "prober-diagnosis",
        &[
            "Cause: <one line, or \"unknown\" with the likeliest cause when not reproduced>",
            "## Regression test\n<file and public interface, or why no test can reach the bug>",
            "When no test can, say so and why.",
        ],
    );
}

/// GA-R-222 — the first question or approval stop shows the diagnosis, which
/// has no stop of its own.
#[test]
fn it_first_stop_shows_the_diagnosis() {
    for name in ["author", "architect", "planner"] {
        says(
            name,
            &[
                "no stop has shown the diagnosis yet: the line after the title line is `Diagnosis: <its Cause: text> · ",
            ],
        );
    }
    says(
        "author",
        &["Append the cause to `decisions.md` as one line"],
    );
    says("diagnosis", &["has no stop of its own"]);
}

/// GA-R-223 — an unreproduced bug shows what was tried and offers three answers.
#[test]
fn it_unreproduced_bug_offers_three_answers() {
    says(
        "prober-diagnosis",
        &[
            "Tried:\n- <command or step> — <what it showed>",
            "- a) supply more information",
            "- b) continue without a reproduction",
            "- c) end the run",
        ],
    );
    says(
        "diagnosis",
        &[
            "- more information → resume the same agent with it",
            "- continue without a reproduction → ",
            "- end the run → `ferrule guide show cleanup`, `## Abandon`",
        ],
    );
}

/// GA-R-248 — the diagnosis guide records the outcome on the run card.
#[test]
fn it_diagnosis_guide_records_the_outcome_on_the_run_card() {
    says(
        "diagnosis",
        &[
            "`status=ready reproduced=yes` → `ferrule board set demo diagnosis=reproduced`.",
            "`reproduced=no` → `ferrule board set demo diagnosis=not-reproduced`.",
        ],
    );
}

/// GW-R-165, GW-R-166 — the PR text states how to roll back and what could break.
#[test]
fn it_author_late_guide_states_the_merge_risk() {
    says(
        "author-late",
        &[
            "## Merge risk\n- roll back: <easy: revert the PR | needs more: what else must be undone>",
            "- could break: <what, and for whom> | nothing known",
            "`## Merge risk` is always present, for a harmless change too",
        ],
    );
}

/// GW-R-167, GW-E-065 — the PR of a bug fix shows the output before and after.
#[test]
fn it_author_late_guide_shows_before_and_after_of_a_bug_fix() {
    says(
        "author-late",
        &[
            "Before the fix: <the failing command and its output, in a fenced block>",
            "After the fix: <the same test and its passing output, in a fenced block>",
            "belongs to the PR of a bug fix",
            "- `not-reproduced` → before: `not reproduced`.",
            "- `skipped` → before: `not diagnosed`.",
            "Write no secret value (password, token, key) into the output you quote.",
        ],
    );
}

/// GA-R-244, GA-R-252, GA-E-062 — the author and the architect offer a prototype as one
/// option, and only a small one.
#[test]
fn it_author_and_architect_guides_offer_only_small_prototypes() {
    says(
        "author",
        &[
            "offer it as one option, `<letter>) try a small throwaway prototype first`.",
            "starts with one command, adds no dependency and needs at most about 200 lines.",
            "A question only a larger prototype could settle gets no such option.",
        ],
    );
    says(
        "architect",
        &[
            "may offer a small throwaway prototype as one option.",
            "Anything larger is not offered.",
        ],
    );
}

/// GA-R-244, GA-R-245, GA-R-246 — a chosen prototype is built, deleted once
/// answered, and its answer is recorded as a decision.
#[test]
fn it_prototype_guide_deletes_it_and_relays_the_answer() {
    says(
        "prototype",
        &[
            "The user picked a prototype as the answer",
            "`ferrule run scratch demo --remove`",
            "Relay the answer with the other answers to the agent that asked.",
            "It records the answer in `decisions.md`.",
        ],
    );
    says(
        "author",
        &["append it to `decisions.md` as a `(user)` line."],
    );
    says(
        "question",
        &["An answer that picks a prototype → `ferrule guide show prototype`"],
    );
}

/// GA-R-252, GA-E-065 — the prototype stays within its limits, or is given up
/// and its question asked again without the option.
#[test]
fn it_prober_prototype_guide_states_the_limits() {
    says(
        "prober-prototype",
        &[
            "- it answers one question",
            "- one command starts it",
            "- it adds no dependency to the project",
            "- it has at most about 200 lines",
            "`status=blocked reason=<which limit, and why>`",
        ],
    );
    says(
        "prototype",
        &[
            "relay the answers you held back to the asking agent, with the reason",
            "it asks the question again without the prototype option.",
        ],
    );
}

/// A resumed run keeps the scratch checkout of an unfinished prototype.
#[test]
fn it_resume_guide_keeps_an_unfinished_scratch_checkout() {
    says(
        "resume",
        &[
            "starts `prototype for`: the prototype was interrupted.",
            "Keep the checkout and spawn `fe-prober` again (`ferrule guide show prototype`, step 3).",
        ],
    );
}

/// GA-R-236, GA-R-237 — the architect and the zoom-out check state the
/// deletion test and the second implementation.
#[test]
fn it_architect_and_zoom_out_state_the_module_rules() {
    for name in ["architect", "architect-epic", "check-zoom-out"] {
        says(
            name,
            &[
                "When its complexity vanishes with it, the module was a pass-through.",
                "An interface with one implementation is unproven. An interface with two is justified.",
            ],
        );
    }
}

/// GA-R-253 — the zoom-out check reports a pass-through module and an unproven
/// interface as findings.
#[test]
fn it_zoom_out_reports_pass_throughs_and_unproven_interfaces() {
    says(
        "check-zoom-out",
        &[
            "/decisions.md`, then the project's code",
            "A pass-through module and an unproven interface (`## Module rules`) are findings too",
        ],
    );
}

/// GA-R-254 — the architect leaves out a pass-through module and an unproven
/// interface, or records why the design needs it.
#[test]
fn it_architect_leaves_out_or_justifies_a_pass_through() {
    for name in ["architect", "architect-epic"] {
        says(
            name,
            &[
                "Leave out a pass-through module and an unproven interface (`## Module rules`)",
                "append a `[design]` line to `decisions.md` that says why the design needs it.",
            ],
        );
    }
}

/// GA-R-220 — the causes are saved as untested before any is probed, and each
/// result replaces the mark.
#[test]
fn it_prober_saves_the_causes_untested_before_probing() {
    says(
        "prober-diagnosis",
        &[
            "Save the file with every cause marked `untested`.",
            "Steps 1 and 2 only reproduce and reduce.",
            "Test no cause before the list is saved with every cause marked `untested` and `ferrule run causes` answered `causes=done`.",
            "Replace each cause's `untested` mark with its result as soon as you have it.",
            "- <cause> — predicts <what> — <untested | confirmed | refuted: what was seen>",
        ],
    );
}

/// GA-R-249 — the architecture step drafts on the models `[design] models`
/// lists, `opus` and `fable` by default.
#[test]
fn it_architecture_guide_names_the_configured_models() {
    let show = |config: Option<&str>| {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        seed_card(root, "demo", "open", &[]);
        if let Some(config) = config {
            std::fs::write(root.join(".ferrule/ferrule.toml"), config).unwrap();
        }
        ok(root, &["guide", "show", "architecture", "--slug", "demo"])
    };
    let set = show(Some("[design]\nmodels = [\"a\", \"b\", \"c\"]\n"));
    assert!(
        set.contains("one `fe-architect` per model of `a, b, c`"),
        "{set}"
    );
    let default = show(None);
    assert!(
        default.contains("one `fe-architect` per model of `opus, fable`"),
        "{default}"
    );
}

/// GA-R-238, GA-R-251, S4 — the architect offers competing designs for a
/// major new interface and drafts them only when the user accepts.
#[test]
fn it_architect_guide_offers_competing_designs_for_a_major_interface() {
    for name in ["architect", "architect-epic"] {
        says(
            name,
            &[
                "A new interface is **major** when it is public surface or has at least two callers or implementations, and you see at least two workable shapes for it.",
                "For a major one, offer competing designs as a question of the batch:",
                "options: a) draft competing designs, b) go on with your own design",
                "Nothing is drafted unless the user picks a).",
            ],
        );
    }
}

/// GA-E-064, S4 — a design whose model is unavailable is left out, and the
/// comparison says so.
#[test]
fn it_competing_designs_leave_out_an_unavailable_model() {
    says(
        "architecture",
        &[
            "A model that is unavailable is left out, never replaced.",
            "the `design-<k>.md` paths and the models left out.",
        ],
    );
    says(
        "architect",
        &["A model that was unavailable has no file: say so there."],
    );
}

/// S4 — a draft agent writes one design file under its own constraint.
#[test]
fn it_architect_draft_guide_writes_one_design() {
    says(
        "architect-draft",
        &[
            "Read by `fe-architect` when spawned with `mode=draft`.",
            "Never look at their files.",
            "Write no other file.",
            "/design-<k>.md`:",
            "status=draft file=",
        ],
    );
}

/// GA-R-249 — a run that never opens the architecture step, an epic run,
/// reaches the drafts from the relayed question.
#[test]
fn it_question_guide_sends_accepted_designs_to_the_drafts() {
    says(
        "question",
        &["An answer that accepts competing designs → `ferrule guide show architecture`"],
    );
}

/// S4 — a run without a `spec-diff.md` briefs each draft with the goal.
#[test]
fn it_competing_designs_brief_the_goal_of_a_non_behavior_run() {
    says(
        "architecture",
        &["/spec-diff.md` (non-behavior change: the goal verbatim) and the k-th constraint"],
    );
    says(
        "architect-draft",
        &["/spec-diff.md` (non-behavior change: the goal verbatim), your number `k`"],
    );
}

/// GA-R-226, GA-R-227, GA-R-228, GA-R-229 — the planner, implementer and
/// reviewer guides state the same test quality rules.
#[test]
fn it_planner_implementer_and_reviewer_state_the_test_quality_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let rules = |topic: &str| {
        ok(
            root,
            &[
                "guide",
                topic,
                "--slug",
                "demo",
                "--section",
                "Test quality",
            ],
        )
    };
    let planner = rules("planner");
    for p in [
        "A test goes through the public interface its callers use, never through a private helper.",
        "come from the spec or a known literal, never from a computation like the one under test.",
        "stand only at system boundaries, such as a network, a clock or another program.",
        "A mock behaves as the real dependency does, its failures included.",
    ] {
        assert!(planner.contains(p), "missing {p}\n{planner}");
    }
    for topic in ["planner-replan", "implementer", "reviewer"] {
        assert_eq!(rules(topic), planner, "{topic}");
    }
}

/// GA-R-230, GA-R-231 — the reviewer rates a self-computed expected value a
/// major and every other breach of the test rules a minor.
#[test]
fn it_reviewer_guide_rates_breaches_of_the_test_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let axes = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Axes, reported separately",
        ],
    );
    for p in [
        "**Tests** — every test the diff adds or changes follows `## Test quality`.",
        "A test that computes its expected value the way the code does is a major: it cannot fail.",
        "Every other breach is a minor.",
    ] {
        assert!(axes.contains(p), "missing {p}\n{axes}");
    }
}

/// GA-R-232 — the plan names the interface each test goes through.
#[test]
fn it_planner_guide_names_the_interface_of_each_test() {
    says(
        "planner",
        &[
            "ID→test table that names for each test the interface it goes through (scenarios included:",
        ],
    );
}

/// GA-R-233, GA-R-234 — the planner cuts stages end to end and a wide rename
/// into add, move and delete.
#[test]
fn it_planner_guide_states_the_stage_cut() {
    says(
        "planner",
        &[
            "Prefer stages that each work from end to end, from the interface down to the data and with their tests, over stages that each build one layer.",
            "add the new form, move the callers, delete the old form. The project builds after each.",
        ],
    );
}

/// GA-R-235 — the plan review checks the stage cut.
#[test]
fn it_plan_review_checks_the_stage_cut() {
    says(
        "reviewer-plan",
        &[
            "a stage that builds only one layer, where an end-to-end cut was possible, is a finding",
            "a wide rename adds the new form, moves the callers and deletes the old form, in that order",
            "every test names the interface it goes through",
        ],
    );
}

/// GA-R-249 — the architect's offer names one constraint per configured model,
/// so it states as many drafts as are spawned.
#[test]
fn it_architect_guide_asks_for_one_constraint_per_configured_model() {
    let show = |topic: &str, config: Option<&str>| {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        seed_card(root, "demo", "open", &[]);
        if let Some(config) = config {
            std::fs::write(root.join(".ferrule/ferrule.toml"), config).unwrap();
        }
        ok(root, &["guide", "show", topic, "--slug", "demo"])
    };
    for topic in ["architect", "architect-epic"] {
        for (config, models) in [
            (None, "opus, fable"),
            (
                Some("[design]\nmodels = [\"a\", \"b\", \"c\"]\n"),
                "a, b, c",
            ),
        ] {
            let text = show(topic, config);
            let want = format!("give one constraint per model of `{models}`, so one draft each");
            assert!(text.contains(&want), "{topic}: missing {want}\n{text}");
        }
    }
}

/// GA-R-239, GA-R-240 — the branch review checks a fixed list of code smells,
/// and no other review does.
#[test]
fn it_reviewer_guide_checks_smells_in_the_branch_scope_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let axes = ok(
        root,
        &[
            "guide",
            "reviewer",
            "--slug",
            "demo",
            "--section",
            "Axes, reported separately",
        ],
    );
    for p in [
        "**Smells** — scope `branch` only, never `plan`, `stage` or `batch`.",
        "- long function:",
        "- deep nesting:",
        "- duplicated logic:",
        "- long parameter list:",
        "- feature envy:",
        "- scattered change:",
        "- mixed module:",
        "- primitive obsession:",
        "- dead code:",
        "- speculative code:",
    ] {
        assert!(axes.contains(p), "missing {p}\n{axes}");
    }
}

/// GA-R-241, GA-R-242, GA-R-243, S7 — a small smell is a minor, and one that
/// needs restructuring is a follow-up that gate 4 proposes.
#[test]
fn it_reviewer_guide_splits_small_and_restructuring_smells() {
    says(
        "reviewer",
        &[
            "A smell needs restructuring when its removal changes more than one file or a signature another file uses.",
            "Such a smell is no finding: write one `follow-up — ` line (`## Output`), also when the branch added it.",
            "Any other smell is a minor.",
        ],
    );
    says("author-late", &["the `follow-up — ` lines of `review.md`"]);
}

/// GA-R-239, GA-E-066 — `/fe-review` reads the review axes, names the proposed
/// follow-ups to the developer and files none.
#[test]
fn it_fe_review_names_follow_ups_and_files_none() {
    let skill = include_str!("../../core/install/claude/skills/fe-review.md");
    for p in [
        "--section 'Axes, reported separately' --section 'Test quality'",
        "Name each `follow-up — ` line of `review.md` to the developer as a proposed follow-up. File no issue for it.",
    ] {
        assert!(skill.contains(p), "missing {p}\n{skill}");
    }
}

/// The text of a file at the repository root.
fn root_file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// SP-R-004 — the glossary has one row per term, with a meaning and the words to
/// avoid, and `ONBOARDING.md` links it instead of holding its own table.
#[test]
fn it_glossary_holds_one_row_per_term() {
    let glossary = root_file("GLOSSARY.md");
    let mut lines = glossary.lines().filter(|l| l.starts_with('|'));
    assert_eq!(
        lines.next(),
        Some("| Term | Meaning | Avoid |"),
        "{glossary}"
    );
    assert_eq!(lines.next(), Some("|---|---|---|"), "{glossary}");
    let mut terms = std::collections::BTreeSet::new();
    for line in lines {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        assert_eq!(cells.len(), 3, "{line}");
        assert!(cells.iter().all(|c| !c.is_empty()), "{line}");
        assert!(terms.insert(cells[0].to_lowercase()), "twice: {line}");
    }
    assert!(!terms.is_empty(), "{glossary}");

    let onboarding = root_file("ONBOARDING.md");
    let Some((_, rest)) = onboarding.split_once("\n## Terms\n") else {
        panic!("no `## Terms`\n{onboarding}");
    };
    let terms = rest.split("\n## ").next().unwrap_or_default();
    assert!(terms.contains("[GLOSSARY.md](GLOSSARY.md)"), "{terms}");
    assert!(!terms.lines().any(|l| l.starts_with('|')), "{terms}");
}

/// SP-R-005, SP-R-007, S5 — the author proposes a glossary row for each new term
/// and asks when a request uses a term against its entry.
#[test]
fn it_author_guide_proposes_terms_and_asks_about_misuse() {
    says(
        "author",
        &[
            "- **terms**: a term the request uses against its `GLOSSARY.md` entry: ask which meaning holds",
            "- **New terms**: each project term the brief introduces gets a row under `## Other spec changes`",
            "`GLOSSARY.md › Terms › `| <Term> | <meaning, one or two sentences> | <words to avoid, or —> |` ``",
            "The user approves it with the brief.",
        ],
    );
}

/// SP-R-006, SP-E-002, S5 — `s0` lands an approved glossary row with the spec,
/// and creates the file in a project that has none.
#[test]
fn it_planner_guide_lands_glossary_rows_and_creates_the_file() {
    says(
        "planner",
        &[
            "A row for `GLOSSARY.md` lands there too, in its table.",
            "Without the file, `s0` creates it with the header `| Term | Meaning | Avoid |`.",
        ],
    );
    says(
        "implementer",
        &["copy the approved text where the plan says, a glossary row into `GLOSSARY.md` included"],
    );
}

/// SP-R-008, GA-R-163 — the author, the architect and the comprehension check
/// use the terms of `GLOSSARY.md`, and the check reads it.
#[test]
fn it_author_architect_and_comprehension_check_use_the_glossary() {
    let rule =
        "`GLOSSARY.md` at the project root defines the project's terms. Read it when it exists.";
    let meaning = "Use its terms in the meaning it gives, and never a word its `Avoid` column lists for them.";
    for name in [
        "author",
        "architect",
        "architect-epic",
        "check-comprehension",
    ] {
        says(name, &["## Glossary", rule, meaning]);
    }
    says(
        "check-comprehension",
        &[
            "the `Needs user:` list of `check-loop.md` and the project's `GLOSSARY.md`.",
            "A term `GLOSSARY.md` defines counts as defined.",
        ],
    );
}

/// SP-R-009 — `/fe-bootstrap` drafts the glossary and the user approves it.
#[test]
fn it_bootstrap_drafts_the_glossary() {
    let skill = include_str!("../../core/install/claude/skills/fe-bootstrap.md");
    for p in [
        "each approved by the user",
        "GLOSSARY.md",
        "4. **`GLOSSARY.md`** — one table, `Term`, `Meaning`, `Avoid`:",
        "Ask the user where two words mean the same thing.",
    ] {
        assert!(skill.contains(p), "missing {p}\n{skill}");
    }
    let description = skill.lines().find(|l| l.starts_with("description:"));
    assert!(
        description.is_some_and(|d| d.contains("GLOSSARY.md")),
        "{description:?}"
    );
}

/// S4 — one answer that picks a prototype and accepts competing designs runs the
/// drafts first, because the prototype overwrites the `question.md` they read.
#[test]
fn it_competing_designs_finish_before_a_prototype_of_the_same_answer() {
    says(
        "question",
        &[
            "An answer that does both: spawn the drafts first, although no answer is relayed yet.",
            "Read the topic `prototype` only once every spawned draft has answered `status=draft`",
            "its prober overwrites the `question.md` the drafts read.",
        ],
    );
    says(
        "architecture",
        &["A prototype picked in the same answer runs after the drafts and before this resume."],
    );
}

/// GA-R-260 — the board guide lists every file a run directory can hold, each
/// with its purpose.
#[test]
fn it_board_guide_lists_every_run_file() {
    let text = topic("board");
    let mut names: Vec<String> = Artifact::ALL
        .iter()
        .map(|a| match a {
            Artifact::FollowUp(_) => "follow-up-<k>.md".to_owned(),
            a => a.file_name().into_owned(),
        })
        .collect();
    names.extend(["review.md", "design-<k>.md"].map(str::to_owned));
    for name in names {
        let start = format!("| `{name}` |");
        let row = text
            .lines()
            .find(|l| l.starts_with(&start))
            .unwrap_or_else(|| panic!("no row for {name}: {text}"));
        let purpose = row[start.len()..].trim_end_matches('|').trim();
        assert!(!purpose.is_empty(), "{row}");
    }
}

/// A project's override replaces a section under the heading it names, and is
/// appended when the topic has no such heading.
#[test]
fn it_an_override_replaces_a_kept_heading() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let overrides = root.join(".ferrule/guide");
    std::fs::create_dir_all(&overrides).unwrap();
    let shown = |heading: &str| {
        std::fs::write(
            overrides.join("stages.md"),
            format!("## {heading}\n\nOverride text.\n"),
        )
        .unwrap();
        ok(root, &["guide", "show", "stages"])
    };

    let replaced = shown("Stage steps");
    assert!(
        replaced.contains("## Stage steps\n\nOverride text.\n"),
        "{replaced}"
    );
    assert!(!replaced.contains("Tiers decide"), "{replaced}");

    let appended = shown("Per stage");
    assert!(appended.contains("Tiers decide"), "{appended}");
    assert!(
        appended.contains("## Per stage\n\nOverride text.\n"),
        "{appended}"
    );
}

/// The output of a review status line at `at` in a run with step checks.
fn review_next(root: &Path, at: &str, words: &str) -> String {
    let mut args = vec!["gate", "next", "r", at];
    args.extend(words.split(' '));
    ferrule(root, root, &args)
}

/// GA-R-257, GA-R-270, GA-E-074, GA-E-075 — a review status line names
/// every axis it checked: `architecture` only with an `architecture.md`,
/// `smells` only for the branch review.
#[test]
fn it_a_review_names_the_axes_it_checked() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(root, &["run", "init", "r"]);
    seed_card(root, "r.s1", "inreview", &["tier=own"]);
    let show = || ok(root, &["board", "show", "r"]);
    let refused = |at: &str, words: &str| {
        let before = show();
        let out = review_next(root, at, words);
        assert!(
            out.starts_with("run-next=refused reason=step step=axes hint="),
            "{at} {words}: {out}"
        );
        assert!(out.ends_with("\nexit=1"), "{out}");
        assert_eq!(show(), before, "{at} {words}");
    };
    let passes = |at: &str, words: &str| {
        let out = review_next(root, at, words);
        assert!(out.ends_with("exit=0"), "{at} {words}: {out}");
    };
    let clean = "reviewed=s1 status=clean minors=0";
    let findings = "reviewed=s1 status=findings count=2";
    let stage = "axes=spec,standards,tests,docs";

    refused("stage", clean);
    refused("stage", findings);
    for missing in ["spec", "standards", "tests", "docs"] {
        let axes: Vec<&str> = ["spec", "standards", "tests", "docs"]
            .into_iter()
            .filter(|a| *a != missing)
            .collect();
        refused("stage", &format!("{clean} axes={}", axes.join(",")));
    }
    passes("stage", &format!("{findings} {stage}"));
    passes("stage", &format!("{clean} {stage}"));

    refused("gate3", &format!("status=clean minors=0 {stage}"));
    refused("gate3", &format!("status=findings count=1 {stage}"));
    passes("gate3", &format!("status=clean minors=0 {stage},smells"));

    std::fs::write(root.join(".ferrule/runs/r/architecture.md"), "# r\n").unwrap();
    refused("stage", &format!("{clean} {stage}"));
    passes("stage", &format!("{clean} {stage},architecture"));
    refused("gate3", &format!("status=clean minors=0 {stage},smells"));
    passes(
        "gate3",
        &format!("status=clean minors=0 {stage},architecture,smells"),
    );
}

/// GA-R-270, GA-E-074, GA-E-075 — the reviewer guide puts on the status
/// line every axis checked in the scope so far, across the passes of one
/// review.
#[test]
fn it_reviewer_guide_names_the_axes_of_all_passes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let text = ok(root, &["guide", "show", "reviewer"]);
    for phrase in [
        "axes=<axis>,…",
        "every axis checked in this scope so far",
        "`recheck` or settling pass",
        "A fresh reviewer checks every axis itself.",
        "`architecture` only with an `architecture.md`",
        "`smells` only for scope `branch`",
    ] {
        assert!(text.contains(phrase), "lacks {phrase}: {text}");
    }
}

/// GA-R-287, GA-R-288, GA-R-289 — the split guide notes a split when the user
/// chooses it, files it once the tracking issue exists and settles it only on
/// the user's word.
#[test]
fn it_split_guide_notes_files_and_settles() {
    says(
        "split",
        &[
            "As soon as the user chooses the split, log `ferrule board log demo split=noted -- <what is split off>`",
            "It prints nothing → the split waits. Do step 6 now.",
            "right after `ferrule gate approve demo gate2`, once per waiting split",
            "| architect or planner with `status=split`, also in a re-plan | already, by that agent | the reason verbatim | that agent |",
            "| reviewer, as a `Needs user` item | last, by the implementer |",
            "`ferrule board log demo split=settled -- <why>`, only on the user's word",
            "The user drops the split.",
            "The user folds it in after it was noted.",
            "The user files it by hand",
            "It was noted twice in different words.",
            "The run is or becomes an epic while the split waits.",
            "`reason=unsupported`. Then do step 6, unless done while it waited.",
        ],
    );
    let split = topic("split");
    for gone in ["before `s0`", "after `s0`", "Before `s0`", "After `s0`"] {
        assert!(!split.contains(gone), "{gone}: {split}");
    }
    says(
        "gate2",
        &[
            "A `split=noted` line on the run card without its issue → `ferrule guide show split` steps 3 to 5",
        ],
    );
    says(
        "epic",
        &[
            "A `split=noted` line on the run card without its issue → settle it first, as `ferrule guide show split` says for an epic.",
        ],
    );
    says(
        "gate3",
        &["| `posted=split` or `split=settled`, the latter only on the user's word |"],
    );
}

/// The re-plan guides say how to table stages committed out of number order.
#[test]
fn it_replan_guides_order_the_committed_rows() {
    says(
        "planner-replan",
        &[
            "Sort the rows of committed stages by number.",
            "Leave out the row of every committed stage numbered `s<n>` or higher.",
        ],
    );
    says(
        "reviewer-plan",
        &["Exception: committed stages out of number order."],
    );
}

/// GW-R-183 — a push with a failed PR update goes to the blocked stop.
#[test]
fn it_stages_guide_sends_a_failed_pr_update_to_its_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "stages", "--slug", "demo"]);
    let line = text
        .lines()
        .find(|l| l.contains("pr-body=failed reason=<why>"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("ferrule guide show blocked"), "{line}");
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "pr-body=failed reason=<why>");
    assert!(
        bullet.contains("ferrule prompt render demo blocked --pr-body <why>"),
        "{bullet}"
    );
}

/// GW-R-184 — the stop's `1: a` pushes again, `1: b` goes on and `1: c`
/// halts the run.
#[test]
fn it_blocked_guide_routes_a_failed_pr_update() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    seed_card(root, "demo", "open", &[]);
    let text = ok(root, &["guide", "show", "blocked", "--slug", "demo"]);
    let bullet = bullet(&text, "--pr-body <why>");
    for route in [
        "`1: a` → with `reason=too-large`, first resume the agent that wrote the text the `hint=` names. Then `ferrule pr push demo` again",
        "`1: b` → go on with the step after the push",
        "`1: c` → the run halts",
    ] {
        assert!(bullet.contains(route), "{route}: {bullet}");
    }
}
