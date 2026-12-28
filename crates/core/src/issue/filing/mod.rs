//! Issue filing: what a tracker does with a run's epic and issues. Each
//! tracker hands out its own [`IssueFiling`], so a caller never asks what
//! the tracker can do.

use crate::body::Metadata;
use crate::remote::{self, Item, ItemRef};

mod milestone;
mod text;

pub use milestone::MilestoneFiling;
pub use text::TextFiling;

/// The epic a slice run belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicId {
    /// The card field, also the output word.
    pub key: &'static str,
    /// The milestone number, or the issue or key of a text epic.
    pub id: ItemRef,
}

/// What happened to what was filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A new issue or milestone.
    Created,
    /// The text of an existing one was replaced.
    Edited,
    /// An open issue with the same title, now the run's.
    Adopted,
    /// A comment was added.
    Commented,
    /// The card already names the issue. Nothing posted.
    Recorded,
}

impl Action {
    /// The word the status line prints.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Created => "created",
            Action::Edited => "edited",
            Action::Adopted => "adopted",
            Action::Commented => "commented",
            Action::Recorded => "recorded",
        }
    }
}

/// Filing issues and epics on one tracker.
pub trait IssueFiling {
    /// How issue bodies and stops word epics and links. Callers only pass
    /// it on.
    fn metadata(&self) -> Metadata;

    /// Adopts, edits or creates the issue.
    ///
    /// # Errors
    /// A host failure, or what `draft` names that the tracker cannot take.
    fn file(&self, draft: &Draft<'_>) -> Result<(ItemRef, Action), Error>;

    /// Adds the links a filed issue lacks. Safe to repeat.
    ///
    /// # Errors
    /// A host failure.
    fn link(&self, draft: &Draft<'_>, issue: &ItemRef, now: &str) -> Result<(), Error>;

    /// Files the run's epic.
    ///
    /// # Errors
    /// A host failure, or a closed epic.
    fn file_epic(&self, draft: &EpicDraft<'_>) -> Result<(EpicId, Action), Error>;

    /// Closes the issue the epic replaces. The issue the card then records.
    ///
    /// # Errors
    /// A host failure.
    fn retire(&self, draft: &EpicDraft<'_>, epic: &EpicId) -> Result<Option<ItemRef>, Error>;

    /// Writes a kept change into the epic's text. `None` when comments carry
    /// it.
    ///
    /// # Errors
    /// A host failure, an epic of another tracker, or a change that is
    /// absent or stale.
    fn amend_epic(
        &self,
        epic: &EpicId,
        change: Option<&str>,
        now: &str,
    ) -> Result<Option<(EpicId, Action)>, Error>;

    /// Adds to `issue` the `labels` it lacks.
    ///
    /// # Errors
    /// A host failure.
    fn label(&self, issue: &ItemRef, labels: &[String]) -> Result<(), Error>;

    /// The epic an existing issue is a slice of. `item` is that issue as
    /// `IssueTracker::view` read it.
    ///
    /// # Errors
    /// A host failure.
    fn slice_of(&self, issue: &ItemRef, item: &Item) -> Result<Option<SliceOrigin>, Error>;

    /// The open epics, each with its title.
    ///
    /// # Errors
    /// A host failure, or a tracker that lists none.
    fn epics(&self) -> Result<Vec<(EpicId, String)>, Error>;

    /// The text of the epic `id`: a milestone number, or a key on a tracker
    /// with keys.
    ///
    /// # Errors
    /// A host failure, or a tracker that has no such epic.
    fn epic_text(&self, id: &ItemRef) -> Result<String, Error>;
}

/// One issue to file.
#[derive(Debug, Clone, Copy)]
pub struct Draft<'a> {
    /// `# <title>` then the body.
    pub text: &'a str,
    /// The labels to put on the issue.
    pub labels: &'a [String],
    /// What it is filed as, which decides its links.
    pub purpose: Purpose<'a>,
}

/// What an issue is filed as.
#[derive(Debug, Clone, Copy)]
pub enum Purpose<'a> {
    /// `rewrite`: the issue whose text is replaced, the one given with
    /// `--issue`. `None` adopts an open issue of the same title or creates
    /// one.
    Run {
        /// The issue whose text is replaced.
        rewrite: Option<&'a ItemRef>,
    },
    /// `slice` is `None` when slices.md is missing.
    Slice {
        /// The slice to file.
        slice: Option<&'a crate::artifacts::Slice>,
        /// The issue of each slice in order. `None` where none is filed yet.
        filed: &'a [Option<ItemRef>],
        /// The epic the slice belongs to.
        epic: Option<&'a EpicId>,
    },
    /// `slice_run`: milestone filing puts the issue into the milestone its
    /// draft names, only for a slice run. Text filing ignores it.
    FollowUp {
        /// The run's tracking issue.
        of: &'a ItemRef,
        /// The run is a slice of an epic.
        slice_run: bool,
    },
    /// A change split off from a run.
    Split {
        /// The run's tracking issue.
        of: &'a ItemRef,
        /// The epic the run belongs to.
        epic: Option<&'a EpicId>,
    },
}

/// The epic to file.
#[derive(Debug, Clone, Copy)]
pub struct EpicDraft<'a> {
    /// `# <title>` then the body.
    pub text: &'a str,
    /// The epic the card already records, from an earlier filing.
    pub epic: Option<&'a EpicId>,
    /// The tracking issue the card already records. Text filing rewrites it
    /// when `reuse` is empty.
    pub issue: Option<&'a ItemRef>,
    /// The issue given with `--issue` on this call, before the other two.
    pub reuse: Option<&'a ItemRef>,
    /// The issue the run was started on. Milestone filing closes `reuse`,
    /// else this one, with a link to the epic.
    pub named: Option<&'a ItemRef>,
}

/// The epic an issue is a slice of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceOrigin {
    /// The epic.
    pub epic: EpicId,
    /// The slice's position in the epic, from 1. `None` where the tracker has no order.
    pub rank: Option<u32>,
    /// epic.md
    pub text: String,
    /// slice-line.md
    pub line: Vec<String>,
    /// Cites of the open blockers.
    pub blockers: Vec<String>,
    /// Open blockers the tracker counts but does not show.
    pub unreadable: u32,
}

/// Why nothing was filed.
#[derive(Debug)]
pub enum Error {
    /// The host failed.
    Remote(remote::Error),
    /// The epic to file into is closed.
    EpicClosed(EpicId),
    /// A kept change quotes an old text the epic no longer holds.
    EpicStale(String),
    /// The card records no epic of this tracker.
    NoEpic,
    /// The kept change is absent or does not parse.
    NoChange,
    /// A slice's `Depends on` names something that is no slice number.
    BadDependency(String),
    /// A slice depends on this slice, which has no issue yet.
    Unfiled(u32),
    /// The slice's links are to be read and slices.md is missing.
    NoSlices,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Remote(e) => write!(f, "{e}"),
            Error::EpicClosed(e) => write!(f, "the epic {} is closed", e.id),
            Error::EpicStale(t) => write!(f, "the epic no longer holds: {t}"),
            Error::NoEpic => f.write_str("the run's card has no epic"),
            Error::NoChange => f.write_str("no change to the epic is written"),
            Error::BadDependency(d) => write!(f, "`Depends on` names `{d}`, not a slice number"),
            Error::Unfiled(n) => write!(f, "slice {n} has no issue yet"),
            Error::NoSlices => f.write_str("slices.md is missing"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Remote(e) => Some(e),
            _ => None,
        }
    }
}

impl From<remote::Error> for Error {
    fn from(e: remote::Error) -> Self {
        Error::Remote(e)
    }
}
