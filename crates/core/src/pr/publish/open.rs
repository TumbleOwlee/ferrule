//! The PR: opened as a draft or adopted once, its body kept in step with
//! the board.

use super::{Error, Form, ItemRef, Name, PrState, Run, Sync, Typed, body};
use crate::card::entry::Entry;

impl Run<'_> {
    /// Opens the draft PR from the rendered draft body unless the card has
    /// one. Its number and whether it was opened (or adopted) now. An open
    /// PR of the branch, one a crash left unrecorded, is adopted and its
    /// body synced, never opened twice.
    pub fn open_pr(&mut self) -> Result<(u64, bool), Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        if let Some(n) = self.run.read(|r| r.pr())? {
            return Ok((n, false));
        }
        let branch = self.run.read(|r| r.branch())?.ok_or(Error::NoBranch)?;
        let rendered = self.run.read(|r| {
            body::pr(
                r.reader(),
                self.run.layout,
                self.run.slug,
                Form::Draft,
                &self.config.main_branch,
            )
        })?;
        let body = rendered.fit(self.hosts.code.body_limit())?;
        let adopted = self.hosts.code.find_open(&branch)?;
        let n = match adopted {
            Some(n) => n,
            None => self.hosts.code.create_draft(
                &branch,
                &self.config.main_branch,
                &rendered.title,
                &body,
            )?,
        };
        self.run.set("pr", &n.to_string())?;
        if !self
            .run
            .read(|r| r.events(&[Name::Pr]))?
            .iter()
            .any(|e| e.typed() == Typed::Pr(PrState::Draft))
        {
            self.run.log(&Entry::Pr(PrState::Draft))?;
        }
        if adopted.is_some() {
            self.sync_body()?;
        }
        Ok((n, true))
    }

    /// Re-renders the PR body, full form once `pr=ready` is logged, draft
    /// form before, and pushes it when it differs from the PR's. `None`
    /// while the run has no PR.
    pub fn sync_body(&mut self) -> Result<Option<Sync>, Error> {
        let Some(n) = self.run.read(|r| r.pr())? else {
            return Ok(None);
        };
        let form = if self.published()? {
            Form::Full
        } else {
            Form::Draft
        };
        let rendered = match self.run.read(|r| {
            body::pr(
                r.reader(),
                self.run.layout,
                self.run.slug,
                form,
                &self.config.main_branch,
            )
        }) {
            Ok(r) => r,
            Err(e) => match e.text_refusal("pr-body") {
                Some(r) => return Ok(Some(Sync::Refused(r))),
                None => return Err(e.into()),
            },
        };
        let body = match rendered.fit(self.hosts.code.body_limit()) {
            Ok(body) => body,
            Err(e) => match e.refusal("pr-body") {
                Some(r) => return Ok(Some(Sync::Failed(r.failed()))),
                None => return Err(e.into()),
            },
        };
        let pr = ItemRef::Number(n);
        // A PR that cannot be read is edited without the comparison, so the
        // edit gives the answer.
        let current = self.hosts.code.status(&pr);
        if current.is_ok_and(|s| s.body.trim_end() == body.trim_end()) {
            return Ok(Some(Sync::Unchanged));
        }
        self.hosts.code.edit(&pr, None, &body)?;
        Ok(Some(Sync::Pushed))
    }
}
