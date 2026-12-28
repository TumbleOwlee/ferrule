//! Filing on a tracker without milestones: the epic is an issue, and the
//! links are lines of the issue text.

use std::fmt::Write as _;

use super::{Action, Draft, EpicDraft, EpicId, Error, IssueFiling, Purpose, SliceOrigin};
use crate::body::Metadata;
use crate::issue::request::{self, Part};
use crate::pr::publish::split_title;
use crate::remote::{self, IssueTracker, Item, ItemRef};

/// The card field of a slice's epic.
const SLICE_KEY: &str = "epic";

/// The card field of an epic run's own epic: its tracking issue.
const EPIC_KEY: &str = "issue";

/// [`IssueFiling`] over the plain issue operations of a tracker.
pub struct TextFiling<'a> {
    tracker: &'a dyn IssueTracker,
}

/// The comments of an issue, as `issue request --comments` prints them.
fn comments(item: &Item) -> String {
    let text = item.text();
    let after = text.split_once(" comment(s) ---\n").map_or("", |(_, r)| r);
    after.strip_prefix('\n').unwrap_or(after).to_owned()
}

impl<'a> TextFiling<'a> {
    /// Filing on `tracker`.
    #[must_use]
    pub fn new(tracker: &'a dyn IssueTracker) -> Self {
        TextFiling { tracker }
    }

    /// Adopts the user's open issue titled `title`, giving it `body`, else
    /// files a new one.
    fn adopt_or_create(&self, title: &str, body: &str) -> Result<(ItemRef, Action), Error> {
        if let Some(n) = self.tracker.find_open(title)? {
            self.tracker.edit(&n, title, body)?;
            return Ok((n, Action::Adopted));
        }
        Ok((self.tracker.create(title, body)?, Action::Created))
    }

    fn rewrite(&self, n: &ItemRef, title: &str, body: &str) -> Result<(ItemRef, Action), Error> {
        self.tracker.edit(n, title, body)?;
        Ok((n.clone(), Action::Edited))
    }

    /// A split-off: it names the slice's epic and its source, and the epic
    /// gets a comment naming it.
    fn file_split(
        &self,
        text: &str,
        of: &ItemRef,
        epic: Option<&EpicId>,
    ) -> Result<(ItemRef, Action), Error> {
        let source = of.cite();
        let (title, body) = split_title(text);
        let epic = epic.filter(|e| e.key == SLICE_KEY).map(|e| &e.id);
        let mut text = String::new();
        if let Some(e) = epic {
            let _ = write!(
                text,
                "{} · split from {source}\n\n",
                request::epic_mark(Some(e))
            );
        }
        text.push_str(body.trim_end());
        let _ = write!(text, "\n\nSplit from {source}\n");
        let (n, action) = self.adopt_or_create(&title, &text)?;
        if let (Some(e), Action::Created) = (epic, action) {
            let note = format!("Split off {} from {source}.\n", n.cite());
            self.tracker.comment(e, &note)?;
        }
        Ok((n, action))
    }

    fn unsupported(&self) -> Error {
        Error::Remote(remote::Error::Unsupported {
            host: self.tracker.name(),
            op: "milestones",
        })
    }
}

