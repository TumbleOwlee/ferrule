//! Shortens a pull request body to the host's limit.

use super::{Error, trim_end};
use crate::hook::attribution;
use crate::issue::request;
use crate::markdown;

/// An assembled PR body: its title and its sections in order.
#[derive(Debug)]
pub struct PrBody {
    /// The PR's title, without `# `.
    pub title: String,
    pub(super) sections: Vec<Section>,
    /// The tracking issue as the body cites it, `#71` or `KEY-3`.
    pub(super) issue: Option<String>,
    /// `ferrule pr body <slug> draft` or `full`.
    pub(super) command: String,
}

impl PrBody {
    /// `# <title>` and every section in full: what `ferrule pr body` prints.
    #[must_use]
    pub fn complete(&self) -> String {
        let mut out = format!("# {}\n\n", self.title);
        for s in &self.sections {
            out.push_str(&s.text);
        }
        trim_end(&out)
    }

    /// The text to send, without the title. Attribution lines are dropped
    /// first and do not count. A text over `limit` bytes is shortened.
    ///
    /// # Errors
    ///
    /// [`Error::TooLarge`] when every allowed cut leaves it over the limit.
    pub fn fit(&self, limit: Option<usize>) -> Result<String, Error> {
        let mut texts: Vec<String> = self
            .sections
            .iter()
            .map(|s| unattributed(&s.text))
            .collect();
        let Some(limit) = limit else {
            return Ok(joined(&texts));
        };
        for i in self.cut_order(&texts) {
            let size = joined(&texts).len();
            if size <= limit {
                break;
            }
            if let Some(short) = self.shorten(&self.sections[i].cut, &texts[i], size - limit) {
                texts[i] = short;
            }
        }
        let out = joined(&texts);
        if out.len() > limit {
            return Err(Error::TooLarge {
                size: out.len(),
                limit,
            });
        }
        Ok(out)
    }

    /// The sections that may be cut, in the order they are.
    fn cut_order(&self, texts: &[String]) -> Vec<usize> {
        let of = |cut: Cut| (0..self.sections.len()).filter(move |&i| self.sections[i].cut == cut);
        let mut lines: Vec<usize> = of(Cut::Lines).collect();
        // Stable: sections of equal length keep their order.
        lines.sort_by_key(|&i| std::cmp::Reverse(texts[i].len()));
        of(Cut::Entries)
            .chain(of(Cut::Scenarios))
            .chain(lines)
            .collect()
    }

    /// `text` with the smallest cut that saves `excess` bytes, else with the
    /// one that saves most. `None` when no cut makes it shorter.
    fn shorten(&self, cut: &Cut, text: &str, excess: usize) -> Option<String> {
        let body = text.trim_end_matches('\n');
        let tail = &text[body.len()..];
        let lines: Vec<&str> = body.split('\n').collect();
        let short = match cut {
            Cut::Never => return None,
            Cut::Entries => self.without_entries(&lines, tail, excess),
            Cut::Scenarios => {
                let (all, _) = lines.get(1)?.split_once(": ")?;
                let note = format!("{all} are left out. {}", self.read_in("them", ""));
                Some(with_note(lines[0], &note, tail))
            }
            Cut::Lines => self.without_lines(&lines, tail, excess),
        }?;
        (short.len() < text.len()).then_some(short)
    }

    /// The table with the `Requirement` cell of its last rows emptied.
    fn without_entries(&self, lines: &[&str], tail: &str, excess: usize) -> Option<String> {
        let first = lines.iter().position(|l| l.starts_with("|---"))? + 1;
        let rows: Vec<usize> = (first..lines.len())
            .filter(|&i| lines[i].starts_with("| "))
            .collect();
        let emptied: Vec<String> = rows.iter().map(|&i| without_text(lines[i])).collect();
        let size = lines.iter().map(|l| l.len() + 1).sum::<usize>() - 1 + tail.len();
        let note = |k: usize| {
            format!(
                "The text of {k} of {} requirements is left out. {}",
                rows.len(),
                self.read_in("it", " and `docs/specs/`")
            )
        };
        let mut saved = 0;
        let cuts = rows.iter().zip(&emptied).rev().zip(1..);
        let cuts = cuts.map(|((&row, empty), k)| {
            saved += lines[row].len().saturating_sub(empty.len());
            (k, size + note(k).len() + 2 - saved)
        });
        let k = smallest_cut(cuts, size, excess)?;
        let mut out = lines.to_vec();
        for (&row, empty) in rows.iter().zip(&emptied).skip(rows.len() - k) {
            out[row] = empty;
        }
        Some(with_note(&out.join("\n"), &note(k), tail))
    }

