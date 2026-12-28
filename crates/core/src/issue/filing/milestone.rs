//! Filing on a tracker with milestones: the epic is a milestone, and issues
//! carry their links natively.

use super::{Action, Draft, EpicDraft, EpicId, Error, IssueFiling, Purpose, SliceOrigin};
use crate::artifacts::{self, Slice};
use crate::body::Metadata;
use crate::issue::changelog::{self, keep_changelog};
use crate::pr::publish::split_title;
use crate::remote::{self, Item, ItemRef, Milestones, NewIssue, SearchState};

const KEY: &str = "milestone";

/// [`IssueFiling`] over a tracker's [`Milestones`].
pub struct MilestoneFiling<'a> {
    tracker: &'a dyn Milestones,
}

fn epic_id(number: u64) -> EpicId {
    EpicId {
        key: KEY,
        id: ItemRef::Number(number),
    }
}

/// The milestone `epic` names; `None` for another tracker's epic.
fn number_of(epic: Option<&EpicId>) -> Option<u64> {
    epic.filter(|e| e.key == KEY).and_then(|e| e.id.number())
}

/// `https://host/o/r/issues/12` → `https://host/o/r/milestone/<m>`.
fn milestone_url(issue_url: &str, m: u64) -> Option<String> {
    let at = issue_url.rfind("/issues/")?;
    Some(format!("{}/milestone/{m}", &issue_url[..at]))
}

/// The issues of the slices `this` depends on.
fn blockers(this: &Slice, filed: &[Option<ItemRef>]) -> Result<Vec<ItemRef>, Error> {
    let mut out = Vec::new();
    for d in this
        .get("Depends on")
        .split(',')
        .map(str::trim)
        .filter(|d| !d.is_empty() && *d != "none")
    {
        let n: u32 = d.parse().map_err(|_| Error::BadDependency(d.to_owned()))?;
        let at = (n as usize).checked_sub(1);
        match at.and_then(|i| filed.get(i)).cloned().flatten() {
            Some(r) => out.push(r),
            None => return Err(Error::Unfiled(n)),
        }
    }
    Ok(out)
}

impl<'a> MilestoneFiling<'a> {
    /// Filing on `tracker`.
    #[must_use]
    pub fn new(tracker: &'a dyn Milestones) -> Self {
        MilestoneFiling { tracker }
    }

    /// Edits `n` only when its body or its title differs from the text.
    fn edit_if_changed(&self, n: &ItemRef, title: &str, body: &str) -> Result<(), Error> {
        let item = self.tracker.view(n)?;
        if item.body.trim_end() != body.trim_end() || !item.head.contains(&format!(" {title} [")) {
            self.tracker.edit(n, title, body)?;
        }
        Ok(())
    }

    /// Adds to `n` the `labels` it lacks, creating those the repository lacks.
    fn label_missing(&self, n: &ItemRef, labels: &[String]) -> Result<(), Error> {
        if labels.is_empty() {
            return Ok(());
        }
        let have = self.tracker.links(n)?.labels;
        let missing: Vec<String> = labels
            .iter()
            .filter(|l| !have.contains(l))
            .cloned()
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        self.tracker.ensure_labels(&missing)?;
        self.tracker.add_labels(n, &missing)?;
        Ok(())
    }

