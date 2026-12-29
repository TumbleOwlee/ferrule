//! The workflow's instructions as topics, printed one at a time and cut to
//! the run they are read for.
//!
//! A topic is markdown. A line `<!-- done: <token> -->` marks the block
//! below it done once the run's parent card carries the token. `{slug}`,
//! `{stage}` and the other names [`Context::vars`] knows are filled in. Unknown ones
//! print as `<slug>`.
//!
//! Defaults ship in the binary. `.ferrule/guide/<topic>.md` overrides one:
//! without headings it replaces the topic, with headings each of its
//! sections replaces the default's section of the same heading, and one
//! the default lacks is appended. An override naming no default topic is a
//! topic of the project's own.
//!
//! A shipped topic or installed agent or skill template may hold a line `<!-- include: <name> -->` naming a text
//! under `guide/shared/`. It is spliced in before overrides, tags and
//! placeholders apply. Projects have no such line.

mod fragment;
mod render;
mod sections;

use std::path::Path;

use crate::markdown;

pub use fragment::Fragment;
pub(crate) use fragment::expand;
use render::tag;
pub use render::{Context, VARS, render};
pub use sections::{body, headings, merge, select};

macro_rules! topics {
    ($($variant:ident $name:literal,)*) => {
        /// The topics the binary ships.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Topic {
            $(
                #[doc = concat!("The `", $name, "` topic.")]
                $variant,
            )*
        }

        impl Topic {
            /// Every topic, in listing order.
            pub const ALL: &[Topic] = &[$(Topic::$variant,)*];

            /// The topic's name on the command line, also its file name without `.md`.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self {
                    $(Topic::$variant => $name,)*
                }
            }

            /// The shipped file, include lines unresolved.
            fn source(self) -> &'static str {
                match self {
                    $(Topic::$variant => include_str!(concat!("../../guide/", $name, ".md")),)*
                }
            }
        }
    };
}

topics! {
    Principles "principles",
    Verify "verify",
    Board "board",
    Handoff "handoff",
    Approval "approval",
    Question "question",
    Prototype "prototype",
    Gate1 "gate1",
    Diagnosis "diagnosis",
    Architecture "architecture",
    Epic "epic",
    Gate2 "gate2",
    Issue "issue",
    Stages "stages",
    Blocked "blocked",
    StageReview "stage-review",
    Replan "replan",
    Feedback "feedback",
    SpecChanges "spec-changes",
    Split "split",
    Gate3 "gate3",
    Gate4 "gate4",
    Cleanup "cleanup",
    Resume "resume",
    Author "author",
    AuthorLate "author-late",
    Architect "architect",
    ArchitectEpic "architect-epic",
    ArchitectDraft "architect-draft",
    Planner "planner",
    PlannerReplan "planner-replan",
    Implementer "implementer",
    ImplementerResume "implementer-resume",
    Reviewer "reviewer",
    ReviewerPlan "reviewer-plan",
    CheckComprehension "check-comprehension",
    CheckZoomOut "check-zoom-out",
    ProberDiagnosis "prober-diagnosis",
    ProberPrototype "prober-prototype",
}

impl Topic {
    /// The shipped text with every fragment in place.
    #[must_use]
    pub fn text(self) -> String {
        fragment::expand(self.source())
    }

    /// The topic named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Topic> {
        Topic::ALL.iter().copied().find(|t| t.name() == name)
    }

    /// Read by a spawned agent rather than the orchestrator.
    #[must_use]
    pub fn is_agent(self) -> bool {
        matches!(
            self,
            Topic::Author
                | Topic::AuthorLate
                | Topic::Architect
                | Topic::ArchitectEpic
                | Topic::ArchitectDraft
                | Topic::Planner
                | Topic::PlannerReplan
                | Topic::Implementer
                | Topic::ImplementerResume
                | Topic::Reviewer
                | Topic::ReviewerPlan
                | Topic::CheckComprehension
                | Topic::CheckZoomOut
                | Topic::ProberDiagnosis
                | Topic::ProberPrototype
        )
    }
}

fn override_path(root: &Path, name: &str) -> std::path::PathBuf {
    root.join(".ferrule")
        .join("guide")
        .join(format!("{name}.md"))
}

/// The topic's text with the project's override applied. None when neither
/// the binary nor the project has it.
#[must_use]
pub fn load(root: &Path, name: &str) -> Option<String> {
    let over = std::fs::read_to_string(override_path(root, name)).ok();
    match (Topic::parse(name), over) {
        (Some(t), Some(o)) => Some(merge(&t.text(), &o)),
        (Some(t), None) => Some(t.text()),
        (None, Some(o)) => Some(o),
        (None, None) => None,
    }
}

