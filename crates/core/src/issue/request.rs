//! A reused issue's original request, read back from its body: the text
//! the user wrote, never a body this workflow assembled around it. A body
//! with an "Original request" block gives that block's text. A body without
//! it that the workflow wrote gives nothing. Any other body is the request.
//! Only a body that the workflow wrote gives a brief.

use crate::remote::ItemRef;

/// Which part of the issue to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The request as the user filed it.
    Request,
    /// An assembled body's spec, architecture, requirements and scenarios.
    Spec,
    /// The epic number or Jira key of a slice issue.
    Epic,
    /// A slice issue's whole `**Part of epic**` line.
    SliceLine,
}

const REQUEST_BLOCK: &str = "<summary>Original request</summary>";

/// The body up to the first line of its "Original request" block, or all of
/// it.
pub(crate) fn before_request(body: &str) -> &str {
    let end: usize = body
        .split_inclusive('\n')
        .take_while(|l| !l.contains(REQUEST_BLOCK))
        .map(str::len)
        .sum();
    &body[..end]
}

/// Whether `line` is a numbered scenario item, `- **S1** — ` or, without the
/// bold marks Jira drops, `- S1 — `.
fn scenario_item(line: &str) -> bool {
    let Some((id, _)) = line
        .strip_prefix("- ")
        .and_then(|item| item.split_once(" — "))
    else {
        return false;
    };
    scenario_id(
        id.strip_prefix("**")
            .and_then(|id| id.strip_suffix("**"))
            .unwrap_or(id),
    )
}