    fn adopt_or_create(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<(ItemRef, Action), Error> {
        if let Some(n) = self.tracker.find_open(title)? {
            self.edit_if_changed(&n, title, body)?;
            self.label_missing(&n, labels)?;
            return Ok((n, Action::Adopted));
        }
        let n = if labels.is_empty() {
            self.tracker.create(title, body)?
        } else {
            self.tracker.ensure_labels(labels)?;
            self.tracker.create_issue(&NewIssue {
                title,
                body,
                milestone: None,
                labels,
            })?
        };
        Ok((n, Action::Created))
    }

    /// Adopts the open issue titled `title` (inside `milestone` when given),
    /// else files it, labelled; an adopted one is edited only when its text
    /// differs and gets only the labels it lacks.
    fn file_linked(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
        milestone: Option<&(u64, String)>,
    ) -> Result<(ItemRef, Action), Error> {
        let found = match milestone {
            Some((m, _)) => self.tracker.find_open_in(*m, title)?,
            None => self.tracker.find_open(title)?,
        };
        if let Some(n) = found {
            self.edit_if_changed(&n, title, body)?;
            self.label_missing(&n, labels)?;
            return Ok((n, Action::Adopted));
        }
        if !labels.is_empty() {
            self.tracker.ensure_labels(labels)?;
        }
        let n = self.tracker.create_issue(&NewIssue {
            title,
            body,
            milestone: milestone.map(|(_, t)| t.as_str()),
            labels,
        })?;
        Ok((n, Action::Created))
    }

    /// A slice's issue inside milestone `m`, labelled.
    fn file_in_milestone(
        &self,
        m: u64,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<(ItemRef, Action), Error> {
        if let Some(n) = self.tracker.find_open_in(m, title)? {
            self.edit_if_changed(&n, title, body)?;
            self.label_missing(&n, labels)?;
            return Ok((n, Action::Adopted));
        }
        let milestone = self.tracker.get(m)?;
        if !labels.is_empty() {
            self.tracker.ensure_labels(labels)?;
        }
        let n = self.tracker.create_issue(&NewIssue {
            title,
            body,
            milestone: Some(&milestone.title),
            labels,
        })?;
        Ok((n, Action::Created))
    }

    /// A follow-up: in the milestone its draft names when the run is a slice
    /// run.
    fn file_follow_up(
        &self,
        draft: &Draft<'_>,
        slice_run: bool,
    ) -> Result<(ItemRef, Action), Error> {
        let d = artifacts::draft(draft.text);
        let milestone = match d.milestone.as_deref() {
            Some(title) if slice_run => {
                let found = self
                    .tracker
                    .list(SearchState::All)?
                    .into_iter()
                    .find(|m| m.title == title)
                    .ok_or_else(|| remote::Error::NotFound(title.to_owned()))?;
                if !found.open {
                    return Err(Error::EpicClosed(epic_id(found.number)));
                }
                Some((found.number, found.title))
            }
            _ => None,
        };
        self.file_linked(&d.title, &d.body, draft.labels, milestone.as_ref())
    }

    /// The `blocked by` links of a slice's issue `n` it lacks.
    fn link_blockers(&self, blockers: Vec<ItemRef>, n: &ItemRef) -> Result<(), Error> {
        let have = self.tracker.links(n)?.blocked_by;
        for b in blockers {
            if !have.iter().any(|h| h.reference == b) {
                self.tracker.add_blocked_by(n, &b)?;
            }
        }
        Ok(())
    }

    /// One changelog entry on milestone `m` for split-off `n`, once.
    fn note_split(&self, m: u64, n: &ItemRef, title: &str, now: &str) -> Result<(), Error> {
        let sum = crate::install::hash(&format!("split:{n}"));
        let current = self.tracker.get(m)?;
        if changelog::has_entry(&current.description, &sum) {
            return Ok(());
        }
        let login = self.tracker.login()?;
        let decision = format!("Split off {}", n.cite());
        let entry = changelog::Entry {
            at: now,
            author: &login,
            decision: &decision,
            summary: title,
            sum: &sum,
        };
        let description = changelog::append(&current.description, &entry);
        self.tracker.set_description(m, &description)?;
        Ok(())
    }

    /// Finds, adopts or creates the milestone titled `title`, its
    /// description `body` above the changelog it already holds.
    fn settle_milestone(
        &self,
        from_card: Option<u64>,
        title: &str,
        body: &str,
    ) -> Result<(u64, Action), Error> {
        let found = if let Some(n) = from_card {
            Some(self.tracker.get(n)?)
        } else {
            self.tracker
                .list(SearchState::All)?
                .into_iter()
                .find(|m| m.title == title)
        };
        let Some(m) = found else {
            let made = self
                .tracker
                .create_milestone(title, &keep_changelog(body, ""))?;
            return Ok((made.number, Action::Created));
        };
        if !m.open {
            return Err(Error::EpicClosed(epic_id(m.number)));
        }
        let description = keep_changelog(body, &m.description);
        if description == m.description {
            return Ok((m.number, Action::Recorded));
        }
        self.tracker.set_description(m.number, &description)?;
        let action = if from_card.is_some() {
            Action::Edited
        } else {
            Action::Adopted
        };
        Ok((m.number, action))
    }
}

impl IssueFiling for MilestoneFiling<'_> {
    fn metadata(&self) -> Metadata {
        Metadata::Native
    }

    fn file(&self, draft: &Draft<'_>) -> Result<(ItemRef, Action), Error> {
        match draft.purpose {
            Purpose::Run { rewrite } => {
                let (title, body) = split_title(draft.text);
                let Some(n) = rewrite else {
                    return self.adopt_or_create(&title, &body, draft.labels);
                };
                self.edit_if_changed(n, &title, &body)?;
                self.label_missing(n, draft.labels)?;
                Ok((n.clone(), Action::Edited))
            }
            Purpose::Slice { slice, filed, epic } => {
                let (title, body) = split_title(draft.text);
                blockers(slice.ok_or(Error::NoSlices)?, filed)?;
                let m = number_of(epic).ok_or(Error::NoEpic)?;
                self.file_in_milestone(m, &title, &body, draft.labels)
            }
            Purpose::FollowUp { slice_run, .. } => self.file_follow_up(draft, slice_run),
            Purpose::Split { epic, .. } => {
                let d = artifacts::draft(draft.text);
                let milestone = match number_of(epic) {
                    Some(m) => Some((m, self.tracker.get(m)?.title)),
                    None => None,
                };
                self.file_linked(&d.title, &d.body, draft.labels, milestone.as_ref())
            }
        }
    }

    fn link(&self, draft: &Draft<'_>, issue: &ItemRef, now: &str) -> Result<(), Error> {
        match draft.purpose {
            Purpose::Run { .. } => Ok(()),
            Purpose::Slice { slice, filed, .. } => {
                self.link_blockers(blockers(slice.ok_or(Error::NoSlices)?, filed)?, issue)
            }
            Purpose::FollowUp { of, .. } => {
                if !self.tracker.links(issue)?.relates_to.contains(of) {
                    self.tracker.add_relates_to(issue, of)?;
                }
                Ok(())
            }
            Purpose::Split { of, epic } => {
                if self.tracker.links(issue)?.parent.is_none() {
                    self.tracker.set_parent(issue, of)?;
                }
                if let Some(m) = number_of(epic) {
                    let title = artifacts::draft(draft.text).title;
                    self.note_split(m, issue, &title, now)?;
                }
                Ok(())
            }
        }
    }

    fn file_epic(&self, draft: &EpicDraft<'_>) -> Result<(EpicId, Action), Error> {
        let (title, body) = split_title(draft.text);
        let (m, action) = self.settle_milestone(number_of(draft.epic), &title, &body)?;
        Ok((epic_id(m), action))
    }

    fn retire(&self, draft: &EpicDraft<'_>, epic: &EpicId) -> Result<Option<ItemRef>, Error> {
        let Some(i) = draft.reuse.or(draft.named) else {
            return Ok(None);
        };
        if self.tracker.links(i)?.open {
            let to = self
                .tracker
                .view(i)?
                .url
                .as_deref()
                .zip(epic.id.number())
                .and_then(|(u, m)| milestone_url(u, m))
                .unwrap_or_else(|| format!("milestone {}", epic.id.cite()));
            self.tracker.close(i, &format!("Moved to {to}.\n"))?;
        }
        Ok(Some(i.clone()))
    }

    fn amend_epic(
        &self,
        epic: &EpicId,
        change: Option<&str>,
        now: &str,
    ) -> Result<Option<(EpicId, Action)>, Error> {
        let m = number_of(Some(epic)).ok_or(Error::NoEpic)?;
        let raw = change.ok_or(Error::NoChange)?;
        let change = changelog::parse(raw).ok_or(Error::NoChange)?;
        let sum = crate::install::hash(raw);
        let current = self.tracker.get(m)?;
        if changelog::has_entry(&current.description, &sum) {
            return Ok(Some((epic.clone(), Action::Recorded)));
        }
        let login = self.tracker.login()?;
        let entry = changelog::Entry {
            at: now,
            author: &login,
            decision: &change.decision,
            summary: &change.summary,
            sum: &sum,
        };
        let description = changelog::apply(&current.description, &change, &entry)
            .map_err(|e| Error::EpicStale(e.0))?;
        self.tracker.set_description(m, &description)?;
        Ok(Some((epic.clone(), Action::Edited)))
    }

    fn label(&self, issue: &ItemRef, labels: &[String]) -> Result<(), Error> {
        self.label_missing(issue, labels)
    }

    fn slice_of(&self, issue: &ItemRef, _item: &Item) -> Result<Option<SliceOrigin>, Error> {
        let links = self.tracker.links(issue)?;
        let Some(m) = links.milestone else {
            return Ok(None);
        };
        let issues = self.tracker.issues_in(m.number)?;
        let at = issues.iter().position(|i| Some(*i) == issue.number());
        let rank = u32::try_from(at.unwrap_or(issues.len()) + 1).unwrap_or(u32::MAX);
        Ok(Some(SliceOrigin {
            epic: epic_id(m.number),
            rank: Some(rank),
            text: m.description,
            line: Vec::new(),
            blockers: links
                .blocked_by
                .into_iter()
                .filter(|b| b.open)
                .map(|b| b.cite)
                .collect(),
            unreadable: links.unreadable,
        }))
    }

    fn epics(&self) -> Result<Vec<(EpicId, String)>, Error> {
        Ok(self
            .tracker
            .list(SearchState::Open)?
            .into_iter()
            .map(|m| (epic_id(m.number), m.title))
            .collect())
    }

    fn epic_text(&self, id: &ItemRef) -> Result<String, Error> {
        let n = id
            .number()
            .ok_or_else(|| remote::Error::NotFound(id.to_string()))?;
        Ok(self.tracker.get(n)?.description)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::IssueLinks;
    use crate::remote::fake::FakeTracker;

    /// Pins that the epic closes the issue given on this call before the one
    /// the run was started on, and only an open one, and answers either.
    #[test]
    fn ut_retire_closes_the_reused_issue() {
        let tracker = FakeTracker::default();
        {
            let mut s = tracker.0.borrow_mut();
            for (n, open) in [(11, true), (12, true), (13, false)] {
                s.links.insert(
                    n,
                    IssueLinks {
                        open,
                        ..IssueLinks::default()
                    },
                );
            }
        }
        let filing = MilestoneFiling::new(&tracker);
        let (reused, named, closed) = (
            ItemRef::Number(11),
            ItemRef::Number(12),
            ItemRef::Number(13),
        );
        let retire = |reuse, named| {
            let draft = EpicDraft {
                text: "",
                epic: None,
                issue: None,
                reuse,
                named,
            };
            filing.retire(&draft, &epic_id(3)).unwrap()
        };
        assert_eq!(retire(Some(&reused), Some(&named)), Some(reused.clone()));
        assert_eq!(tracker.calls(), ["links 11", "view 11", "close 11"]);
        tracker.0.borrow_mut().calls.clear();
        assert_eq!(retire(None, Some(&named)), Some(named.clone()));
        assert_eq!(tracker.calls(), ["links 12", "view 12", "close 12"]);
        tracker.0.borrow_mut().calls.clear();
        assert_eq!(retire(Some(&closed), Some(&named)), Some(closed.clone()));
        assert_eq!(tracker.calls(), ["links 13"]);
        assert_eq!(retire(None, None), None);
    }
}
