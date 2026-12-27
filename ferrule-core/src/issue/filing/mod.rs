//! What issue filing knows of a run's epic.

use crate::remote::ItemRef;

/// The epic a slice run belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicId {
    /// The card field, also the output word.
    pub key: &'static str,
    /// The milestone number, or the issue or key of a text epic.
    pub id: ItemRef,
}
