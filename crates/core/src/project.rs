//! Where the project a command acts on lives. Each is resolved once per
//! process: a command runs in one place.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::artifacts::RunDir;

/// The directory ferrule keeps its files in, at the project root.
pub const DIR: &str = ".ferrule";

/// The project root: `$CLAUDE_PROJECT_DIR` when the agent host sets it,
/// else the top of the checkout holding the current directory. At that
/// top (or outside git) it is an empty path, so paths joined onto it print
/// relative (`docs/specs/…`, never `./docs/specs/…`). From a subdirectory
/// it is the top's absolute path, so a command finds the same files there.
#[must_use]
pub fn root() -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(dir) = std::env::var_os("CLAUDE_PROJECT_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir);
        }
        let here = std::env::current_dir()
            .ok()
            .and_then(|d| d.canonicalize().ok());
        match crate::git::toplevel(Path::new("")) {
            Some(top) if top.canonicalize().ok() != here => top,
            _ => PathBuf::new(),
        }
    })
    .clone()
}

/// The project's spec tree, `docs/specs/` under [`root`].
#[must_use]
pub fn specs_dir() -> PathBuf {
    root().join("docs").join("specs")
}

/// The main checkout holding [`root`]: its git common directory's parent,
/// so a command run inside a run's worktree reaches the one board. Outside
/// git, [`root`] itself.
#[must_use]
pub fn main_checkout() -> PathBuf {
    static MAIN: OnceLock<PathBuf> = OnceLock::new();
    MAIN.get_or_init(|| {
        let root = root();
        crate::git::out(
            &root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .and_then(|common| Path::new(&common).parent().map(Path::to_path_buf))
        .unwrap_or(root)
    })
    .clone()
}

/// The checkout holding [`root`] — a worktree's own top level, not the
/// main checkout's — for commands that read or write committed files.
/// Outside git, [`root`] itself.
#[must_use]
pub fn toplevel() -> PathBuf {
    static TOP: OnceLock<PathBuf> = OnceLock::new();
    TOP.get_or_init(|| {
        let root = root();
        crate::git::toplevel(&root).unwrap_or(root)
    })
    .clone()
}

/// Where a run's files live under the main checkout.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The project root of the main checkout.
    pub root: PathBuf,
}

impl Layout {
    /// The layout of the project at `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Layout { root }
    }

    /// `.ferrule/runs/<slug>/`, the run's agent-written artifacts.
    #[must_use]
    pub fn run_dir(&self, slug: &str) -> PathBuf {
        self.root.join(DIR).join("runs").join(slug)
    }

    /// The run's directory, read by artifact.
    #[must_use]
    pub fn run(&self, slug: &str) -> RunDir {
        RunDir::new(self.run_dir(slug))
    }

    /// `.ferrule/worktrees/<slug>/`, the run's git worktree.
    #[must_use]
    pub fn worktree(&self, slug: &str) -> PathBuf {
        self.root.join(DIR).join("worktrees").join(slug)
    }

    /// `.ferrule/scratch/<slug>/`, the run's throwaway checkout of the main branch.
    #[must_use]
    pub fn scratch(&self, slug: &str) -> PathBuf {
        self.root.join(DIR).join("scratch").join(slug)
    }

    /// A path as a card states it: absolute, or under the main checkout. An empty one is the main checkout.
    #[must_use]
    pub fn resolve(&self, path: &str) -> PathBuf {
        if path.is_empty() {
            return self.root.clone();
        }
        self.root.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GA-E-057 — an empty path is the root itself, without a trailing slash.
    #[test]
    fn ut_resolve_of_an_empty_path_is_the_root() {
        let layout = Layout {
            root: PathBuf::from("/project"),
        };

        assert_eq!(layout.resolve("").as_os_str(), "/project");
        assert_eq!(layout.resolve("work/two").as_os_str(), "/project/work/two");
        assert_eq!(layout.resolve("/elsewhere").as_os_str(), "/elsewhere");
    }
}