    /// The heading and the first lines, cut where no block is open.
    fn without_lines(&self, lines: &[&str], tail: &str, excess: usize) -> Option<String> {
        let size = lines.iter().map(|l| l.len() + 1).sum::<usize>() - 1 + tail.len();
        // For the first `k` lines: the bytes up to their last line with
        // text, and the number of lines with text.
        let mut kept = vec![(0, 0)];
        let (mut at, mut end, mut count) = (0, 0, 0);
        for l in lines {
            if !l.trim().is_empty() {
                end = at + l.len();
                count += 1;
            }
            at += l.len() + 1;
            kept.push((end, count));
        }
        let closed = closed_after(lines);
        let heading = usize::from(lines.first().is_some_and(|l| l.starts_with('#')));
        let note = |left: usize| match left {
            1 => format!("1 line is left out. {}", self.read_with("it")),
            n => format!("{n} lines are left out. {}", self.read_with("them")),
        };
        let cuts = (heading..lines.len()).rev().filter_map(|k| {
            let (end, shown) = kept[k];
            if !closed[k] || shown == count {
                return None;
            }
            let gap = if end == 0 { 0 } else { 2 };
            Some((k, end + gap + note(count - shown).len() + tail.len()))
        });
        let k = smallest_cut(cuts, size, excess)?;
        let (end, shown) = kept[k];
        let text = lines.join("\n");
        Some(with_note(&text[..end], &note(count - shown), tail))
    }

    /// The source of a section's line outside the tracking issue.
    fn read_with(&self, them: &str) -> String {
        format!(
            "Read {them} with `{}` on the machine of the run.",
            self.command
        )
    }

    /// The tracking issue and `more` as the source, [`Self::read_with`]
    /// without an issue.
    fn read_in(&self, them: &str, more: &str) -> String {
        match &self.issue {
            Some(issue) => format!("Read {them} in {issue}{more}."),
            None => self.read_with(them),
        }
    }
}

/// `cuts` are the possible cuts of a section of `size` bytes, smallest
/// first, each with the size it leaves. The first that saves `excess` bytes,
/// else the one that leaves least.
fn smallest_cut(
    cuts: impl Iterator<Item = (usize, usize)>,
    size: usize,
    excess: usize,
) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (cut, len) in cuts {
        if len + excess <= size {
            return Some(cut);
        }
        if best.is_none_or(|(_, least)| len < least) {
            best = Some((cut, len));
        }
    }
    best.map(|(cut, _)| cut)
}

/// The sections as one text, without blank lines around it.
fn joined(texts: &[String]) -> String {
    texts.concat().trim_matches('\n').to_owned()
}

/// `text` without its attribution lines, ending in the newlines it had.
fn unattributed(text: &str) -> String {
    let Some(kept) = attribution::strip(text) else {
        return text.to_owned();
    };
    let kept = kept.trim_end_matches('\n');
    if kept.is_empty() {
        return String::new();
    }
    format!("{kept}{}", &text[text.trim_end_matches('\n').len()..])
}

/// `kept`, a blank line, the line that says what is missing, and `tail`.
fn with_note(kept: &str, note: &str, tail: &str) -> String {
    let gap = if kept.is_empty() { "" } else { "\n\n" };
    format!("{kept}{gap}{note}{tail}")
}

/// A requirements row with an empty last cell. A `|` inside a cell is
/// escaped, so it never splits one.
fn without_text(row: &str) -> String {
    let cells: Vec<&str> = row.splitn(4, " | ").collect();
    match cells[..] {
        [id, issue, kind, _] => format!("{id} | {issue} | {kind} |  |"),
        _ => row.to_owned(),
    }
}

