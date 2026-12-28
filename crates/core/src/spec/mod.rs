//! The spec tree: `docs/specs/<area>/requirements.md` and `edge-cases.md`,
//! whose entries carry fixed IDs such as `MB-R-012`, `AUT-R-001` or `OC-E-003`.

pub mod diff;

use std::io;
use std::path::{Path, PathBuf};

use crate::markdown;

/// The two entry files of a spec area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryFile {
    /// `requirements.md`
    Requirements,
    /// `edge-cases.md`
    EdgeCases,
}

impl EntryFile {
    /// Both files, requirements first.
    pub const ALL: [EntryFile; 2] = [EntryFile::Requirements, EntryFile::EdgeCases];

    /// The file's name in an area's directory.
    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            EntryFile::Requirements => "requirements.md",
            EntryFile::EdgeCases => "edge-cases.md",
        }
    }
}

/// One requirement or edge case as a spec file states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecEntry {
    /// The entry's fixed ID.
    pub id: String,
    /// The `## ` heading the entry sits under, if any.
    pub heading: Option<String>,
    /// The entry's text.
    pub text: String,
}

/// Whether `s` is an area prefix: 2 to 5 capital letters.
#[must_use]
pub fn is_prefix(s: &str) -> bool {
    (2..=5).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// Length of the fixed ID at the start of `s`: 2 to 5 capital letters, `-`,
/// `R` or `E`, `-`, digits. A longer run of capitals is no ID.
pub(crate) fn fixed_id_len(s: &[u8]) -> Option<usize> {
    let k = s.iter().take_while(|c| c.is_ascii_uppercase()).count();
    if !(2..=5).contains(&k) {
        return None;
    }
    let shape = s.get(k) == Some(&b'-')
        && matches!(s.get(k + 1), Some(b'R' | b'E'))
        && s.get(k + 2) == Some(&b'-')
        && s.get(k + 3).is_some_and(u8::is_ascii_digit);
    shape.then(|| k + 3 + s[k + 3..].iter().take_while(|c| c.is_ascii_digit()).count())
}

/// Whether `s` is a whole fixed ID, `MB-R-001`.
#[must_use]
pub fn is_fixed_id(s: &str) -> bool {
    id_len(s) == Some(s.len())
}

/// The highest number of `<prefix>-<series>-<n>` in `text`, the series `R`
/// or `E`, with the digit count it was written with. Only whole words count.
#[must_use]
pub fn highest(prefix: &str, series: char, text: &str) -> Option<(u32, usize)> {
    let needle = format!("{prefix}-{series}-");
    let mut best: Option<(u32, usize)> = None;
    for (at, _) in text.match_indices(&needle) {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let tail = &text[at + needle.len()..];
        let (digits, after) = tail.split_at(tail.bytes().take_while(u8::is_ascii_digit).count());
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            continue;
        }
        if let Ok(n) = digits.parse::<u32>()
            && best.is_none_or(|(b, _)| n > b)
        {
            best = Some((n, digits.len()));
        }
    }
    best
}

fn id_len(s: &str) -> Option<usize> {
    fixed_id_len(s.as_bytes())
}

/// `**<ID>**` at the start of `s`: the ID and what follows the closing `**`.
fn bold_id(s: &str) -> Option<(&str, &str)> {
    let inner = s.strip_prefix("**")?;
    let len = id_len(inner)?;
    let rest = inner[len..].strip_prefix("**")?;
    Some((&inner[..len], rest))
}

/// The entry a line defines, in one of the three forms the specs use:
/// `**ID** — text`, `- **ID** — text`, or the table row `| **ID** | cell | … |`
/// whose cells are joined by ` — `.
fn entry_on_line(line: &str) -> Option<(&str, String)> {
    let listed = line.strip_prefix("- ").unwrap_or(line);
    if let Some((id, rest)) = bold_id(listed)
        && let Some(text) = rest.strip_prefix(" — ")
    {
        return Some((id, text.to_owned()));
    }
    let (id, rest) = bold_id(line.strip_prefix("| ")?)?;
    let cells = rest.strip_prefix(" |")?;
    let trimmed = cells.trim_end_matches(' ');
    let cells = trimmed
        .strip_suffix('|')
        .map_or(cells, |c| c.trim_end_matches(' '));
    let text = cells
        .split('|')
        .map(|c| c.trim_matches([' ', '\t']))
        .filter(|c| !c.is_empty())
        .collect::<Vec<_>>()
        .join(" — ");
    Some((id, text))
}

