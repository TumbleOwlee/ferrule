//! Finds stage ids and agent names in the visible text of a body.

use crate::install;
use crate::issue::request;
use crate::markdown;

/// The names a PR or issue text may not say: every installed agent and
/// the orchestrator.
fn banned_names() -> impl Iterator<Item = String> {
    install::agent_names().chain(["orchestrator".to_owned()])
}

/// `s` when its trimmed content is a whole stage id or an agent name.
fn bare(s: &str) -> Option<String> {
    let t = s.trim();
    if stage_word(t).as_deref() == Some(t) {
        return Some(t.to_owned());
    }
    let lower = t.to_ascii_lowercase();
    banned_names().any(|a| a == lower).then_some(lower)
}

/// The agent name that comes first in `line` as a whole word.
fn agent_word(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    banned_names()
        .filter_map(|a| {
            let at = lower.match_indices(&a).map(|(i, _)| i).find(|&i| {
                (i == 0 || !is_word(b[i - 1])) && b.get(i + a.len()).is_none_or(|&c| !is_word(c))
            })?;
            Some((at, a))
        })
        .min()
        .map(|(_, a)| a)
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `text` without its "Original request" blocks.
fn without_request(text: &str) -> String {
    let mut kept: Vec<&str> = markdown::lines(text).collect();
    loop {
        let rest = kept.join("\n");
        let Some(start) = markdown::classified(&rest).position(|l| {
            !l.fenced
                && l.text
                    .starts_with("<details><summary>Original request</summary>")
        }) else {
            return rest;
        };
        let end = start + 1 + request::block_end(&kept[start + 1..]);
        kept.drain(start..kept.len().min(end + 1));
    }
}

/// The first stage id or agent name in the visible text. HTML comments, the
/// original request, and code (spans and fenced blocks) are not scanned,
/// except code whose whole content is a bare stage id or agent name.
#[must_use]
pub fn stage_ref(text: &str) -> Option<String> {
    let mut block: Option<String> = None;
    for line in markdown::classified(&without_request(text)) {
        if line.fenced {
            if line.delimiter {
                if let Some(buf) = block.take() {
                    if let Some(t) = bare(&buf) {
                        return Some(t);
                    }
                } else {
                    block = Some(String::new());
                }
            } else if let Some(buf) = block.as_mut() {
                buf.push_str(line.text);
                buf.push('\n');
            }
            continue;
        }
        let line = line.text;
        let visible = visible(line);
        if let Some(t) = stage_word(&visible) {
            return Some(t);
        }
        if let Some(agent) = agent_word(&visible) {
            return Some(agent);
        }
    }
    block.and_then(|buf| bare(&buf))
}

/// The line without HTML comments and without code spans, except a span
/// whose whole content is a bare stage id or agent name.
fn visible(line: &str) -> String {
    let mut s = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("<!--") {
        s.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
    }
    s.push_str(rest);
    let mut out = String::new();
    for (i, seg) in s.split('`').enumerate() {
        if i % 2 == 0 || bare(seg).is_some() {
            out.push_str(seg);
            out.push(' ');
        }
    }
    out
}

/// `s<digits>` as a whole word.
fn stage_word(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] != b's' || (i > 0 && is_word(b[i - 1])) {
            continue;
        }
        let d = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && b.get(i + 1 + d).is_none_or(|&c| !is_word(c)) {
            return Some(line[i..=i + d].to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GW-R-169, GW-E-067 — every installed agent's name is refused as a
    /// whole word only, the first one of a line.
    #[test]
    fn ut_only_a_whole_agent_name_is_named() {
        assert_eq!(
            stage_ref("ask fe-prober, then fe-checker").as_deref(),
            Some("fe-prober")
        );
        assert_eq!(
            stage_ref("`fe-checker` and fe-prober").as_deref(),
            Some("fe-checker")
        );
        assert_eq!(
            stage_ref("the coffee-author and fe-checker's note").as_deref(),
            Some("fe-checker")
        );
        // A hyphen ends a word.
        assert_eq!(
            stage_ref("see fe-author-late here").as_deref(),
            Some("fe-author")
        );
        assert_eq!(
            stage_ref("an orchestrator-only step").as_deref(),
            Some("orchestrator")
        );
        for longer in [
            "coffee-author",
            "fe-authoring",
            "orchestrators",
            "fe-checker_2",
        ] {
            assert_eq!(stage_ref(&format!("a {longer} here")), None, "{longer}");
            assert_eq!(stage_ref(&format!("a `{longer}` here")), None, "{longer}");
        }
    }

    /// GW-R-080, GW-R-081, GW-E-024 — code is skipped unless its whole content
    /// is a bare stage id or agent name.
    #[test]
    fn ut_stage_refs() {
        assert_eq!(stage_ref("Today s3 restarts it.").as_deref(), Some("s3"));
        assert_eq!(stage_ref("Today `s3` restarts it.").as_deref(), Some("s3"));
        assert_eq!(stage_ref("Today `docs/s3.md` restarts it."), None);
        assert_eq!(stage_ref("x <!-- s1 --> y"), None);
        assert_eq!(stage_ref("```\ns1\n```\n").as_deref(), Some("s1"));
        assert_eq!(stage_ref("Run `--tiers s2=batched,s3=skipped` now."), None);
        assert_eq!(
            stage_ref("the `fe-architect` said").as_deref(),
            Some("fe-architect")
        );
        assert_eq!(stage_ref("```\nferrule stage stop demo s2\n```\n"), None);
        assert_eq!(stage_ref("```sh\n  s4\n```\n").as_deref(), Some("s4"));
        assert_eq!(stage_ref("uses2 and s2x"), None);
        assert_eq!(
            stage_ref("the Fe-Architect said").as_deref(),
            Some("fe-architect")
        );
    }

    /// GW-R-162 — the scan skips the request past its nested blocks and reads
    /// what follows its closing tag.
    #[test]
    fn ut_stage_refs_skip_the_whole_request() {
        let block = |inner: &str| {
            format!("<details><summary>Original request</summary>\n\n{inner}\n</details>\n")
        };
        for inner in [
            "<details>\nx\n</details>\nship s3 now",
            "```\n</details>\n```\nship s3 now",
            "```\nlog",
        ] {
            assert_eq!(stage_ref(&block(inner)), None, "{inner}");
            let after = format!("{}\nthen s4\n", block(inner));
            assert_eq!(stage_ref(&after).as_deref(), Some("s4"), "{inner}");
        }
    }
}
