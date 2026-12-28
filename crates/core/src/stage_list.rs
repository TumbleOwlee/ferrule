//! The `## Stages` list of a PR body: the body writes it and a board rebuild
//! reads it back.
//!
//! A line ends in the marker `<!-- s<n> [blocked-by <list>] [tier <t>] [stop] -->`,
//! e.g. `<!-- s2 blocked-by s1 tier batched -->`. `tier` and `stop` appear only
//! for a non-own tier and a stop. A ticked line is a landed stage with its
//! commit in parentheses.

use std::fmt::Write as _;

use crate::card::board;
use crate::remote::ItemRef;

/// One `## Stages` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageLine {
    /// The stage's id, `s<n>`.
    pub sid: String,
    /// The stage's title.
    pub title: String,
    /// Where the stage is.
    pub status: Status,
    /// The ids of the stages it waits for.
    pub blocked_by: Vec<String>,
    /// The tier word as written. `None` for own.
    pub tier: Option<String>,
    /// The plan marks the stage to stop for the user.
    pub stop: bool,
    /// `beyond unit tests:` items with their sub-lines.
    pub verification: Vec<(String, Vec<String>)>,
}

/// Where a stage of the list is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// `None` prints and reads `(no commit)`.
    Done {
        /// The stage's commit.
        commit: Option<String>,
    },
    /// `None` for a line with no status word.
    Open(Option<Word>),
}

/// The status word of an open line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// In review.
    InReview,
    /// Being implemented.
    Implementing,
    /// Waiting for another stage.
    Blocked,
    /// Ready to start.
    Next,
}

impl Word {
    const ALL: [Word; 4] = [
        Word::InReview,
        Word::Implementing,
        Word::Blocked,
        Word::Next,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Word::InReview => "in review",
            Word::Implementing => "implementing",
            Word::Blocked => "blocked",
            Word::Next => "next",
        }
    }
}

const ITEM: &str = "  - beyond unit tests: ";
const SUB: &str = "    - ";

/// The marker of a stage line. `own` writes no tier word.
fn stage_mark(sid: &str, blockers: &[String], tier: Option<&str>, stop: bool) -> String {
    let mut mark = format!("<!-- {sid}");
    if !blockers.is_empty() {
        let _ = write!(mark, " blocked-by {}", blockers.join(","));
    }
    if let Some(tier) = tier {
        let _ = write!(mark, " tier {tier}");
    }
    if stop {
        mark.push_str(" stop");
    }
    mark.push_str(" -->");
    mark
}

/// The lines under `## Stages`, without the heading.
#[must_use]
pub fn render(stages: &[StageLine]) -> String {
    let mut out = String::new();
    for s in stages {
        let title = &s.title;
        let mark = stage_mark(&s.sid, &s.blocked_by, s.tier.as_deref(), s.stop);
        let _ = match &s.status {
            Status::Done { commit } => writeln!(
                out,
                "- [x] {title} ({}) {mark}",
                commit.as_deref().unwrap_or("no commit")
            ),
            Status::Open(Some(word)) => {
                writeln!(out, "- [ ] {title} — {} {mark}", word.as_str())
            }
            Status::Open(None) => writeln!(out, "- [ ] {title} {mark}"),
        };
        for (what, subs) in &s.verification {
            let _ = writeln!(out, "{ITEM}{what}");
            for sub in subs {
                let _ = writeln!(out, "{SUB}{sub}");
            }
        }
    }
    out
}