/// For each `k` up to the number of lines, whether the first `k` lines
/// leave no fence and no `<details>` block open.
fn closed_after(lines: &[&str]) -> Vec<bool> {
    let mut closed = vec![true; lines.len() + 1];
    let text = lines.join("\n");
    let mut fence = false;
    let mut plain = Vec::with_capacity(lines.len());
    for (i, line) in markdown::classified(&text).enumerate() {
        fence ^= line.delimiter;
        closed[i + 1] = !fence;
        plain.push(if line.fenced { "" } else { line.text });
    }
    let mut i = 0;
    while i < plain.len() {
        let line = plain[i].trim_start();
        let opens = (line.starts_with("<details>") || line.starts_with("<details "))
            && !line.contains("</details>");
        if !opens {
            // A `## ` heading split the block: this closes one that an
            // earlier section opened, so the lines before it are open.
            if line.starts_with("</details>") {
                closed[..=i].fill(false);
            }
            i += 1;
            continue;
        }
        // The index of the closing line, or the number of lines.
        let end = i + 1 + request::block_end(&plain[i + 1..]);
        closed[i + 1..=end.min(plain.len())].fill(false);
        i = end + 1;
    }
    closed
}

#[derive(Debug)]
pub(super) struct Section {
    /// Heading, content and trailing blank line.
    pub(super) text: String,
    /// Also decides which source the section's line names.
    pub(super) cut: Cut,
}

/// How a section of a PR body is shortened.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Cut {
    /// Status line, `## Why`, `## Stages`, `## Merge risk`,
    /// `## Before and after`, closing line.
    Never,
    /// Requirements table: the `Requirement` cell, last row first.
    Entries,
    /// The one line of scenario IDs and titles, whole.
    Scenarios,
    /// Whole lines from the end.
    Lines,
}

