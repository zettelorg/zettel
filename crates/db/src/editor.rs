//! Who has edited a page, and through what. It is written down with each entry of its log, with each version, and with
//! the page itself for its last edit: a person, a word for the program that did it for them, and the name of the token
//! that it had.

use uuid::Uuid;
use zettel_api::{AccessLevel, EditedThrough, Editor, PageId, Person, TokenName, TokenVia};

use crate::DbError;
use crate::codec::decode;
use crate::write::WorkspaceTx;

/// The word for pages that an import has made.
const IMPORT: &str = "import";

/// What was written down about how somebody edited a page. `None` for `via`: at a browser, or it was not written down.
#[derive(Debug, Clone, Default)]
pub(crate) struct How {
    pub(crate) via: Option<String>,
    pub(crate) token: Option<String>,
}

impl How {
    /// For a reader who may do so much with the page. What somebody called a token is for those who edit it with them.
    pub(crate) fn told_to(self, reader: AccessLevel) -> Result<Option<EditedThrough>, DbError> {
        let Some(via) = self.via else {
            return Ok(None);
        };
        if via == IMPORT {
            return Ok(Some(EditedThrough::Import));
        }
        let token = self.token.filter(|_| reader >= AccessLevel::Edit);
        let token: Option<TokenName> = token.map(decode).transpose()?;
        Ok(Some(match decode(via.as_str())? {
            TokenVia::Rest => EditedThrough::Rest { token },
            TokenVia::Mcp => EditedThrough::Mcp { token },
        }))
    }
}

/// `None` without a person.
pub(crate) fn editor(
    person: Option<Person>,
    how: How,
    reader: AccessLevel,
) -> Result<Option<Editor>, DbError> {
    let Some(person) = person else {
        return Ok(None);
    };
    let through = how.told_to(reader)?;
    Ok(Some(Editor { person, through }))
}

/// Writes down that the caller has made these pages or changed their titles just now.
pub(crate) async fn edited_by_caller(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
) -> Result<(), DbError> {
    let through = tx.scope().through();
    let via = through.map(|it| it.via.as_str());
    write(tx, pages, (via, through.map(|it| it.token.0))).await
}

/// The same for pages that an import of the caller has made.
pub(crate) async fn made_by_import(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<(), DbError> {
    write(tx, pages, (Some(IMPORT), None)).await
}

async fn write(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    (via, token): (Option<&str>, Option<Uuid>),
) -> Result<(), DbError> {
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
