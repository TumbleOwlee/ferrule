//! PR review feedback routed back to the stages that own the commented
//! files.

use super::{Error, ItemRef, Run, Sync, board, remote};
use crate::artifacts::Artifact;
use crate::card::board::Cause;
use crate::card::entry::Entry;

impl Run<'_> {
    /// Fetches the PR's open threads into the run's pr-feedback.md and, with
    /// any, logs `feedback=<count>` and moves the stages owning their files
    /// back to inprogress (a file no stage lists goes to the last stage).
    /// The PR, the thread count, the stages moved and, when any moved, the
    /// PR body's sync.
    pub fn route_feedback(&mut self) -> Result<(u64, usize, Vec<u32>, Option<Sync>), Error> {
        if !self.has_card()? {
            return Err(Error::Card);
        }
        let pr = self.pr_number()?.ok_or(Error::NoPr)?;
        let fetched = self.hosts.code.threads(&ItemRef::Number(pr))?;
        let file = self.layout.run(self.slug).path(Artifact::PrFeedback);
        let mut text = fetched.file(self.now);
        if let Ok(old) = std::fs::read_to_string(&file) {
            text = crate::pr::feedback::carry_over(&old, &text);
        }
        std::fs::write(&file, text)
            .map_err(|e| Error::Remote(remote::Error::Command(e.to_string())))?;
        let count = fetched.threads.len();
        if count == 0 {
            return Ok((pr, 0, Vec::new(), None));
        }
        let stages = self.db.read(|r| r.stages(self.slug))?;
        let mut owners: Vec<u32> = Vec::new();
        for t in &fetched.threads {
            let path = t.path.rsplit_once(':').map_or(t.path.as_str(), |(p, _)| p);
            let mut owner = stages.last().map(|(n, _, _)| *n);
            for (n, id, _) in &stages {
                let files = self.db.read(|r| r.field(id, "files"))?.unwrap_or_default();
                if board::file_list(&files).contains(&path) {
                    owner = Some(*n);
                    break;
                }
            }
            if let Some(n) = owner
                && !owners.contains(&n)
            {
                owners.push(n);
            }
        }
        owners.sort_unstable();
        // The stages back to inprogress and the count in one transaction,
        // the count last: a refused move logs nothing and moves nothing.
        self.db.write(|w| {
            for n in &owners {
                match w.move_card(
                    &format!("{}.s{n}", self.slug),
                    board::State::InProgress,
                    self.now,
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
            w.record(self.slug, &Entry::Feedback { count }, self.now)?;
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
