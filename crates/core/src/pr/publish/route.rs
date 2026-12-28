//! PR review feedback routed back to the stages that own the commented
//! files.

use super::{Error, ItemRef, Run, Sync, board};
use crate::artifacts::Artifact;
use crate::card::board::Cause;
use crate::card::entry::Entry;
use crate::card::stage::StageCard;

impl Run<'_> {
    /// Fetches the PR's open threads into the run's pr-feedback.md and, with
    /// any, logs `feedback=<count>` and moves the stages owning their files
    /// back to inprogress (a file no stage lists goes to the last stage).
    /// The PR, the thread count, the stages moved and, when any moved, the
    /// PR body's sync.
    pub fn route_feedback(&mut self) -> Result<(u64, usize, Vec<u32>, Option<Sync>), Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        let pr = self.run.read(|r| r.pr())?.ok_or(Error::NoPr)?;
        let fetched = self.hosts.code.threads(&ItemRef::Number(pr))?;
        let file = self
            .run
            .layout
            .run(self.run.slug)
            .path(Artifact::PrFeedback);
        let mut text = fetched.file(self.run.now);
        if let Ok(old) = std::fs::read_to_string(&file) {
            text = crate::pr::feedback::carry_over(&old, &text);
        }
        std::fs::write(&file, text).map_err(|source| Error::File { path: file, source })?;
        let count = fetched.threads.len();
        if count == 0 {
            return Ok((pr, 0, Vec::new(), None));
        }
        let stages = self.run.read(|r| r.stages())?;
        let mut owners: Vec<u32> = Vec::new();
        for t in &fetched.threads {
            let path = t.path.rsplit_once(':').map_or(t.path.as_str(), |(p, _)| p);
            let holds = |card: &&StageCard| {
                let files = card.files.iter().flatten();
                files.into_iter().any(|f| f == path)
            };
            let owner = stages.iter().find(holds).or(stages.last()).map(|c| c.n);
            if let Some(n) = owner
                && !owners.contains(&n)
            {
                owners.push(n);
            }
        }
        owners.sort_unstable();
        // The stages back to inprogress and the count in one transaction,
        // the count last: a refused move logs nothing and moves nothing.
        self.run.db.write(|w| {
            for n in &owners {
                match w.move_card(
                    &format!("{}.s{n}", self.run.slug),
                    board::State::InProgress,
                    self.run.now,
                    &|_, _| false,
                ) {
                    Ok(()) => {}
                    Err(e) => match &e.cause {
                        Cause::Refused { .. } | Cause::NoCard => {
                            return Err(Error::Moved(*n, e.cause.to_string()));
                        }
                        Cause::Exists
                        | Cause::BadId
                        | Cause::Field(_)
                        | Cause::Rejected(_)
                        | Cause::Sql(_) => return Err(e.into()),
                    },
                }
            }
            w.record(self.run.slug, &Entry::Feedback { count }, self.run.now)?;
            Ok(())
        })?;
        let sync = if owners.is_empty() {
            None
        } else {
            self.sync_body()?
        };
        Ok((pr, count, owners, sync))
    }
}