/// Appends `text` as a section. An empty text is no section.
pub(super) fn add(sections: &mut Vec<Section>, cut: Cut, text: String) {
    if !text.is_empty() {
        sections.push(Section { text, cut });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::{Form, pr};
    use crate::card::board::State;
    use crate::project::Layout;

    const RETRY_ISSUE: &str = "# Retry clients\n\n## Goal\nReconnect.\n";

    /// A run `r` with `fields` on its card and `files` in its run directory,
    /// and its body of `form`.
    fn body(fields: &[(&str, &str)], files: &[(&str, &str)], form: Form) -> PrBody {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().to_owned());
        std::fs::create_dir_all(layout.run_dir("r")).unwrap();
        for (name, text) in files {
            std::fs::write(layout.run_dir("r").join(name), text).unwrap();
        }
        let mut db = crate::store::Board::memory().unwrap();
        let fields: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        crate::card::board::testing::create(
            &mut db,
            "r",
            State::InProgress,
            &fields,
            "2026-01-02T03:04",
        )
        .unwrap();
        db.read(|r| pr(r, &layout, "r", form, "main")).unwrap()
    }

    /// Three entries of `width` letters each, the second one changed and in
    /// the tracking issue, and two scenarios of `width` letters each.
    fn spec_diff(width: usize) -> String {
        let text = |c: &str| c.repeat(width);
        format!(
            "## MB-R-001 — new\n{}\n\n## MB-R-002 — changed · was R1\n{}\n\n\
             ## MB-R-003 — new\n{}\n\n## S1 — {}\nGiven a\n\n## S2 — {}\nGiven b\n",
            text("a"),
            text("b"),
            text("c"),
            text("s"),
            text("t"),
        )
    }

    /// `n` decisions of the user, each a line of its own.
    fn decisions_md(n: usize) -> String {
        (0..n).fold(String::new(), |out, i| {
            out + &format!("- choice number {i:03} of the run (user) [design] · planner\n")
        })
    }

    fn draft_body(fields: &[(&str, &str)], width: usize, decisions: usize) -> PrBody {
        body(
            fields,
            &[
                ("issue.md", RETRY_ISSUE),
                ("spec-diff.md", &spec_diff(width)),
                ("decisions.md", &decisions_md(decisions)),
            ],
            Form::Draft,
        )
    }

    /// The body's section under `## <name>`, up to the next heading.
    fn part<'a>(text: &'a str, name: &str) -> &'a str {
        let at = text.find(&format!("## {name}\n")).expect(name);
        let rest = &text[at..];
        let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
        rest[..end].trim_end()
    }

    /// GW-R-172 — the requirement texts go first, then the scenarios, then
    /// the longest of the other sections.
    #[test]
    fn ut_fit_cuts_requirements_then_scenarios_then_the_longest() {
        let b = draft_body(&[("issue", "12")], 400, 60);
        let full = b.fit(None).unwrap();
        let size = full.len();

        let one = b.fit(Some(size - 100)).unwrap();
        assert!(one.contains("requirements is left out"), "{one}");
        assert_eq!(part(&one, "Scenarios"), part(&full, "Scenarios"));
        assert_eq!(part(&one, "Decisions"), part(&full, "Decisions"));

        // The three texts hold 1,200 bytes, so the scenarios must go too.
        let two = b.fit(Some(size - 1400)).unwrap();
        assert!(two.contains("scenarios of #12 are left out"), "{two}");
        assert_eq!(part(&two, "Decisions"), part(&full, "Decisions"));

        let three = b.fit(Some(size - 2500)).unwrap();
        assert!(three.len() <= size - 2500);
        assert!(three.contains("lines are left out"), "{three}");
        assert_eq!(part(&three, "Review here"), part(&full, "Review here"));
    }

    /// GW-R-173 — an emptied row keeps its ID, issue ID and kind.
    #[test]
    fn ut_fit_keeps_the_other_requirement_columns() {
        let b = draft_body(&[("issue", "12")], 400, 0);
        let size = b.fit(None).unwrap().len();
        let short = b.fit(Some(size - 1000)).unwrap();
        for row in [
            "| MB-R-001 | — | new |  |",
            "| MB-R-002 | R1 | changed |  |",
            "| MB-R-003 | — | new |  |",
        ] {
            assert!(short.lines().any(|l| l == row), "{row}\n{short}");
        }
    }

    /// GW-R-174 — nothing is cut at the exact size, and one row at one byte
    /// less.
    #[test]
    fn ut_fit_stops_once_the_body_fits() {
        let b = draft_body(&[("issue", "12")], 400, 3);
        let full = b.fit(None).unwrap();
        assert_eq!(b.fit(Some(full.len())).unwrap(), full);

        let short = b.fit(Some(full.len() - 1)).unwrap();
        assert!(short.contains(&"a".repeat(400)));
        assert!(short.contains(&"b".repeat(400)));
        assert!(!short.contains(&"c".repeat(400)));
        assert!(short.contains("The text of 1 of 3 requirements is left out."));
        assert_eq!(part(&short, "Scenarios"), part(&full, "Scenarios"));
    }

    /// GW-R-175, GW-R-176, GW-R-177, GW-R-178 — each cut says how much is
    /// missing and where to read it.
    #[test]
    fn ut_fit_says_what_is_missing_and_where() {
        let b = draft_body(&[("issue", "12")], 400, 60);
        let size = b.fit(None).unwrap().len();
        let short = b.fit(Some(size - 2500)).unwrap();
        for line in [
            "The text of 3 of 3 requirements is left out. Read it in #12 and `docs/specs/`.",
            "The 2 scenarios of #12 are left out. Read them in #12.",
        ] {
            assert!(short.contains(&format!("\n\n{line}\n")), "{line}\n{short}");
        }
        assert!(short.contains("## Scenarios\n\nThe 2 scenarios"), "{short}");
        let decided = part(&short, "Decisions");
        let kept = decided.lines().filter(|l| l.starts_with("- ")).count();
        let line = format!(
            "\n\n{} lines are left out. Read them with `ferrule pr body r draft` on the machine of the run.",
            60 - kept
        );
        let end = format!("{line}\n\nCloses #12");
        assert!(decided.ends_with(&end), "{decided}");

        let b = body(
            &[("issue", "12")],
            &[
                ("issue.md", RETRY_ISSUE),
                ("spec-diff.md", &spec_diff(400)),
                (
                    "pr.md",
                    &format!(
                        "# Retry clients\n\n## Notes\nfirst\n{}\n\n## Merge risk\n- easy\n",
                        "n".repeat(400)
                    ),
                ),
            ],
            Form::Full,
        );
        let size = b.fit(None).unwrap().len();
        let short = b.fit(Some(size - 2000)).unwrap();
        for line in [
            "All 2 scenarios of #12 are left out. Read them in #12.",
            "1 line is left out. Read it with `ferrule pr body r full` on the machine of the run.",
        ] {
            assert!(short.contains(&format!("\n\n{line}\n")), "{line}\n{short}");
        }
        assert!(short.contains("## Notes\nfirst\n\n1 line"), "{short}");
    }

    /// GW-E-076 — without an issue, every line names the command.
    #[test]
    fn ut_fit_names_the_command_without_an_issue() {
        let b = draft_body(&[], 400, 60);
        let size = b.fit(None).unwrap().len();
        let short = b.fit(Some(size - 2500)).unwrap();
        let read = "with `ferrule pr body r draft` on the machine of the run.";
        for line in [
            format!("The text of 3 of 3 requirements is left out. Read it {read}"),
            format!("The 2 scenarios of the tracking issue are left out. Read them {read}"),
            format!("lines are left out. Read them {read}"),
        ] {
            assert!(short.contains(&line), "{line}\n{short}");
        }
    }

    /// GW-R-179 — the status line, the stage list, `## Why`, `## Merge
    /// risk`, the test output and the closing line stay whole.
    #[test]
    fn ut_fit_never_cuts_the_kept_sections() {
        let lines = |s: &str| (0..40).fold(String::new(), |out, i| out + &format!("{s} {i}\n"));
        let pr_md = format!(
            "# Retry clients\n\n## Why\n{}\n## Before and after\n{}\n## Notes\n{}\n## Merge risk\n{}",
            lines("why"),
            lines("test"),
            lines("note"),
            lines("risk"),
        );
        let files = [
            ("issue.md", RETRY_ISSUE),
            ("spec-diff.md", &spec_diff(400)),
            (
                "plan.summary.md",
                "| Stage | What | Verification |\n|---|---|---|\n| s1 | Retry | ut |\n",
            ),
            ("decisions.md", &decisions_md(40)),
            ("pr.md", &pr_md),
        ];
        // The stage list is in the draft form only, the sections of pr.md
        // in the full form only.
        for (form, kept) in [
            (Form::Draft, &["Why", "Stages"][..]),
            (Form::Full, &["Why", "Before and after", "Merge risk"][..]),
        ] {
            let b = body(&[("issue", "12")], &files, form);
            let full = b.fit(None).unwrap();
            let Err(Error::TooLarge { size, limit: 1 }) = b.fit(Some(1)) else {
                panic!("a body of one byte fitted");
            };
            let short = b.fit(Some(size)).unwrap();
            assert_eq!(short.len(), size);
            assert!(size < full.len());
            assert_eq!(short.lines().next(), full.lines().next());
            for name in kept {
                assert_eq!(part(&short, name), part(&full, name), "{name}");
            }
            assert!(short.ends_with("Closes #12"), "{short}");
        }
    }

    /// A cut never ends inside a fenced or a `<details>` block.
    #[test]
    fn ut_fit_leaves_no_block_open() {
        let inside = (0..20).fold(String::new(), |out, i| out + &format!("inside {i}\n"));
        let pr_md = format!(
            "# Retry clients\n\n## Notes\nbefore\n```sh\n{inside}```\nbetween\n<details><summary>Log</summary>\n\n{inside}</details>\nafter\n\n## Merge risk\n- easy\n"
        );
        let b = body(
            &[],
            &[("issue.md", RETRY_ISSUE), ("pr.md", &pr_md)],
            Form::Full,
        );
        let size = b.fit(None).unwrap().len();
        let mut cut = 0;
        for limit in 1..size {
            let Ok(short) = b.fit(Some(limit)) else {
                continue;
            };
            cut += 1;
            assert!(short.len() <= limit, "{limit}: {short}");
            assert_eq!(short.matches("```").count() % 2, 0, "{limit}: {short}");
            assert_eq!(
                short.matches("<details>").count(),
                short.matches("</details>").count(),
                "{limit}: {short}"
            );
        }
        assert!(cut > 0);
    }

    /// A `## ` heading splits a `<details>` block into two sections. A cut of
    /// the second one keeps the closing tag.
    #[test]
    fn ut_fit_keeps_the_close_of_a_split_block() {
        let inside = (0..20).fold(String::new(), |out, i| out + &format!("inside {i}\n"));
        let pr_md = format!(
            "# Retry clients\n\n## Notes\n<details>\n\n## Log\n{inside}</details>\n\n## Merge risk\n- easy\n"
        );
        let b = body(
            &[],
            &[("issue.md", RETRY_ISSUE), ("pr.md", &pr_md)],
            Form::Full,
        );
        let size = b.fit(None).unwrap().len();
        for limit in 1..size {
            let Ok(short) = b.fit(Some(limit)) else {
                continue;
            };
            assert!(
                short.matches("<details>").count() <= short.matches("</details>").count(),
                "{limit}: {short}"
            );
        }
    }
}
