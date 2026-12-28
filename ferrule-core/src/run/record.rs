//! A run's parent card read by what its fields mean. Typed reads treat an
//! empty field as absent; [`RunRecord::field`] reads the stored value.
//! Nothing is cached, so a read after a write sees the write.

use std::path::PathBuf;

use crate::artifacts::RunDir;
use crate::card::board::{self, State};
use crate::issue::filing::EpicId;
use crate::pr::publish::numbers;
use crate::project::Layout;
use crate::remote::{self, ItemRef};
use crate::run::gate::Gate;
use crate::store::{self, Reader};

/// What a run is, from its card's `kind` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    /// Any other or no `kind`.
    Plain,
    Request,
    Epic,
    Slice,
}

/// Run `slug`'s card over one [`Reader`].
pub struct RunRecord<'r> {
    reader: &'r Reader<'r>,
    layout: &'r Layout,
    slug: &'r str,
}

impl<'r> Reader<'r> {
    /// The record of run `slug`.
    #[must_use]
    pub fn run(&'r self, layout: &'r Layout, slug: &'r str) -> RunRecord<'r> {
        RunRecord {
            reader: self,
            layout,
            slug,
        }
    }
}

impl RunRecord<'_> {
    pub fn kind(&self) -> Result<RunKind, store::Error> {
        Ok(match self.field("kind")?.as_deref() {
            Some("request") => RunKind::Request,
            Some("epic") => RunKind::Epic,
            Some("slice") => RunKind::Slice,
            _ => RunKind::Plain,
        })
    }

    pub fn branch(&self) -> Result<Option<String>, store::Error> {
        Ok(self.field("branch")?.filter(|v| !v.is_empty()))
    }

    /// The first reference of the `issue` field.
    pub fn issue(&self) -> Result<Option<ItemRef>, store::Error> {
        Ok(remote::refs(self.field("issue")?.as_deref())
            .into_iter()
            .next())
    }

    /// The first number of the `pr` field.
    pub fn pr(&self) -> Result<Option<u64>, store::Error> {
        Ok(numbers(self.field("pr")?.as_deref()).first().copied())
    }

    /// The epic a slice run belongs to: its milestone, else the first
    /// reference of its `epic` field.
    pub fn epic(&self) -> Result<Option<EpicId>, store::Error> {
        let milestone = self.field("milestone")?.and_then(|v| v.trim().parse().ok());
        if let Some(n) = milestone {
            return Ok(Some(EpicId {
                key: "milestone",
                id: ItemRef::Number(n),
            }));
        }
        Ok(remote::refs(self.field("epic")?.as_deref())
            .into_iter()
            .next()
            .map(|id| EpicId { key: "epic", id }))
    }

    /// The date of the approval; `None` when not approved or reset by a
    /// re-plan.
    pub fn gate(&self, gate: Gate) -> Result<Option<String>, store::Error> {
        let Some(field) = gate.field() else {
            return Ok(None);
        };
        Ok(self.field(field)?.filter(|v| board::is_date(Some(v))))
    }

    /// The lowest stage still open, in progress or in review.
    pub fn open_stage(&self) -> Result<Option<u32>, store::Error> {
        Ok(self
            .reader
            .stages(self.slug)?
            .into_iter()
            .find(|card| card.state != State::Done)
            .map(|card| card.n))
    }

    /// The run's worktree; an empty `worktree` field is the project root.
    pub fn worktree(&self) -> Result<PathBuf, store::Error> {
        self.reader.worktree(self.layout, self.slug, self.slug)
    }

    /// The stored field, an empty value included.
    pub fn field(&self, key: &str) -> Result<Option<String>, store::Error> {
        self.reader.field(self.slug, key)
    }

