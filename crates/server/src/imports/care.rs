//! What to do when some pages cannot be stored, for a reason that nobody has thought of. One note must not keep
//! thousands of others from being imported.

use zettel_db::DbError;
use zettel_db::body::Fenced;

use super::run::Halt;

/// How many notes to take at once, and whether with what is in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Care {
    #[default]
    None,
    /// One at a time, to find the one that cannot be stored.
    OneByOne,
    /// One, without its content.
    WithoutContent,
}

/// How careful to be with the next notes.
#[derive(Debug, Default)]
pub(super) struct Careful {
    care: Care,
    /// How many of them one is that cannot be stored.
    suspects: usize,
}

impl Careful {
    pub(super) fn care(&self) -> Care {
        self.care
    }

    /// So many pages are stored.
    pub(super) fn done(&mut self, count: usize) {
        self.suspects = self.suspects.saturating_sub(count);
        self.care = match self.suspects {
            0 => Care::None,
            _more => Care::OneByOne,
        };
    }

    /// So many pages are not stored. Fails if being more careful does not help.
    pub(super) fn after(&mut self, error: DbError, count: usize) -> Result<(), Halt> {
        let is_about_them = match &error {
            DbError::Internal(cause) => !cause.is::<Fenced>(),
            DbError::Constraint { .. } => true,
            DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. } => false,
        };
        if !is_about_them || self.care == Care::WithoutContent {
            return Err(error.into());
        }
        tracing::warn!(?error, count, "some pages of an import cannot be stored");
        if count > 1 {
            self.care = Care::OneByOne;
            self.suspects = count;
        } else {
            self.care = Care::WithoutContent;
            self.suspects = self.suspects.max(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    fn bug() -> DbError {
        DbError::Internal(anyhow!("Postgres does not like it"))
    }

    #[test]
    fn the_one_that_cannot_be_stored_is_found() {
        let mut careful = Careful::default();
        careful.done(25);
        assert_eq!(careful.care(), Care::None);
        careful.after(bug(), 3).unwrap();
        assert_eq!(careful.care(), Care::OneByOne);
        careful.done(1);
        assert_eq!(careful.care(), Care::OneByOne);
        careful.after(bug(), 1).unwrap();
        assert_eq!(careful.care(), Care::WithoutContent);
        careful.done(1);
        assert_eq!(careful.care(), Care::OneByOne);
        careful.done(1);
        assert_eq!(careful.care(), Care::None);
    }

    #[test]
    fn what_is_not_about_a_note_ends_it() {
        let mut careful = Careful::default();
        careful.after(bug(), 1).unwrap();
        assert!(careful.after(bug(), 1).is_err(), "not even without content");
        let mut careful = Careful::default();
        let gone = DbError::Unavailable(anyhow!("gone"));
        assert!(careful.after(gone, 25).is_err());
        let fenced = DbError::Internal(Fenced.into());
        assert!(careful.after(fenced, 25).is_err());
        assert_eq!(careful.care(), Care::None);
    }
}
