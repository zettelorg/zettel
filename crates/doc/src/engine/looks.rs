//! Looks at the document for an update, and who pays for them.
//!
//! To say whether two strings of an update are one text, the document is asked what stands between
//! them, and it reads a text from its beginning up to that place to answer. A few bytes can so cost as
//! much as a long page, many times. So nothing here reads before whoever pays was asked: the page
//! answers only for a `Look`, and only `Looks::take` makes one.

/// Who pays for what an update makes the engine read.
///
/// [`DocEngine::added_text`](super::DocEngine::added_text) asks the document what stands between two
/// strings of an update. For each such look it reads a text from its beginning up to a place, which is
/// as much as the page is long at most, and the update can be a few bytes.
pub trait Pays {
    /// Called before each look, and for nothing else. `None`: this one is not paid for, so the
    /// document is not read, and the two strings count as texts of their own.
    #[must_use]
    fn look(&mut self) -> Option<()>;
}

/// One look at the document that is paid for. Whatever reads the document for an update takes one.
pub(super) struct Look(());

/// The looks that one update can still have.
pub(super) struct Looks<'a> {
    left: usize,
    pays: &'a mut dyn Pays,
}

impl<'a> Looks<'a> {
    pub(super) fn new(most: usize, pays: &'a mut dyn Pays) -> Self {
        Self { left: most, pays }
    }

    /// `None` when the update has had all of its looks, and nobody is asked to pay then, or when the
    /// next one is not paid for.
    pub(super) fn take(&mut self) -> Option<Look> {
        let left = self.left.checked_sub(1)?;
        self.pays.look()?;
        self.left = left;
        Some(Look(()))
    }
}