impl IssueFiling for TextFiling<'_> {
    fn metadata(&self) -> Metadata {
        Metadata::Prose
    }

    fn file(&self, draft: &Draft<'_>) -> Result<(ItemRef, Action), Error> {
        let (title, body) = split_title(draft.text);
        match draft.purpose {
            Purpose::Run { rewrite: Some(n) } => self.rewrite(n, &title, &body),
            Purpose::Run { rewrite: None } | Purpose::Slice { .. } => {
                self.adopt_or_create(&title, &body)
            }
            Purpose::FollowUp { of, .. } => {
                let body = format!("{}\n\nFound in {}\n", body.trim_end(), of.cite());
                self.adopt_or_create(&title, &body)
            }
            Purpose::Split { of, epic } => self.file_split(draft.text, of, epic),
        }
    }

    fn link(&self, _draft: &Draft<'_>, _issue: &ItemRef, _now: &str) -> Result<(), Error> {
        Ok(())
    }

    fn file_epic(&self, draft: &EpicDraft<'_>) -> Result<(EpicId, Action), Error> {
        let (title, body) = split_title(draft.text);
        let (n, action) = match draft.reuse.or(draft.issue) {
            Some(n) => self.rewrite(n, &title, &body)?,
            None => self.adopt_or_create(&title, &body)?,
        };
        Ok((
            EpicId {
                key: EPIC_KEY,
                id: n,
            },
            action,
        ))
    }

    fn retire(&self, _draft: &EpicDraft<'_>, epic: &EpicId) -> Result<Option<ItemRef>, Error> {
        Ok(Some(epic.id.clone()))
    }

    fn amend_epic(
        &self,
        epic: &EpicId,
        _change: Option<&str>,
        _now: &str,
    ) -> Result<Option<(EpicId, Action)>, Error> {
        if epic.key != SLICE_KEY {
            return Err(Error::NoEpic);
        }
        Ok(None)
    }

    fn label(&self, _issue: &ItemRef, _labels: &[String]) -> Result<(), Error> {
        Ok(())
    }

    fn slice_of(&self, _issue: &ItemRef, item: &Item) -> Result<Option<SliceOrigin>, Error> {
        let Some(id) = request::epic_of(&item.body) else {
            return Ok(None);
        };
        let epic = self.tracker.view(&id)?;
        let mut text = request::part(&epic.body, Part::Spec).join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&comments(&epic));
        Ok(Some(SliceOrigin {
            epic: EpicId { key: SLICE_KEY, id },
            rank: None,
            text,
            line: request::part(&item.body, Part::SliceLine),
            blockers: Vec::new(),
            unreadable: 0,
        }))
    }

    fn epics(&self) -> Result<Vec<(EpicId, String)>, Error> {
        Err(self.unsupported())
    }

    fn epic_text(&self, _id: &ItemRef) -> Result<String, Error> {
        Err(self.unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifacts::Slice;

    /// Pins that Jira refuses each filing with the operation it does not
    /// implement: the search before a new issue, or the edit of a named one.
    #[test]
    fn ut_text_filing_over_jira_refuses_as_unsupported() {
        let jira = remote::Jira::new(std::path::Path::new("."));
        let filing = TextFiling::new(&jira);
        let refused = |r: Result<(ItemRef, Action), Error>| match r {
            Err(Error::Remote(remote::Error::Unsupported { host, op })) => (host, op),
            other => panic!("not unsupported: {other:?}"),
        };
        let issue = ItemRef::Key("KEY-1".to_owned());
        let slice = Slice {
            n: 1,
            title: "One".to_owned(),
            fields: Vec::new(),
        };
        let file = |purpose| {
            refused(filing.file(&Draft {
                text: "# T\n\nbody\n",
                labels: &[],
                purpose,
            }))
        };
        assert_eq!(
            file(Purpose::Run { rewrite: None }),
            ("Jira", "issue search")
        );
        assert_eq!(
            file(Purpose::Run {
                rewrite: Some(&issue)
            }),
            ("Jira", "issue edit")
        );
        for purpose in [
            Purpose::Slice {
                slice: Some(&slice),
                filed: &[],
                epic: None,
            },
            Purpose::FollowUp {
                of: &issue,
                slice_run: true,
            },
            Purpose::Split {
                of: &issue,
                epic: None,
            },
        ] {
            assert_eq!(file(purpose), ("Jira", "issue search"));
        }
        let epic = |reuse, recorded| {
            let draft = EpicDraft {
                text: "# T\n\nbody\n",
                epic: None,
                issue: recorded,
                reuse,
                named: None,
            };
            match filing.file_epic(&draft) {
                Err(Error::Remote(remote::Error::Unsupported { host, op })) => (host, op),
                other => panic!("not unsupported: {other:?}"),
            }
        };
        assert_eq!(epic(None, None), ("Jira", "issue search"));
        assert_eq!(epic(Some(&issue), None), ("Jira", "issue edit"));
        assert_eq!(epic(None, Some(&issue)), ("Jira", "issue edit"));
    }
}