/// `text` without a final ` (<sha>)`, and the sha.
fn strip_sha(text: &str) -> Option<(&str, &str)> {
    let (rest, sha) = text.strip_suffix(')')?.rsplit_once(" (")?;
    (sha.len() >= board::SHA_MIN && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some((rest, sha))
}

/// `text` without one final ` — <status word>`, and the word.
fn strip_word(text: &str) -> Option<(&str, Word)> {
    Word::ALL.into_iter().find_map(|w| {
        let rest = text.strip_suffix(w.as_str())?.strip_suffix(" — ")?;
        Some((rest, w))
    })
}

fn done(commit: Option<&str>) -> Status {
    Status::Done {
        commit: commit.map(str::to_owned),
    }
}

/// The title and status of a ticked line's text.
fn ticked(text: &str) -> (&str, Status) {
    if let Some((title, sha)) = strip_sha(text) {
        return (title, done(Some(sha)));
    }
    if let Some(title) = text.strip_suffix(" (no commit)") {
        return (title, done(None));
    }
    // A hand-edited line may carry a status word after its commit.
    let text = strip_word(text).map_or(text, |(rest, _)| rest);
    match strip_sha(text) {
        Some((title, sha)) => (title, done(Some(sha))),
        None => (text, done(None)),
    }
}

/// The title and status of an open line's text.
fn unticked(text: &str) -> (&str, Status) {
    if let Some((title, word)) = strip_word(text) {
        return (title, Status::Open(Some(word)));
    }
    let title = strip_sha(text).map_or(text, |(rest, _)| rest);
    (title, Status::Open(None))
}

/// A stage line. `None` without a checkbox or a marker.
fn stage_line(line: &str) -> Option<StageLine> {
    let (ticked_box, rest) = match line.strip_prefix("- [x] ") {
        Some(rest) => (true, rest),
        None => (false, line.strip_prefix("- [ ] ")?),
    };
    let start = rest.rfind("<!-- s")?;
    let end = rest[start..].find(" -->")?;
    let mut words = rest[start + "<!-- ".len()..start + end].split(' ');
    let sid = words.next().unwrap_or("").to_owned();
    let mut blocked_by = Vec::new();
    let mut tier = None;
    let mut stop = false;
    while let Some(word) = words.next() {
        match word {
            "blocked-by" => {
                if let Some(list) = words.next() {
                    blocked_by = list.split(',').map(str::to_owned).collect();
                }
            }
            "tier" => {
                if let Some(t) = words.next() {
                    tier = Some(t.to_owned());
                }
            }
            "stop" => stop = true,
            _ => {}
        }
    }
    let text = rest[..start].trim_end();
    let (title, status) = if ticked_box {
        ticked(text)
    } else {
        unticked(text)
    };
    Some(StageLine {
        sid,
        title: title.to_owned(),
        status,
        blocked_by,
        tier,
        stop,
        verification: Vec::new(),
    })
}

/// Whether `line` is a PR body's closing line: `Closes #…`, or `Closes `
/// and a Jira key alone.
pub(crate) fn closing_line(line: &str) -> bool {
    line.starts_with("Closes #")
        || line.strip_prefix("Closes ").is_some_and(
            |key| matches!(ItemRef::parse(key), Ok(ItemRef::Key(found)) if found == key),
        )
}

/// The `## Stages` list of a PR body. A line without a stage marker is skipped.
#[must_use]
pub fn parse(pr_body: &str) -> Vec<StageLine> {
    let lines = pr_body
        .lines()
        .skip_while(|l| *l != "## Stages")
        .skip(1)
        .take_while(|l| !l.starts_with("## ") && !closing_line(l));
    let mut out: Vec<StageLine> = Vec::new();
    for line in lines {
        if let Some(what) = line.strip_prefix(ITEM) {
            if let Some(s) = out.last_mut() {
                s.verification.push((what.to_owned(), Vec::new()));
            }
        } else if let Some(sub) = line.strip_prefix(SUB) {
            if let Some((_, subs)) = out.last_mut().and_then(|s| s.verification.last_mut()) {
                subs.push(sub.to_owned());
            }
        } else if let Some(stage) = stage_line(line) {
            out.push(stage);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::rebuild::{Refused, check_stages};
    use crate::run::tier::Tier;

    fn tier(s: &StageLine) -> Option<Tier> {
        s.tier.as_deref().map_or(Some(Tier::Own), Tier::parse)
    }

    fn line(sid: &str, title: &str, status: Status) -> StageLine {
        StageLine {
            sid: sid.to_owned(),
            title: title.to_owned(),
            status,
            blocked_by: Vec::new(),
            tier: None,
            stop: false,
            verification: Vec::new(),
        }
    }

    /// A closing line ends the list, with a number or a Jira key. Other
    /// text that starts with `Closes` does not.
    #[test]
    fn ut_a_jira_closing_line_ends_the_stage_list() {
        let listed = |closing: &str| {
            let item = line("s1", "A", Status::Open(None));
            let list = render(std::slice::from_ref(&item));
            parse(&format!("## Stages\n{closing}\n{list}")).len()
        };
        for closing in ["Closes KEY-1", "Closes #KEY-1", "Closes #21"] {
            assert_eq!(listed(closing), 0, "{closing}");
        }
        for text in ["Closes KEY-1 and more", "Closes the gap"] {
            assert_eq!(listed(text), 1, "{text}");
        }
    }

    /// Every status, tier, stop mark, blocker and verification item reads back
    /// as written, dashed titles included.
    #[test]
    fn ut_stage_list_round_trips() {
        let mut stages = vec![
            line("s0", "Land spec", done(Some("abc1234"))),
            line("s1", "Read lines — strict", done(None)),
            line("s2", "Read — next", Status::Open(Some(Word::InReview))),
            line("s3", "C", Status::Open(Some(Word::Implementing))),
            line("s4", "D — done", Status::Open(Some(Word::Blocked))),
            line("s5", "E", Status::Open(Some(Word::Next))),
            line("s6", "F — strict", Status::Open(None)),
        ];
        stages[1].tier = Some("batched".into());
        stages[2].tier = Some("skipped".into());
        stages[3].tier = Some("fast".into());
        stages[2].stop = true;
        stages[4].blocked_by = vec!["s1".into(), "s2".into()];
        stages[5].verification = vec![
            ("demo".into(), vec!["see it".into(), "hear it".into()]),
            ("bench — slow".into(), Vec::new()),
        ];
        let body = format!("## Stages\n{}\n## Review here\n", render(&stages));
        assert_eq!(parse(&body), stages);
    }

    /// GA-E-053 — only the last commit or status word of a line is its status.
    #[test]
    fn ut_stage_list_reads_only_the_last_status() {
        let s = parse(
            "## Stages\n- [x] Read — next (abc1234) (def5678) <!-- s1 -->\n- [ ] Read — next — blocked <!-- s2 -->\n- [x] Read (abc1234) — in review <!-- s3 -->\n",
        );
        let read: Vec<(&str, &Status)> = s.iter().map(|s| (s.title.as_str(), &s.status)).collect();
        assert_eq!(
            read,
            [
                ("Read — next (abc1234)", &done(Some("def5678"))),
                ("Read — next", &Status::Open(Some(Word::Blocked))),
                ("Read", &done(Some("abc1234"))),
            ]
        );
    }

    /// GA-R-093 — the stage marker carries a non-own tier and a stop.
    #[test]
    fn ut_stage_marker_carries_tier_and_stop() {
        let by = |s: &str| vec![s.to_owned()];
        assert_eq!(
            stage_mark("s2", &by("s1"), Some("batched"), false),
            "<!-- s2 blocked-by s1 tier batched -->"
        );
        assert_eq!(
            stage_mark("s1", &by("s0"), None, true),
            "<!-- s1 blocked-by s0 stop -->"
        );
        assert_eq!(stage_mark("s0", &[], None, false), "<!-- s0 -->");
    }

    /// GA-E-015 — a line naming no tier reads as own, with no stop.
    #[test]
    fn ut_stage_lines() {
        let pr = "## Stages\n- [x] Land spec (abc1234) <!-- s0 -->\n- [ ] Retry — next <!-- s1 blocked-by s0 -->\n  - beyond unit tests: demo\n    - see it\n\n## Review here\n";
        let s = parse(pr);
        assert_eq!(s.len(), 2);
        assert_eq!(
            (&s[0].status, s[0].title.as_str()),
            (&done(Some("abc1234")), "Land spec")
        );
        assert_eq!(s[1].blocked_by, ["s0"]);
        assert_eq!((tier(&s[1]), s[1].stop), (Some(Tier::Own), false));
        assert_eq!(
            s[1].verification,
            [("demo".to_owned(), vec!["see it".to_owned()])]
        );
    }

    /// GA-R-093, GA-E-015 — tier and stop words are read; a missing tier is own, an unknown one refused.
    #[test]
    fn ut_stage_tier_and_stop_words() {
        let pr = "## Stages\n- [ ] A — next <!-- s1 blocked-by s0 tier batched -->\n- [ ] B — blocked <!-- s2 blocked-by s1 stop -->\n- [ ] C — blocked <!-- s3 tier fast -->\n";
        let s = parse(pr);
        assert_eq!(
            (tier(&s[0]), s[0].stop, s[0].blocked_by.len()),
            (Some(Tier::Batched), false, 1)
        );
        assert_eq!((tier(&s[1]), s[1].stop), (Some(Tier::Own), true));
        assert_eq!(s[2].tier.as_deref(), Some("fast"));
        assert_eq!(check_stages(&s[2..]), Err(Refused::BadStage("s3".into())));
    }
}
