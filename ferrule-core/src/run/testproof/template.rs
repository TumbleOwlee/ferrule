//! A test command's `run`, parsed once.
//!
//! Grammar, per argument: `{test}` alone is the test's name; an argument that
//! starts with `{`, ends with `}` and holds `{test}` between those braces is a
//! repeat group, its whitespace-separated words expanded once per name;
//! `{test<sep>}` (`<sep>` the non-empty text up to the next `}`) is a join of
//! all names by `<sep>`; anything else is literal text. Names enter through
//! `Escape`, which never touches the template's own text.

use std::borrow::Cow;

/// How a test name enters `run`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Escape {
    /// The name as given.
    #[default]
    AsGiven,
    /// Each regex metacharacter backslash-escaped; a `/` stays.
    Regex,
}

impl Escape {
    /// The name as it enters `run`.
    pub(crate) fn apply(self, name: &str) -> Cow<'_, str> {
        const META: &str = "\\^$.|?*+()[]{}";
        if self == Escape::AsGiven || !name.contains(|c| META.contains(c)) {
            return Cow::Borrowed(name);
        }
        let mut out = String::with_capacity(name.len() + 4);
        for c in name.chars() {
            if META.contains(c) {
                out.push('\\');
            }
            out.push(c);
        }
        Cow::Owned(out)
    }
}

/// A test command's `run`, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    args: Vec<Arg>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Arg {
    /// One argument: literal text, `{test}` and joins.
    Text(Vec<Piece>),
    /// A whole-argument `{…}` group: its words, each expanded once per name.
    Repeat(Vec<Vec<Piece>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Lit(String),
    Name,
    Join(String),
}

impl Template {
    /// Parses `run`.
    ///
    /// # Errors
    ///
    /// No `{test}` and no join anywhere, or a `{test}` outside a repeat group
    /// in a `run` holding a repeat group or a join.
    pub fn parse(run: &[String]) -> Result<Template, String> {
        let args: Vec<Arg> = run.iter().map(|a| parse_arg(a)).collect();
        let any = |f: fn(&Piece) -> bool| args.iter().any(|a| arg_pieces(a).into_iter().any(f));
        if !any(|p| matches!(p, Piece::Name | Piece::Join(_))) {
            return Err("test command needs a {test} argument".to_owned());
        }
        let batches = args.iter().any(|a| matches!(a, Arg::Repeat(_)))
            || any(|p| matches!(p, Piece::Join(_)));
        let plain = args
            .iter()
            .any(|a| matches!(a, Arg::Text(p) if p.contains(&Piece::Name)));
        if batches && plain {
            return Err("test command mixes {test} with a repeat group or join".to_owned());
        }
        Ok(Template { args })
    }

    /// Whether `run` holds a repeat group or a join.
    #[must_use]
    pub fn batches(&self) -> bool {
        self.args.iter().any(|a| match a {
            Arg::Repeat(_) => true,
            Arg::Text(p) => p.iter().any(|p| matches!(p, Piece::Join(_))),
        })
    }

    /// The arguments for `names`: groups repeat per name, joins join all
    /// names, `{test}` takes the first.
    #[must_use]
    pub fn argv(&self, names: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for arg in &self.args {
            match arg {
                Arg::Text(p) => out.push(render(p, names, names.first().copied().unwrap_or(""))),
                Arg::Repeat(words) => {
                    for name in names {
                        out.extend(words.iter().map(|w| render(w, names, name)));
                    }
                }
            }
        }
        out
    }
}

fn arg_pieces(arg: &Arg) -> Vec<&Piece> {
    match arg {
        Arg::Text(p) => p.iter().collect(),
        Arg::Repeat(words) => words.iter().flatten().collect(),
    }
}

fn render(pieces: &[Piece], all: &[&str], name: &str) -> String {
    let mut s = String::new();
    for p in pieces {
        match p {
            Piece::Lit(l) => s.push_str(l),
            Piece::Name => s.push_str(name),
            Piece::Join(sep) => s.push_str(&all.join(sep)),
        }
    }
    s
}

fn parse_arg(a: &str) -> Arg {
    if a != "{test}" && a.len() >= 2 && a.starts_with('{') && a.ends_with('}') {
        let inner = &a[1..a.len() - 1];
        if inner.contains("{test}") {
            return Arg::Repeat(inner.split_whitespace().map(pieces).collect());
        }
    }
    Arg::Text(pieces(a))
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("{test") {
        lit.push_str(&rest[..at]);
        let after = &rest[at + 5..];
        if let Some(stripped) = after.strip_prefix('}') {
            flush(&mut out, &mut lit);
            out.push(Piece::Name);
            rest = stripped;
        } else if let Some(end) = after.find('}') {
            flush(&mut out, &mut lit);
            out.push(Piece::Join(after[..end].to_owned()));
            rest = &after[end + 1..];
        } else {
            lit.push_str("{test");
            rest = after;
        }
    }
    lit.push_str(rest);
    flush(&mut out, &mut lit);
    out
}

