//! A run's stage cards, each read into one typed value.

use rusqlite::Connection;

use crate::card::board::{self, State};
use crate::card::typed::Name;
use crate::run::tier::Tier;

/// One stage card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageCard {
    /// The stage number, `3` for `s3`.
    pub n: u32,
    /// The card's id, `<slug>.s<n>`.
    pub id: String,
    /// The card's state.
    pub state: State,
    /// The stage's title from the plan.
    pub title: Option<String>,
    /// `s<n>` each, whichever form the card holds.
    pub blocked_by: Vec<String>,
    /// A blocker is not done or has no card.
    pub blocked: bool,
    /// `None` without the field, which is not an empty list.
    pub files: Option<Vec<String>>,
    /// The plan marks the stage to stop for the user.
    pub stop: bool,
    /// The planned tier, `Own` when absent or unknown.
    pub tier: Tier,
    /// The newest `commit=`.
    pub commit: Option<String>,
}

/// Stage `n` of run `run`, `None` without its card.
pub(super) fn one(conn: &Connection, run: &str, n: u32) -> rusqlite::Result<Option<StageCard>> {
    board::stages(conn, run)?
        .into_iter()
        .find(|(k, _, _)| *k == n)
        .map(|row| read(conn, run, row))
        .transpose()
}

/// Run `run`'s stage cards in stage order.
pub(super) fn all(conn: &Connection, run: &str) -> rusqlite::Result<Vec<StageCard>> {
    board::stages(conn, run)?
        .into_iter()
        .map(|row| read(conn, run, row))
        .collect()
}

fn read(
    conn: &Connection,
    run: &str,
    (n, id, state): (u32, String, State),
) -> rusqlite::Result<StageCard> {
    let field = |key| board::field(conn, &id, key);
    let blocked_by = blockers(run, &field("blocked-by")?.unwrap_or_default());
    Ok(StageCard {
        n,
        state,
        title: field("title")?,
        blocked: blocked(conn, run, &blocked_by)?,
        files: field("files")?.map(|v| board::list(&v).into_iter().map(str::to_owned).collect()),
        stop: field("stop")?.as_deref() == Some("yes"),
        tier: field("tier")?
            .as_deref()
            .and_then(Tier::parse)
            .unwrap_or(Tier::Own),
        commit: board::last_value(conn, &id, Name::Commit)?,
        blocked_by,
        id,
    })
}

/// The cards a `blocked-by` value of run `run` names, the run's own stages
/// as `s<n>`.
pub(super) fn blockers(run: &str, value: &str) -> Vec<String> {
    let own = format!("{run}.");
    board::list(value)
        .into_iter()
        .map(|b| b.strip_prefix(&own).unwrap_or(b).to_owned())
        .collect()
}

/// Whether one of `blockers` is not done or has no card.
pub(super) fn blocked(conn: &Connection, run: &str, blockers: &[String]) -> rusqlite::Result<bool> {
    for b in blockers {
        let id = if b.contains('.') {
            b.clone()
        } else {
            format!("{run}.{b}")
        };
        if board::state(conn, &id)? != Some(State::Done) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::board::testing as board;
    use crate::store::Board;

    /// A card's id, state and fields.
    type Seed<'a> = (&'a str, State, &'a [(&'a str, &'a str)]);

    fn store(cards: &[Seed]) -> Board {
        let mut s = Board::memory().unwrap();
        for (id, state, fields) in cards {
            let fields: Vec<(String, String)> = fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            board::create(&mut s, id, *state, &fields, "t").unwrap();
        }
        s
    }

    fn cards(s: &Board) -> Vec<StageCard> {
        s.read(|r| all(r.conn(), "r")).unwrap()
    }

    #[test]
    fn ut_stage_card_blockers_read_in_short_form() {
        let s = store(&[
            ("r.s0", State::Done, &[]),
            ("r.s1", State::Open, &[("blocked-by", "[s0]")]),
            ("r.s2", State::Open, &[("blocked-by", "[r.s0]")]),
            ("r.s3", State::Open, &[("blocked-by", "[r.s0, s1]")]),
            ("r.s4", State::Open, &[("blocked-by", "[s9]")]),
        ]);
        let got: Vec<(Vec<String>, bool)> = cards(&s)
            .into_iter()
            .map(|c| (c.blocked_by, c.blocked))
            .collect();
        let want =
            |names: &[&str], blocked| (names.iter().map(|n| (*n).to_owned()).collect(), blocked);
        assert_eq!(
            got,
            [
                want(&[], false),
                want(&["s0"], false),
                want(&["s0"], false),
                want(&["s0", "s1"], true),
                want(&["s9"], true),
            ]
        );
    }

    #[test]
    fn ut_stage_card_files_absent_differs_from_empty() {
        let s = store(&[
            ("r.s0", State::Open, &[]),
            ("r.s1", State::Open, &[("files", "[]")]),
            ("r.s2", State::Open, &[("files", "[a, b]")]),
        ]);
        let got: Vec<Option<Vec<String>>> = cards(&s).into_iter().map(|c| c.files).collect();
        assert_eq!(
            got,
            [
                None,
                Some(vec![]),
                Some(vec!["a".to_owned(), "b".to_owned()])
            ]
        );
    }

    #[test]
    fn ut_stage_card_reads_fields_and_newest_commit_in_number_order() {
        let mut s = store(&[
            ("r", State::InProgress, &[]),
            ("r.s10", State::Open, &[("tier", "unknown")]),
            (
                "r.s2",
                State::InReview,
                &[("title", "Two"), ("stop", "yes"), ("tier", "batched")],
            ),
        ]);
        for sha in ["commit=aaa1111", "commit=bbb2222"] {
            board::log(&mut s, "r.s2", sha, &[], "t").unwrap();
        }
        let got = cards(&s);
        assert_eq!(
            got,
            [
                StageCard {
                    n: 2,
                    id: "r.s2".to_owned(),
                    state: State::InReview,
                    title: Some("Two".to_owned()),
                    blocked_by: vec![],
                    blocked: false,
                    files: None,
                    stop: true,
                    tier: Tier::Batched,
                    commit: Some("bbb2222".to_owned()),
                },
                StageCard {
                    n: 10,
                    id: "r.s10".to_owned(),
                    state: State::Open,
                    title: None,
                    blocked_by: vec![],
                    blocked: false,
                    files: None,
                    stop: false,
                    tier: Tier::Own,
                    commit: None,
                },
            ]
        );
        let two = s.read(|r| one(r.conn(), "r", 2)).unwrap();
        assert_eq!(two.as_ref(), got.first());
        assert_eq!(s.read(|r| one(r.conn(), "r", 3)).unwrap(), None);
    }
}