/// The project's own topics: overrides naming no default topic.
fn project_topics(root: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(root.join(".ferrule").join("guide")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".md")
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

/// A topic's one-line summary: its first line, `# <name> — <summary>`.
fn summary(text: &str) -> &str {
    let first = text.lines().next().unwrap_or("");
    first
        .split_once(" — ")
        .map_or(first.trim_start_matches("# "), |(_, s)| s)
}

/// Every topic, `<name>  <summary>`, under an `Orchestrator:`, `Agents:`
/// and `Project:` heading. Overridden ones marked.
#[must_use]
pub fn list(root: &Path) -> Vec<String> {
    let local = project_topics(root);
    let width = Topic::ALL.iter().map(|t| t.name().len()).max().unwrap_or(0);
    let line = |t: &Topic| {
        let text = load(root, t.name()).unwrap_or_default();
        let mark = if local.iter().any(|n| n == t.name()) {
            " (project override)"
        } else {
            ""
        };
        format!("  {:<w$} {}{mark}", t.name(), summary(&text), w = width)
    };
    let mut out = vec!["Orchestrator:".to_owned()];
    out.extend(Topic::ALL.iter().filter(|t| !t.is_agent()).map(line));
    out.push("Agents:".to_owned());
    out.extend(Topic::ALL.iter().filter(|t| t.is_agent()).map(line));
    let own: Vec<&String> = local.iter().filter(|n| Topic::parse(n).is_none()).collect();
    if !own.is_empty() {
        out.push("Project:".to_owned());
    }
    for name in own {
        let text = load(root, name).unwrap_or_default();
        out.push(format!("  {name:<width$} {}", summary(&text)));
    }
    out
}

/// The names `ferrule guide show <name>` mentions in `text`.
fn references(text: &str) -> Vec<&str> {
    text.match_indices("ferrule guide show ")
        .filter_map(|(i, m)| {
            let rest = &text[i + m.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(rest.len());
            let name = &rest[..end];
            (!name.is_empty() && !name.starts_with('-')).then_some(name)
        })
        .collect()
}

/// The `(topic, heading)` pairs of every `ferrule guide show <topic> --section
/// '<heading>'` in `text`. A heading without quotes is one word.
fn section_references(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for (i, m) in text.match_indices("ferrule guide show ") {
        let rest = &text[i + m.len()..];
        let rest = &rest[..rest.find('`').unwrap_or(rest.len())];
        let name = rest.split_whitespace().next().unwrap_or("");
        let mut args = rest;
        while let Some(at) = args.find("--section ") {
            let value = &args[at + "--section ".len()..];
            let (heading, tail) = match value.strip_prefix('\'') {
                Some(q) => q.split_once('\'').unwrap_or((q, "")),
                None => value.split_once(' ').unwrap_or((value, "")),
            };
            out.push((name, heading));
            args = tail;
        }
    }
    out
}

/// What is wrong with the guide as the project sees it: a topic another
/// names that does not exist, a section reference whose topic lacks the
/// heading, a malformed tag, a project topic without its
/// `# <name> — <summary>` line. Empty when sound.
#[must_use]
pub fn check(root: &Path) -> Vec<String> {
    let local = project_topics(root);
    let mut names: Vec<String> = Topic::ALL.iter().map(|t| t.name().to_owned()).collect();
    names.extend(local.iter().cloned());
    names.sort();
    names.dedup();
    let mut problems = Vec::new();
    for name in &names {
        let text = load(root, name).unwrap_or_default();
        for r in references(&text) {
            if !names.iter().any(|n| n == r) {
                problems.push(format!(
                    "topic={name} names-unknown={r} hint=fix the name or add the topic"
                ));
            }
        }
        for (topic, heading) in section_references(&text) {
            let target = load(root, topic).unwrap_or_default();
            if names.iter().any(|n| n == topic)
                && !headings(&target)
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(heading))
            {
                problems.push(format!("topic={name} names-unknown={topic}#{heading} hint=add the heading to the topic or fix the reference"));
            }
        }
        for line in markdown::lines(&text) {
            if let Some(Err(bad)) = tag(line) {
                problems.push(format!(
                    "topic={name} bad-tag={bad} hint=a tag is <!-- done: pr=ready -->"
                ));
            }
        }
        if Topic::parse(name).is_none() && !text.starts_with(&format!("# {name} — ")) {
            problems.push(format!(
                "topic={name} no-summary-line hint=start the file with # {name} — <summary>"
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::render::Tag;
    use super::sections::sections;
    use super::*;

    const TEXT: &str = "# stages — Implement\n\nIntro.\n\n## After\n\n<!-- done: pr=ready -->\nMark it ready for {slug} in {run_dir}, not {owner}.\n";

    fn ctx() -> Context {
        Context {
            done: vec!["pr=ready".to_owned()],
            vars: vec![("slug", "mrc".to_owned())],
        }
    }

    #[test]
    fn ut_render_marks_done_and_fills_vars() {
        let out = render(TEXT, &ctx());
        assert!(
            out.contains("(done)\nMark it ready for mrc in <run_dir>, not {owner}.\n"),
            "{out}"
        );
        let open = render(TEXT, &Context::default());
        assert!(!open.contains("(done)"), "{open}");
    }

    #[test]
    fn ut_render_keeps_fenced_blank_lines_in_one_block() {
        let text = "<!-- done: pr=ready -->\n```sh\na\n\nb\n```\n\nafter\n";
        let out = render(text, &ctx());
        assert_eq!(out, "(done)\n```sh\na\n\nb\n```\n\nafter\n");
    }

    #[test]
    fn ut_a_tilde_fence_hides_its_headings_and_blank_lines() {
        let text = "<!-- done: pr=ready -->\n~~~md\n## not a section\n\nb\n~~~\n\nafter\n";
        assert_eq!(
            render(text, &ctx()),
            "(done)\n~~~md\n## not a section\n\nb\n~~~\n\nafter\n"
        );
        let doc = "## A\n\n~~~\n## inside\n~~~\n\n## B\n\nb\n";
        let heads: Vec<String> = sections(doc).into_iter().map(|(h, _, _)| h).collect();
        assert_eq!(heads, ["## A", "## B"]);
    }

    #[test]
    fn ut_has_matches_fields_and_tokens() {
        let c = Context {
            done: vec!["issue=12".to_owned(), "gate2=".to_owned()],
            ..Context::default()
        };
        assert!(c.has("issue") && c.has("issue=12"));
        assert!(!c.has("gate2") && !c.has("pr"));
    }

    #[test]
    fn ut_merge_replaces_and_appends_sections() {
        let default = "# t — x\n\nintro\n\n## A\n\na1\n\n### A.1\n\nsub\n\n## B\n\nb1\n";
        let over = "## A\n\nmine\n\n## C\n\nnew\n";
        assert_eq!(
            merge(default, over),
            "# t — x\n\nintro\n\n## A\n\nmine\n\n## B\n\nb1\n\n## C\n\nnew\n"
        );
        assert_eq!(merge(default, "whole\n"), "whole\n");
    }

    #[test]
    fn ut_references_and_tags() {
        assert_eq!(
            references("run `ferrule guide show gate4 --slug x`, then ferrule guide list"),
            ["gate4"]
        );
        assert_eq!(
            tag("<!-- done: pr=ready -->"),
            Some(Ok(Tag::Done("pr=ready".into())))
        );
        assert_eq!(
            tag("<!-- lane: fast -->"),
            Some(Err("<!-- lane: fast -->".into()))
        );
        assert_eq!(tag("<!-- note: x -->"), None);
    }

    #[test]
    fn ut_select_body_and_section_references() {
        let text = "# t — x\n\nintro\n\n## A\n\na1\n\n### A.1\n\nsub\n\n## B b\n\nb1\n";
        assert_eq!(
            body(text),
            "intro\n\n## A\n\na1\n\n### A.1\n\nsub\n\n## B b\n\nb1\n"
        );
        assert_eq!(body("## A\n"), "## A\n");
        assert_eq!(
            select(text, &["b B".into(), "a".into()]),
            Ok("## B b\n\nb1\n\n## A\n\na1\n\n### A.1\n\nsub\n\n".into())
        );
        assert_eq!(select(text, &["C".into()]), Err(vec!["C".into()]));
        assert_eq!(
            select("## First step (done)\n\nx\n", &["first step".into()]),
            Ok("## First step (done)\n\nx\n".into())
        );
        assert_eq!(headings("## Gate (2)\n"), ["Gate (2)"]);
        assert_eq!(
            section_references(
                "see `ferrule guide show stages --section 'Gate stop' --section Output`, `ferrule guide show x`"
            ),
            [("stages", "Gate stop"), ("stages", "Output")]
        );
    }

    #[test]
    fn ut_list_groups_agent_topics_last() {
        let dir = tempfile::tempdir().unwrap();
        let list = list(dir.path());
        let agents = list.iter().position(|l| l == "Agents:").unwrap();
        assert_eq!(list[0], "Orchestrator:");
        assert!(
            list[1..agents]
                .iter()
                .any(|l| l.trim_start().starts_with("gate2 "))
        );
        assert!(
            list[agents..]
                .iter()
                .any(|l| l.trim_start().starts_with("implementer "))
        );
        assert!(!list.iter().any(|l| l == "Project:"));
    }

    #[test]
    fn ut_shipped_topics_are_sound() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(check(dir.path()), Vec::<String>::new());
        for t in Topic::ALL {
            let text = t.text();
            assert!(
                text.starts_with(&format!("# {} — ", t.name())),
                "{} lacks its summary line",
                t.name()
            );
            assert!(!text.contains("<!-- include:"), "{}", t.name());
        }
    }

    /// S10 — a topic holding an include line prints that fragment.
    #[test]
    fn ut_topics_print_the_fragments_they_include() {
        let mut seen = 0;
        for t in Topic::ALL {
            for f in Fragment::ALL {
                if t.source()
                    .contains(&format!("<!-- include: {} -->", f.name()))
                {
                    seen += 1;
                    assert!(t.text().contains(f.text().trim_end()), "{}", t.name());
                }
            }
        }
        assert!(seen >= 12, "{seen}");
    }
}
