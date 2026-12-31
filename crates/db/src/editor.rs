//! Who has edited a page, and through what. It is written down with each entry of its log, with each version, and with
//! the page itself for its last edit: a person, a word for the program that did it for them, and the name of the token
//! that it had.

use uuid::Uuid;
use zettel_api::{AccessLevel, EditedThrough, Editor, Person, TokenName, TokenVia};

use crate::codec::decode;
use crate::{DbError, Scope};

/// The word for pages that an import has made.
const IMPORT: &str = "import";

/// What was written down about how somebody edited a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum How {
    /// At a browser, or nobody has written it down.
    ByHand,
    /// With a program. `token` is what its owner called the API token then, unless that was gone already.
    Program {
        via: TokenVia,
        token: Option<TokenName>,
    },
    /// An import made the page, and nobody has edited it since.
    Import,
}

impl How {
    /// Reads the two columns that say it, of a page, of an entry of its log or of somebody in a version.
    pub(crate) fn read(via: Option<String>, token: Option<String>) -> Result<Self, DbError> {
        let Some(via) = via else {
            return Ok(Self::ByHand);
        };
        if via == IMPORT {
            return Ok(Self::Import);
        }
        Ok(Self::Program {
            via: decode(via.as_str())?,
            token: token.map(decode).transpose()?,
        })
    }

    /// For a reader who may do so much with the page. What kind of program it was is for everybody who reads the page.
    /// What somebody called a token is for those who edit it with them.
    pub(crate) fn told_to(self, reader: AccessLevel) -> Option<EditedThrough> {
        match self {
            Self::ByHand => None,
            Self::Import => Some(EditedThrough::Import),
            Self::Program { via, token } => {
                let token = token.filter(|_| reader >= AccessLevel::Edit);
                Some(match via {
                    TokenVia::Rest => EditedThrough::Rest { token },
                    TokenVia::Mcp => EditedThrough::Mcp { token },
                })
            }
        }
    }
}

/// `None` without a person.
pub(crate) fn editor(person: Option<Person>, how: How, reader: AccessLevel) -> Option<Editor> {
    let through = how.told_to(reader);
    person.map(|person| Editor { person, through })
}

/// Who edits pages in a transaction: the caller, with this program or at a browser, or an import of theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditedBy {
    Caller,
    Import,
}

/// The columns of `pages` about its last edit, for a statement of a workspace that writes a page. Whatever makes a page or
/// changes its title writes them with it, in the one statement: [`edit_values`] in the same order.
macro_rules! edit_columns {
    () => {
        "edited_by, edited_via, edited_token"
    };
}

/// The values of [`edit_columns`], bound as [`EditedBy::values`] gives them.
macro_rules! edit_values {
    ($by:literal, $via:literal, $token:literal) => {
        concat!($by, ", ", $via, ", ", $crate::editor::token_name!($token))
    };
}

/// What the owner of the token `$token` calls it now, or `NULL`: it is written down, so that it is known when the token is
/// gone.
macro_rules! token_name {
    ($token:literal) => {
        concat!(
            "(SELECT name FROM api_tokens WHERE workspace_id = $1 AND id = ",
            $token,
            ")"
        )
    };
}
pub(crate) use {edit_columns, edit_values, token_name};

impl EditedBy {
    /// Whoever it is, the word for the program, and its token.
    pub(crate) fn values(self, scope: &Scope) -> (Uuid, Option<&'static str>, Option<Uuid>) {
        let through = scope.through();
        let (via, token) = match self {
            Self::Caller => (
                through.map(|it| it.via.as_str()),
                through.map(|it| it.token.0),
            ),
            Self::Import => (Some(IMPORT), None),
        };
        (scope.user_id().0, via, token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Shopping script";

    fn through(via: &str) -> Result<How, DbError> {
        How::read(Some(via.to_owned()), Some(NAME.to_owned()))
    }

    /// The kind of program is for everybody who can read the page. What its owner called the token is only for those
    /// who can edit the page.
    #[test]
    fn every_reader_learns_the_kind_and_only_an_editor_the_name() -> Result<(), DbError> {
        let readers = [
            (AccessLevel::View, false),
            (AccessLevel::Comment, false),
            (AccessLevel::Edit, true),
            (AccessLevel::Full, true),
        ];
        for (reader, edits) in readers {
            let token: Option<TokenName> = edits.then(|| decode(NAME.to_owned())).transpose()?;
            let script = through("rest")?.told_to(reader);
            let named = EditedThrough::Rest {
                token: token.clone(),
            };
            assert_eq!(script, Some(named), "{reader:?}");
            let assistant = through("mcp")?.told_to(reader);
            assert_eq!(assistant, Some(EditedThrough::Mcp { token }), "{reader:?}");
            let import = How::read(Some(IMPORT.to_owned()), None)?.told_to(reader);
            assert_eq!(import, Some(EditedThrough::Import), "{reader:?}");
            assert_eq!(How::read(None, None)?.told_to(reader), None, "{reader:?}");
        }
        Ok(())
    }

    /// A token that was gone when the edit was stored has no name for anybody.
    #[test]
    fn a_token_that_is_gone_has_no_name() -> Result<(), DbError> {
        let how = How::read(Some("mcp".to_owned()), None)?;
        let told = how.told_to(AccessLevel::Full);
        assert_eq!(told, Some(EditedThrough::Mcp { token: None }));
        Ok(())
    }

    #[test]
    fn a_word_that_no_program_has_is_not_read() {
        assert!(How::read(Some("fax".to_owned()), None).is_err());
    }
}
