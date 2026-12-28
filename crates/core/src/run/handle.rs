//! One run on the board: the database, the run's place in the project and
//! the time its writes carry.

use crate::card::board::WriteError;
use crate::card::entry::Entry;
use crate::project::Layout;
use crate::run::record::RunRecord;
use crate::store::{self, Board};

/// Run `slug` over the board `db`.
pub struct RunHandle<'a> {
    /// Open to the crate for a transaction of several writes.
    pub(crate) db: &'a mut Board,
    /// Where the project keeps its files.
    pub layout: &'a Layout,
    /// The run's slug.
    pub slug: &'a str,
    /// The timestamp every log line of this command carries.
    pub now: &'a str,
}

impl<'a> RunHandle<'a> {
    /// The run `slug` on the board `db`.
    pub fn new(db: &'a mut Board, layout: &'a Layout, slug: &'a str, now: &'a str) -> Self {
        RunHandle {
            db,
            layout,
            slug,
            now,
        }
    }

    /// One snapshot of the run.
    ///
    /// # Errors
    ///
    /// What `f` answers, or the database failing.
    pub fn read<T, E: From<store::Error>>(
        &self,
        f: impl FnOnce(&RunRecord<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.db.read(|r| f(&r.run(self.layout, self.slug)))
    }

    /// Logs `entry` on the run's card.
    ///
    /// # Errors
    ///
    /// [`WriteError`] when the card is missing, the line is rejected or the
    /// database failed.
    pub fn log(&mut self, entry: &Entry) -> Result<(), WriteError> {
        self.db.write(|w| w.record(self.slug, entry, self.now))
    }

    /// Sets the field `key` on the run's card.
    ///
    /// # Errors
    ///
    /// [`WriteError`] when the card is missing, the field is refused or the
    /// database failed.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), WriteError> {
        let fields = [(key.to_owned(), value.to_owned())];
        self.db.write(|w| w.set_all(self.slug, &fields))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::card::board::testing as board;
    use crate::card::board::{Cause, State};
    use crate::card::typed::{Name, PrState};

    /// Pins that a read after a write sees it, and that a write fails with
    /// its cause and the card's name.
    #[test]
    fn ut_handle_reads_logs_and_sets() {
        let mut db = Board::memory().unwrap();
        board::create(&mut db, "r", State::InProgress, &[], "t").unwrap();
        let layout = Layout::new(PathBuf::from("/root"));

        let mut run = RunHandle::new(&mut db, &layout, "r", "2026-10-05T09:00");
        run.set("branch", "feat/r").unwrap();
        run.log(&Entry::Pr(PrState::Draft)).unwrap();
        let (branch, lines) = run
            .read(|r| Ok::<_, store::Error>((r.branch()?, r.events(&[Name::Pr])?.len())))
            .unwrap();
        assert_eq!(branch.as_deref(), Some("feat/r"));
        assert_eq!(lines, 1);

        let late = "2026-10-05T09:00".repeat(12);
        let mut run = RunHandle::new(&mut db, &layout, "r", &late);
        let rejected = run.log(&Entry::Pr(PrState::Draft)).unwrap_err();
        assert_eq!(rejected.card, "r");
        assert!(matches!(rejected.cause, Cause::Rejected(_)), "{rejected}");

        let mut none = RunHandle::new(&mut db, &layout, "none", "t");
        let missing = none.set("branch", "x").unwrap_err();
        assert_eq!(missing.card, "none");
        assert!(matches!(missing.cause, Cause::NoCard), "{missing}");
        let missing = none.log(&Entry::Pr(PrState::Draft)).unwrap_err();
        assert!(matches!(missing.cause, Cause::NoCard), "{missing}");
    }
}
