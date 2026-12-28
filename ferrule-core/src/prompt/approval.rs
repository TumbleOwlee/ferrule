//! The approval marker: which of a run's files the user was last shown,
//! so the approval that follows records exactly those revisions.

use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::artifacts;
use crate::config::Thresholds;
use crate::markdown;
use crate::project::Layout;
use crate::store::{Board, Reader};

/// The run whose artifact `path` is: a direct child of
/// `.ferrule/runs/<slug>/`.
#[must_use]
pub fn run_of(layout: &Layout, path: &Path) -> Option<String> {
    let path = path.canonicalize().ok()?;
    let dir = path.parent()?;
    let runs = layout.run_dir("x").parent()?.canonicalize().ok()?;
    (dir.parent()? == runs).then(|| dir.file_name()?.to_str().map(str::to_owned))?
}

/// Whether a user-facing summary exceeds its cap: `(lines, bytes)` when it
/// does. Only `*.summary.md` and `*.verdict.md` are capped, and the stage
/// table of `plan.summary.md`, its first outside fenced code, counts towards
/// neither number.
#[must_use]
pub fn over_cap(path: &Path, text: &str, t: &Thresholds) -> Option<(usize, usize)> {
    let name = path.file_name()?.to_str()?;
    if !(name.ends_with(".summary.md") || name.ends_with(".verdict.md")) {
        return None;
    }
    // Lines as an editor shows them: a last line without a newline counts.
    let (mut lines, mut bytes, mut table) = (0, 0, false);
    // Only the first stage table outside fenced code is skipped.
    let mut open = name == "plan.summary.md";
    for (line, seen) in text.split_inclusive('\n').zip(markdown::classified(text)) {
        if table {
            table = line.starts_with('|');
        } else if open && !seen.fenced && !seen.delimiter && line.starts_with("| Stage |") {
            (table, open) = (true, false);
        }
        if !table {
            lines += 1;
            bytes += line.len();
        }
    }
    (lines > t.summary_max_lines || bytes > t.summary_max_bytes).then_some((lines, bytes))
}

/// Replaces the marker of every run among `files` with that run's files
/// from this call, in order. Returns each file's run.
pub fn record(
    db: &mut Board,
    layout: &Layout,
    files: &[PathBuf],
    now: &str,
) -> rusqlite::Result<Vec<Option<String>>> {
    let runs: Vec<Option<String>> = files.iter().map(|f| run_of(layout, f)).collect();
    db.write(|w| {
        let tx = w.conn();
        let mut cleared: Vec<&str> = Vec::new();
        for (file, run) in files.iter().zip(&runs) {
            let Some(run) = run else { continue };
            if !cleared.contains(&run.as_str()) {
                tx.execute("DELETE FROM approvals WHERE run = ?1", [run])?;
                cleared.push(run);
            }
            let rev = std::fs::read_to_string(file)
                .ok()
                .and_then(|t| artifacts::rev(&t));
            let abs = file.canonicalize().unwrap_or_else(|_| file.clone());
            tx.execute(
                "INSERT INTO approvals (run, pos, path, rev, shown_at)
             VALUES (?1, \
             (SELECT coalesce(max(pos), -1) + 1 FROM approvals WHERE run = ?1), \
             ?2, ?3, ?4)",
                params![run, abs.to_string_lossy(), rev, now],
            )?;
        }
        Ok::<_, rusqlite::Error>(())
    })?;
    Ok(runs)
}

/// The files the run's last stop showed, in order.
pub fn shown(r: &Reader<'_>, run: &str) -> rusqlite::Result<Vec<PathBuf>> {
    let mut st = r
        .conn()
        .prepare("SELECT path FROM approvals WHERE run = ?1 ORDER BY pos")?;
    st.query_map([run], |r| r.get::<_, String>(0).map(PathBuf::from))?
        .collect()
}

/// The approval marker of run `run`: `(shown_at, path)` per file, in the
/// order shown.
pub fn marker(r: &Reader<'_>, run: &str) -> rusqlite::Result<Vec<(String, PathBuf)>> {
    let mut st = r
        .conn()
        .prepare("SELECT shown_at, path FROM approvals WHERE run = ?1 ORDER BY pos")?;
    st.query_map([run], |r| {
        Ok((
            r.get::<_, String>(0)?,
            PathBuf::from(r.get::<_, String>(1)?),
        ))
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_marker_lists_shown_at_and_path_in_order() {
        let mut s = Board::memory().unwrap();
        for (run, pos, path, at) in [
            ("r", 1, "/b", "2026-10-04T11:50"),
            ("r", 0, "/a", "2026-10-04T11:50"),
            ("x", 0, "/c", "2026-10-04T11:51"),
        ] {
            s.raw()
                .execute(
                    "INSERT INTO approvals (run, pos, path, rev, shown_at) \
                     VALUES (?1, ?2, ?3, NULL, ?4)",
                    params![run, pos, path, at],
                )
                .unwrap();
        }
        assert_eq!(
            s.read(|r| marker(r, "r")).unwrap(),
            vec![
                ("2026-10-04T11:50".to_owned(), PathBuf::from("/a")),
                ("2026-10-04T11:50".to_owned(), PathBuf::from("/b")),
            ]
        );
        assert!(s.read(|r| marker(r, "none")).unwrap().is_empty());
    }

    #[test]
    fn ut_caps_only_summaries() {
        let t = Thresholds::default();
        let long = "- line\n".repeat(30);
        assert_eq!(
            over_cap(Path::new("plan.summary.md"), &long, &t),
            Some((30, 210))
        );
        assert_eq!(over_cap(Path::new("plan.md"), &long, &t), None);
        assert_eq!(over_cap(Path::new("review.verdict.md"), "ok\n", &t), None);
        // One line over the cap, the last without a newline.
        let over = "- line\n".repeat(t.summary_max_lines) + "- last";
        assert!(over_cap(Path::new("a.summary.md"), &over, &t).is_some());
    }

    /// GA-R-202 — the plan summary's stage table counts towards neither cap.
    #[test]
    fn ut_cap_skips_the_stage_table() {
        let t = Thresholds::default();
        let mut table = String::from("| Stage | What | Stop |\n|---|---|---|\n");
        for n in 0..74 {
            table.push_str(&["| s", &n.to_string(), " | A part of the work | — |\n"].concat());
        }
        let plan = Path::new("plan.summary.md");
        assert_eq!(over_cap(plan, &table, &t), None);
        assert!(over_cap(Path::new("architecture.summary.md"), &table, &t).is_some());
        let rest = "- line\n".repeat(26);
        let (before, after) = rest.split_at(7 * 3);
        let text = [before, &table, after].concat();
        assert_eq!(over_cap(plan, &text, &t), Some((26, rest.len())));
        // Only the first table outside fenced code is skipped.
        let fenced = ["```\n", &table, "```\n"].concat();
        assert_eq!(
            over_cap(plan, &fenced, &t),
            Some((fenced.lines().count(), fenced.len()))
        );
        let second = [&table, "\n", &table].concat();
        assert_eq!(
            over_cap(plan, &second, &t),
            Some((table.lines().count() + 1, table.len() + 1))
        );
    }
}
