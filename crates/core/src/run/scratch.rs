//! The run's scratch checkout: a throwaway worktree of the main branch.

use std::ffi::OsStr;
use std::path::PathBuf;

use crate::git::{self, GitError};
use crate::project::Layout;
use crate::refusal::Refusal;
use crate::run::inspect::Error;
use crate::run::same_dir;
use crate::store::Reader;

/// The run's scratch checkout, detached at `main_branch`. An existing one is kept.
/// `Error::Refused` holds `scratch=refused reason=card|worktree`.
///
/// # Errors
/// The refusal above, or a failed database read.
pub fn create(
    r: &Reader<'_>,
    layout: &Layout,
    slug: &str,
    main_branch: &str,
) -> Result<PathBuf, Error> {
    if r.state(slug)?.is_none() {
        return Err(Error::Refused(Box::new(Refusal::card("scratch"))));
    }
    let path = layout.scratch(slug);
    if path.is_dir() && git::toplevel(&path).is_some_and(|top| same_dir(&top, &path)) {
        return Ok(path);
    }
    let _ = git::ok(&layout.root, &["worktree", "prune"]);
    let add = [
        OsStr::new("worktree"),
        OsStr::new("add"),
        OsStr::new("-q"),
        OsStr::new("--detach"),
        path.as_os_str(),
        OsStr::new(main_branch),
    ];
    git::run(&layout.root, &add).map_err(|e| Error::Refused(Box::new(failed(&e))))?;
    Ok(path)
}

/// Deletes it with its changes. Succeeds when there is none.
///
/// # Errors
/// Git could not remove it.
pub fn remove(layout: &Layout, slug: &str) -> Result<(), GitError> {
    let path = layout.scratch(slug);
    if !path.is_dir() {
        return Ok(());
    }
    let remove = [
        OsStr::new("worktree"),
        OsStr::new("remove"),
        OsStr::new("--force"),
        path.as_os_str(),
    ];
    git::run(&layout.root, &remove)?;
    Ok(())
}

/// The refusal for a git failure.
#[must_use]
pub fn failed(e: &GitError) -> Refusal {
    Refusal::new("scratch", "worktree")
        .detail(&e.stderr)
        .hint("fix what git names, then run it again")
}