/// Every entry of one spec file, in file order.
#[must_use]
pub fn entries(text: &str) -> Vec<SpecEntry> {
    let mut heading: Option<String> = None;
    let mut out = Vec::new();
    for line in markdown::classified(text) {
        if line.fenced {
            continue;
        }
        let line = line.text;
        if let Some(h) = line.strip_prefix("## ") {
            heading = Some(h.to_owned());
            continue;
        }
        if let Some((id, text)) = entry_on_line(line) {
            out.push(SpecEntry {
                id: id.to_owned(),
                heading: heading.clone().filter(|h| !h.is_empty()),
                text,
            });
        }
    }
    out
}

/// The entry files of every area under `specs`, requirements of all areas
/// first, then edge cases. Areas in name order.
pub fn entry_files(specs: &Path) -> io::Result<Vec<(String, EntryFile, PathBuf)>> {
    let mut areas: Vec<_> = match std::fs::read_dir(specs) {
        Ok(dir) => dir
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    areas.sort();
    let mut out = Vec::new();
    for kind in EntryFile::ALL {
        for area in &areas {
            let path = specs.join(area).join(kind.file_name());
            if path.is_file() {
                out.push((area.clone(), kind, path));
            }
        }
    }
    Ok(out)
}

/// Every `*.md` file below `dir`, in path order. A symbolic link to a
/// directory is not followed, so a link to an ancestor cannot loop.
pub fn markdown_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// A line of a spec file that mentions `**<id>**`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdHit {
    /// The spec file.
    pub path: PathBuf,
    /// 1-based.
    pub line: usize,
    /// The whole line.
    pub text: String,
}

/// Every line below `dir` that carries `**<id>**`.
pub fn find_id(dir: &Path, id: &str) -> io::Result<Vec<IdHit>> {
    let needle = format!("**{id}**");
    let mut out = Vec::new();
    for path in markdown_files(dir)? {
        let text = std::fs::read_to_string(&path)?;
        for line in markdown::classified(&text) {
            if !line.fenced && line.text.contains(&needle) {
                out.push(IdHit {
                    path: path.clone(),
                    line: line.number,
                    text: line.text.to_owned(),
                });
            }
        }
    }
    Ok(out)
}

/// The fixed ID a line defines, in any form `entries` accepts.
#[must_use]
pub fn defined_id(line: &str) -> Option<&str> {
    entry_on_line(line).map(|(id, _)| id)
}