    /// The run's directory.
    #[must_use]
    pub fn artifacts(&self) -> RunDir {
        self.layout.run(self.slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifacts::Artifact;
    use crate::card::board::testing as board;
    use crate::store::Board;

    fn board_with(fields: &[(&str, &str)]) -> (Board, Layout) {
        let mut db = Board::memory().unwrap();
        let fields: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        board::create(&mut db, "r", State::InProgress, &fields, "t").unwrap();
        (db, Layout::new(PathBuf::from("/root")))
    }

    fn ask<T>(db: &Board, layout: &Layout, f: impl FnOnce(&RunRecord<'_>) -> T) -> T {
        db.read(|r| Ok::<_, store::Error>(f(&r.run(layout, "r"))))
            .unwrap()
    }

    /// Pins that an empty `worktree` field resolves to the project root,
    /// and no field to the run's default worktree.
    #[test]
    fn ut_an_empty_worktree_field_is_the_root() {
        let (db, layout) = board_with(&[("worktree", "")]);
        let got = ask(&db, &layout, |r| r.worktree().unwrap());
        assert_eq!(got, layout.root);
        let (db, layout) = board_with(&[]);
        let got = ask(&db, &layout, |r| r.worktree().unwrap());
        assert_eq!(got, layout.worktree("r"));
        let (db, layout) = board_with(&[("worktree", "w")]);
        let got = ask(&db, &layout, |r| r.worktree().unwrap());
        assert_eq!(got, layout.root.join("w"));
    }

    /// Pins that the typed reads treat an empty field as absent, that
    /// `field` reads it as stored, and that a read after a write sees it.
    #[test]
    fn ut_record_reads_an_empty_field_as_absent() {
        let empty = [
            "kind",
            "branch",
            "issue",
            "pr",
            "milestone",
            "epic",
            "gate1",
            "arch",
            "gate2",
            "gate4",
        ]
        .map(|k| (k, ""));
        let (mut db, layout) = board_with(&empty);
        ask(&db, &layout, |r| {
            assert_eq!(r.kind().unwrap(), RunKind::Plain);
            assert_eq!(r.branch().unwrap(), None);
            assert_eq!(r.issue().unwrap(), None);
            assert_eq!(r.pr().unwrap(), None);
            assert_eq!(r.epic().unwrap(), None);
            for gate in [
                Gate::Gate1,
                Gate::Arch,
                Gate::Epic,
                Gate::Gate2,
                Gate::Gate4,
            ] {
                assert_eq!(r.gate(gate).unwrap(), None, "{gate:?}");
            }
            assert_eq!(r.open_stage().unwrap(), None);
            assert_eq!(r.field("branch").unwrap().as_deref(), Some(""));
            assert_eq!(r.field("plan-stop").unwrap(), None);
            assert_eq!(
                r.artifacts().path(Artifact::Plan),
                layout.run("r").path(Artifact::Plan)
            );
        });
        let set = [
            ("kind", "slice"),
            ("branch", "feat/r"),
            ("issue", "[12, 13]"),
            ("pr", "#34"),
            ("gate1", "2026-10-05"),
            ("arch", "skipped"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()));
        db.write(|w| w.set_all("r", &set)).unwrap();
        board::create(&mut db, "r.s1", State::Done, &[], "t").unwrap();
        board::create(&mut db, "r.s2", State::InReview, &[], "t").unwrap();
        ask(&db, &layout, |r| {
            assert_eq!(r.kind().unwrap(), RunKind::Slice);
            assert_eq!(r.branch().unwrap().as_deref(), Some("feat/r"));
            assert_eq!(r.issue().unwrap(), Some(ItemRef::Number(12)));
            assert_eq!(r.pr().unwrap(), Some(34));
            assert_eq!(r.gate(Gate::Gate1).unwrap().as_deref(), Some("2026-10-05"));
            assert_eq!(r.gate(Gate::Arch).unwrap(), None);
            assert_eq!(r.gate(Gate::Stage).unwrap(), None);
            assert_eq!(r.open_stage().unwrap(), Some(2));
        });
        for (stored, kind) in [
            ("request", RunKind::Request),
            ("epic", RunKind::Epic),
            ("other", RunKind::Plain),
        ] {
            db.write(|w| w.set_all("r", &[("kind".to_owned(), stored.to_owned())]))
                .unwrap();
            assert_eq!(ask(&db, &layout, |r| r.kind().unwrap()), kind);
        }
    }

    /// Pins that a slice run's milestone names its epic before its `epic`
    /// field does.
    #[test]
    fn ut_record_names_the_epic_of_a_slice() {
        let epic = |fields: &[(&str, &str)]| {
            let (db, layout) = board_with(fields);
            ask(&db, &layout, |r| r.epic().unwrap())
        };
        let milestone = EpicId {
            key: "milestone",
            id: ItemRef::Number(4),
        };
        assert_eq!(epic(&[("milestone", "4"), ("epic", "7")]), Some(milestone));
        assert_eq!(
            epic(&[("milestone", ""), ("epic", "[KEY-7]")]),
            Some(EpicId {
                key: "epic",
                id: ItemRef::Key("KEY-7".to_owned()),
            })
        );
        assert_eq!(epic(&[]), None);
    }
}