fn flush(out: &mut Vec<Piece>, lit: &mut String) {
    if !lit.is_empty() {
        out.push(Piece::Lit(std::mem::take(lit)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| (*a).to_owned()).collect()
    }

    fn parse(args: &[&str]) -> Template {
        Template::parse(&run(args)).expect("parses")
    }

    fn refused(args: &[&str]) -> String {
        Template::parse(&run(args)).expect_err("refused")
    }

    const NEEDS: &str = "test command needs a {test} argument";
    const MIXES: &str = "test command mixes {test} with a repeat group or join";

    /// GW-R-130 — a repeat group expands once per name into its words.
    #[test]
    fn ut_repeat_group_expands_once_per_name() {
        let t = parse(&["vt", "{-t {test}}"]);
        assert_eq!(t.argv(&["A", "B"]), run(&["vt", "-t", "A", "-t", "B"]));
        let t = parse(&["vt", "{--filter={test}}"]);
        assert_eq!(
            t.argv(&["A", "B"]),
            run(&["vt", "--filter=A", "--filter=B"])
        );
    }

    /// GW-R-130 — a whole `{test}` argument is no group.
    #[test]
    fn ut_whole_test_argument_is_no_group() {
        let t = parse(&["vt", "{test}"]);
        assert_eq!(t.argv(&["A"]), run(&["vt", "A"]));
        assert!(!t.batches());
    }

    /// GW-R-131 — a join expands in place to the names joined by its separator.
    #[test]
    fn ut_join_expands_in_place() {
        let t = parse(&["go", "-run=^({test|})$"]);
        assert_eq!(t.argv(&["A", "B"]), run(&["go", "-run=^(A|B)$"]));
        let t = parse(&["x", "{test or }"]);
        assert_eq!(t.argv(&["A", "B"]), run(&["x", "A or B"]));
    }

    /// GW-E-031 — a command needs `{test}` or a join.
    #[test]
    fn ut_template_needs_a_name_or_join() {
        assert_eq!(refused(&["make"]), NEEDS);
        assert_eq!(refused(&[]), NEEDS);
        assert_eq!(refused(&["{test"]), NEEDS);
        assert!(Template::parse(&run(&["{test|}"])).is_ok());
    }

    /// GW-E-047 — a braced argument holding `{test}` is a group.
    #[test]
    fn ut_braced_argument_holding_test_is_a_group() {
        let t = parse(&["{x{test}y}"]);
        assert_eq!(t.argv(&["A", "B"]), run(&["xAy", "xBy"]));
        let t = parse(&["{a}{test}"]);
        assert_eq!(t.argv(&["A"]), run(&["{a}A"]));
        assert!(!t.batches());
    }

    /// GW-E-048 — a join passes names as given.
    #[test]
    fn ut_join_passes_names_unescaped() {
        let t = parse(&["{test|}"]);
        assert_eq!(t.argv(&["a.b", "c*"]), run(&["a.b|c*"]));
    }

    /// GW-E-049 — a group splits on whitespace.
    #[test]
    fn ut_repeat_group_splits_on_whitespace() {
        let t = parse(&["{--name=x y {test}}"]);
        assert_eq!(t.argv(&["A"]), run(&["--name=x", "y", "A"]));
    }

    /// GW-E-050 — `{test` followed by text up to `}` is a join.
    #[test]
    fn ut_test_followed_by_text_is_a_join() {
        let t = parse(&["{test_name}"]);
        assert_eq!(t.argv(&["A", "B"]), run(&["A_nameB"]));
        assert!(t.batches());
    }

    /// GW-E-051 — a plain `{test}` beside a group or join is refused.
    #[test]
    fn ut_plain_test_beside_a_group_or_join_is_refused() {
        assert_eq!(refused(&["x", "{test}", "{test|}"]), MIXES);
        assert_eq!(refused(&["{test},{test|}"]), MIXES);
        assert_eq!(refused(&["{-t {test}}", "{test}"]), MIXES);
        assert!(Template::parse(&run(&["{-t {test}}", "{test|,}"])).is_ok());
    }

    /// GW-E-052 — a join inside a group's word joins all names each repetition.
    #[test]
    fn ut_join_inside_a_group_repeats_all_names() {
        let t = parse(&["{-t {test} -j {test,}}"]);
        assert_eq!(
            t.argv(&["A", "B"]),
            run(&["-t", "A", "-j", "A,B", "-t", "B", "-j", "A,B"])
        );
    }

    /// S4 — a join given one name reads as that name.
    #[test]
    fn ut_join_of_one_name() {
        let t = parse(&["npx", "vitest", "run", "-t", "{test|}"]);
        assert_eq!(t.argv(&["A"]), run(&["npx", "vitest", "run", "-t", "A"]));
    }

    /// GW-R-132 — each of the 14 regex metacharacters gets a backslash, nothing else changes.
    #[test]
    fn ut_escape_regex_backslashes_each_metacharacter() {
        let name = "a\\^$.|?*+()[]{}b";
        assert_eq!(Escape::Regex.apply(name), r"a\\\^\$\.\|\?\*\+\(\)\[\]\{\}b");
        assert_eq!(Escape::AsGiven.apply(name), name);
    }

    /// GW-E-055 — a `/` stays unescaped, so go's `-run` reads it as a subtest separator.
    #[test]
    fn ut_escape_regex_leaves_a_slash() {
        assert_eq!(Escape::Regex.apply("TestX/sub.case"), r"TestX/sub\.case");
    }
}