/// Whether `id` is a scenario's, `S<n>`.
pub(crate) fn scenario_id(id: &str) -> bool {
    id.strip_prefix('S')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Whether ferrule wrote the text: a spec heading, or a numbered scenario
/// item under `## Scenarios`.
fn own_text(lines: &[&str]) -> bool {
    let mut scenarios = false;
    lines.iter().any(|l| {
        if l.starts_with("## ") {
            scenarios = *l == "## Scenarios";
        }
        l.starts_with("## Spec (rev") || scenarios && scenario_item(l)
    })
}

/// Whether this workflow assembled the body (or an older one did: those
/// start `**Status** `).
fn assembled(body: &str) -> bool {
    body.contains("## Spec (rev")
        || body.contains("## Scenarios")
        || body.starts_with("**Status** ")
        || body.contains(REQUEST_BLOCK)
}

/// Whether ferrule wrote the issue, so that it holds a brief.
pub(crate) fn ferrule_wrote(body: &str) -> bool {
    let lines = trimmed(body);
    lines.first().is_some_and(|l| l.starts_with("**Status** "))
        || lines.iter().any(|l| l.contains(REQUEST_BLOCK))
        || own_text(&lines)
}

/// Where the request block's closing tag stands in `lines`, those below its
/// first one. Their count when the block runs to the end. The block ends at
/// the last closing tag that closes no block inside it. When the tags do not
/// pair up, it ends at the last closing tag, or with the text.
pub(crate) fn block_end(lines: &[&str]) -> usize {
    let mut inner = 0_usize;
    let mut end = None;
    for (i, l) in lines.iter().enumerate() {
        for (at, _) in l.match_indices('<') {
            let tag = &l[at..];
            if tag.starts_with("<details>") || tag.starts_with("<details ") {
                inner += 1;
            } else if tag.starts_with("</details>") {
                if inner > 0 {
                    inner -= 1;
                } else if at == 0 {
                    end = Some(i);
                }
            }
        }
    }
    let end = end.or_else(|| lines.iter().rposition(|l| l.starts_with("</details>")));
    end.unwrap_or(lines.len())
}

fn drop_first_blank(mut lines: Vec<&str>) -> Vec<&str> {
    if lines.first() == Some(&"") {
        lines.remove(0);
    }
    lines
}

/// The issue body with its surrounding blank lines dropped.
fn trimmed(body: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = body.lines().collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    drop_first_blank(lines)
}

const MARK: &str = "**Part of epic** ";

/// The epic a "Part of epic" line names. `None` for any other line. A number
/// needs the bold marks. A Jira key is read without them too, since Jira
/// returns bold text without its marks.
fn epic_line(line: &str) -> Option<ItemRef> {
    let marked = line.strip_prefix(MARK);
    if let Some(number) = marked.and_then(|r| r.strip_prefix('#')) {
        let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
        return digits.parse().ok().map(ItemRef::Number);
    }
    let rest = marked.or_else(|| line.strip_prefix("Part of epic "))?;
    let (word, tail) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
    if !(tail.is_empty() || tail.starts_with(" ·")) {
        return None;
    }
    match ItemRef::parse(word) {
        Ok(ItemRef::Key(key)) if key == word => Some(ItemRef::Key(key)),
        _ => None,
    }
}

/// `**Part of epic** #70` or `**Part of epic** KEY-1`. `#?` without an epic.
#[must_use]
pub fn epic_mark(epic: Option<&ItemRef>) -> String {
    format!(
        "{MARK}{}",
        epic.map_or_else(|| "#?".to_owned(), ItemRef::cite)
    )
}

/// The epic the first such line of an issue body names.
#[must_use]
pub fn epic_of(body: &str) -> Option<ItemRef> {
    trimmed(body).into_iter().find_map(epic_line)
}

/// The lines of `part`. None when the body holds no such part.
#[must_use]
pub fn part(body: &str, part: Part) -> Vec<String> {
    let lines = trimmed(body);
    let owned = |v: Vec<&str>| v.into_iter().map(str::to_owned).collect();
    match part {
        // A numbered line without digits, as an unfiled epic leaves it, is
        // still a slice line.
        Part::SliceLine => owned(
            lines
                .into_iter()
                .filter(|l| {
                    l.strip_prefix(MARK).is_some_and(|r| r.starts_with('#'))
                        || epic_line(l).is_some()
                })
                .take(1)
                .collect(),
        ),
        Part::Epic => epic_of(body).iter().map(ToString::to_string).collect(),
        Part::Spec => {
            if !assembled(&lines.join("\n")) {
                return Vec::new();
            }
            let mut on = false;
            let mut out = Vec::new();
            for l in lines.into_iter().take_while(|l| !l.contains(REQUEST_BLOCK)) {
                if l.starts_with("## Spec (rev")
                    || ["## Architecture", "## Requirements", "## Scenarios"].contains(&l)
                {
                    on = true;
                } else if l.starts_with("## ") || l.starts_with("<details>") {
                    on = false;
                }
                if on {
                    out.push(l.to_owned());
                }
            }
            out
        }
        Part::Request => {
            let Some(at) = lines.iter().position(|l| l.contains(REQUEST_BLOCK)) else {
                return if own_text(&lines) {
                    Vec::new()
                } else {
                    owned(lines)
                };
            };
            let below = &lines[at + 1..];
            owned(drop_first_blank(below[..block_end(below)].to_vec()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_request_inside_details_only_when_assembled() {
        let body = "## Goal\nx\n\n<details><summary>Original request</summary>\n\nplease retry\n</details>\n";
        assert_eq!(part(body, Part::Request), ["please retry"]);
        assert_eq!(part("\nplain\n\n", Part::Request), ["plain"]);
    }

    const BLOCK: &str =
        "<details><summary>Original request</summary>\n\nplease retry\n</details>\n";

    fn request(body: &str) -> Vec<String> {
        part(body, Part::Request)
    }

    fn whole(body: &str) -> Vec<&str> {
        body.trim_end().lines().collect()
    }

    /// RU-R-085 — a hand-written issue without the block is its own request.
    #[test]
    fn ut_request_without_a_block_is_the_whole_text() {
        let body =
            "## Goal\nbuild\n\n## Scenarios\n- the server restarts\n- **Setup** — a client\n";
        assert_eq!(request(body), whole(body));
        let logs = format!("{body}\n<details><summary>Logs</summary>\n\nlog\n</details>\n");
        assert_eq!(request(&logs), whole(&logs));
        assert_eq!(request(&format!("{logs}\n{BLOCK}")), ["please retry"]);
    }

    /// RU-E-043 — numbered scenario items or a spec heading mark ferrule's
    /// own body, which holds no request without the block.
    #[test]
    fn ut_an_issue_ferrule_wrote_gives_no_request() {
        let ticket = "## Goal\nx\n\n## Requirements\n- **R1** y\n\n## Scenarios\n";
        for item in ["- **S1** — Restart", "- S12 — Restart"] {
            let body = format!("{ticket}{item}\n");
            assert!(request(&body).is_empty(), "{body}");
        }
        assert!(request("## Spec (rev 1)\nx\n").is_empty());
        let outside = "## Scenarios\n- a\n## Notes\n- S1 — x\n";
        assert_eq!(request(outside), whole(outside));
    }

    /// RU-E-044 — nothing marks a ferrule body without scenarios.
    #[test]
    fn ut_a_ferrule_issue_without_scenarios_is_whole() {
        let body = "## Goal\nx\n\n## Requirements\n- **R1** y\n";
        assert_eq!(request(body), whole(body));
    }

    /// RU-R-086 — the brief reads nothing from the block.
    #[test]
    fn ut_spec_stops_at_the_original_request() {
        let body = "## Requirements\n- **R1** a\n\n<details><summary>Original request</summary>\n\n## Requirements\nold\n## Scenarios\nold\n## Architecture\nold\n</details>\n";
        assert_eq!(
            part(body, Part::Spec),
            ["## Requirements", "- **R1** a", ""]
        );
    }

    /// RU-R-088, RU-E-045 — a brief needs a mark that only ferrule writes.
    #[test]
    fn ut_a_brief_needs_a_mark_of_ferrule() {
        for body in [
            "## Scenarios\n- **S1** — Restart\n",
            "## Scenarios\n- S1 — Restart\n",
            "## Spec (rev 1)\nx\n",
            "**Status** in progress\n",
            &format!("## Requirements\n- **R1** y\n\n{BLOCK}"),
        ] {
            assert!(ferrule_wrote(body), "{body}");
        }
        for body in [
            "## Scenarios\nThe flow.\n",
            "## Scenarios\n- **Setup** — a client\n",
            "## Requirements\n- **R1** y\n",
        ] {
            assert!(!ferrule_wrote(body), "{body}");
        }
    }

    fn block(inner: &str) -> String {
        format!("## Goal\nx\n\n<details><summary>Original request</summary>\n\n{inner}")
    }

    /// RU-R-089 — blocks inside the request do not end it.
    #[test]
    fn ut_request_reads_past_nested_blocks() {
        let inner = [
            "see the log",
            "<details><summary>Log</summary>",
            "<details>",
            "deep",
            "</details>",
            "</details>",
            "<details><summary>One line</summary>x</details>",
            "after",
        ];
        let body = block(&format!("{}\n</details>\n", inner.join("\n")));
        assert_eq!(request(&body), inner);
        let later = format!("{body}\n<details><summary>Note</summary>\n\nlater\n</details>\n");
        assert_eq!(request(&later), inner);
    }

    /// RU-E-046 — tags that do not pair up drop no line of the request.
    #[test]
    fn ut_an_unbalanced_block_loses_nothing() {
        for inner in [
            vec!["a", "</details>", "b"],
            vec!["a", "the `</details>` tag", "b"],
            vec!["a", "the `<details>` tag", "b"],
            vec!["a", "<details>", "b"],
        ] {
            let body = block(&format!("{}\n</details>\n", inner.join("\n")));
            assert_eq!(request(&body), inner);
        }
        assert_eq!(
            request(&block("a\n<details>\nb\n")),
            ["a", "<details>", "b"]
        );
        assert_eq!(request(&block("a\nb\n")), ["a", "b"]);
    }

    #[test]
    fn ut_epic_and_slice_line() {
        let body = "**Part of epic** #70 · **Slice** 1 of 3\n";
        assert_eq!(part(body, Part::Epic), ["70"]);
        assert_eq!(
            part(body, Part::SliceLine),
            ["**Part of epic** #70 · **Slice** 1 of 3"]
        );
        assert!(part("x\n", Part::Epic).is_empty());
    }

    /// RU-R-079 — a slice line names its epic by number or by Jira key; a line
    /// that only looks like one names none.
    #[test]
    fn ut_epic_line_reads_numbers_and_keys() {
        let key = || Some(ItemRef::Key("KEY-1".to_owned()));
        let line = "**Part of epic** KEY-1 · **Slice** 1 of 3";
        assert_eq!(epic_of(line), key());
        assert_eq!(part(line, Part::Epic), ["KEY-1"]);
        assert_eq!(part(line, Part::SliceLine), [line]);
        assert_eq!(epic_of("intro\n**Part of epic** KEY-1\n"), key());
        assert_eq!(epic_of("**Part of epic** #70x"), Some(ItemRef::Number(70)));
        for other in [
            "Part of epic UTF-8 work",
            "Part of epic #70",
            "**Part of epic** KEY-1 and more",
            "**Part of epic** https://x/browse/KEY-1",
        ] {
            assert_eq!(epic_of(other), None, "{other}");
            assert!(part(other, Part::Epic).is_empty(), "{other}");
            assert!(part(other, Part::SliceLine).is_empty(), "{other}");
        }
        let unfiled = "**Part of epic** #? · **Slice** 1 of 3";
        assert_eq!(epic_of(unfiled), None);
        assert_eq!(part(unfiled, Part::SliceLine), [unfiled]);
    }

    /// RU-R-080, RU-R-081 — the written line names a numbered epic as `#<n>`
    /// and a Jira epic by its bare key; without an epic it holds `#?`.
    #[test]
    fn ut_epic_mark_cites_a_number_or_a_key() {
        assert_eq!(
            epic_mark(Some(&ItemRef::Number(70))),
            "**Part of epic** #70"
        );
        assert_eq!(
            epic_mark(Some(&ItemRef::Key("KEY-1".to_owned()))),
            "**Part of epic** KEY-1"
        );
        assert_eq!(epic_mark(None), "**Part of epic** #?");
    }

    /// RU-E-041 — a key line is read without the bold marks too.
    #[test]
    fn ut_epic_line_reads_a_key_without_bold_marks() {
        let line = "Part of epic KEY-1 · Slice 1 of 3 · Depends on none";
        assert_eq!(epic_of(line), Some(ItemRef::Key("KEY-1".to_owned())));
        assert_eq!(part(line, Part::Epic), ["KEY-1"]);
        assert_eq!(part(line, Part::SliceLine), [line]);
    }
}