/// The fixed IDs the worktree's branch adds under `docs/specs/` that
/// `reference` (`origin/main`) now defines too: another run landed them
/// first. `None` when the branch shares no history with `reference`.
#[must_use]
pub fn collisions(worktree: &Path, reference: &str) -> Option<Vec<String>> {
    let base = crate::git::merge_base(worktree, "HEAD", reference)?;
    let diff = crate::git::out(worktree, &["diff", &base, "HEAD", "--", "docs/specs"])?;
    let added: std::collections::BTreeSet<&str> = diff
        .lines()
        .filter_map(|l| l.strip_prefix('+'))
        .filter_map(defined_id)
        .collect();
    let defined_in = |id: &str, tree: &str| {
        let pattern = format!("^(- |\\| )?\\*\\*{id}\\*\\*");
        crate::git::out(
            worktree,
            &["grep", "-h", "-E", &pattern, tree, "--", "docs/specs"],
        )
        .is_some_and(|hits| hits.lines().any(|l| defined_id(l) == Some(id)))
    };
    Some(
        added
            .into_iter()
            .filter(|id| !defined_in(id, &base) && defined_in(id, reference))
            .map(str::to_owned)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_entries_ignore_fenced_ids() {
        let text = "## A\n**MB-R-001** — real\n```\n**MB-R-002** — x\n```\n~~~\n**MB-R-003** — y\n```\n**MB-R-004** — z\n~~~\n**MB-R-005** — real\r\n";
        let ids: Vec<_> = entries(text).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["MB-R-001", "MB-R-005"]);
        let crlf = entries("## A\r\n**MB-R-001** — real\r\n");
        assert_eq!(crlf[0].text, "real");
    }

    #[test]
    fn ut_find_id_skips_fences() {
        let dir = std::env::temp_dir().join(format!("ferrule-find-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.md"),
            "**MB-R-001** — real\n~~~\n**MB-R-001** — in a fence\n~~~\n",
        )
        .unwrap();
        let hits = find_id(&dir, "MB-R-001").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);
    }

    #[test]
    fn ut_highest_needs_a_whole_word() {
        let text = "MB-R-007 and (MB-R-012), XMB-R-900, MB-R-901x, MB-E-050, MB-R-0013";
        assert_eq!(highest("MB", 'R', text), Some((13, 4)));
        assert_eq!(highest("MB", 'E', text), Some((50, 3)));
        assert_eq!(highest("TR", 'R', text), None);
        assert!(is_fixed_id("MB-R-001") && !is_fixed_id("MB-R-001x") && !is_fixed_id("R1"));
    }

    /// SP-R-001, SP-E-001 — a fixed ID has 2 to 5 capitals; a longer run is no ID.
    #[test]
    fn ut_id_shape() {
        assert_eq!(id_len("MB-R-002 x"), Some(8));
        assert_eq!(id_len("OC-E-1"), Some(6));
        assert_eq!(id_len("MB-X-002"), None);
        assert_eq!(id_len("Mb-R-002"), None);
        assert_eq!(id_len("MB-R-"), None);
        assert_eq!(id_len("AUT-R-001 x"), Some(9));
        assert_eq!(id_len("ABCDE-E-7"), Some(9));
        assert_eq!(id_len("A-R-1"), None);
        assert_eq!(id_len("ABCDEF-R-1"), None);
        assert_eq!(id_len("AuT-R-1"), None);
        assert!(is_prefix("MB"));
        assert!(is_prefix("ABCDE"));
        assert!(!is_prefix("A"));
        assert!(!is_prefix("ABCDEF"));
        assert!(!is_prefix("Ab"));
    }

    #[test]
    fn ut_entries_in_all_three_forms() {
        let text = "# Edge\n\n**MB-E-001** — A slow server times out.\n\n## Client\n| ID | Condition | Behavior |\n|---|---|---|\n| **MB-E-002** | Slow server | the poll is skipped |\n\n- **MB-E-003** — A slow write is retried once.\n**MB-E-004** without a dash\n";
        let got: Vec<_> = entries(text)
            .into_iter()
            .map(|e| (e.id, e.heading, e.text))
            .collect();
        assert_eq!(
            got,
            [
                ("MB-E-001".into(), None, "A slow server times out.".into()),
                (
                    "MB-E-002".into(),
                    Some("Client".into()),
                    "Slow server — the poll is skipped".into()
                ),
                (
                    "MB-E-003".into(),
                    Some("Client".into()),
                    "A slow write is retried once.".into()
                ),
            ]
        );
    }

    #[test]
    fn ut_table_row_without_closing_pipe() {
        assert_eq!(
            entry_on_line("| **MB-R-001** | a | b"),
            Some(("MB-R-001", "a — b".to_owned()))
        );
    }

    #[test]
    fn ut_defined_id_in_every_entry_form() {
        assert_eq!(defined_id("**MB-R-002** — x"), Some("MB-R-002"));
        assert_eq!(defined_id("- **MB-R-002** — x"), Some("MB-R-002"));
        assert_eq!(defined_id("| **MB-E-002** | a |"), Some("MB-E-002"));
        assert_eq!(defined_id("see **MB-R-002** — x"), None);
    }
}
