//! Who has edited a page, and through what. It is written down with each entry of its log, with each version, and with
//! the page itself for its last edit: a person, a word for the program that did it for them, and the name of the token
//! that it had.

use uuid::Uuid;
use zettel_api::{AccessLevel, EditedThrough, Editor, PageId, Person, TokenName, TokenVia};
use zettel_collab::Through;

use crate::DbError;
use crate::codec::decode;
use crate::write::WorkspaceTx;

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

/// What is written down beside a page about its last edit.
#[derive(Debug, Clone, Copy)]
enum Written {
    /// By the caller: with this program, or at a browser.
    ByCaller(Option<Through>),
    ByImport,
}

/// Writes down that the caller has made these pages or changed their titles just now.
pub(crate) async fn edited_by_caller(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
) -> Result<(), DbError> {
    let through = tx.scope().through();
    write(tx, pages, Written::ByCaller(through)).await
}

/// The same for pages that an import of the caller has made.
pub(crate) async fn made_by_import(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<(), DbError> {
    write(tx, pages, Written::ByImport).await
}

async fn write(tx: &mut WorkspaceTx, pages: &[PageId], how: Written) -> Result<(), DbError> {
    let (via, token) = match how {
        Written::ByCaller(through) => (
            through.map(|it| it.via.as_str()),
            through.map(|it| it.token.0),
        ),
        Written::ByImport => (Some(IMPORT), None),
    };
    let pages: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
    sqlx::query(
        "UPDATE pages
            SET edited_by = $3, edited_via = $4,
                edited_token = (SELECT name FROM api_tokens WHERE workspace_id = $1 AND id = $5)
          WHERE workspace_id = $1 AND id = ANY($2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(tx.scope().user_id().0)
    .bind(via)
    .bind(token)
    .execute(tx.conn())
    .await?;
    Ok(())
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
