//! The previews of links that a visitor sees: those that the settled text of the page shows as a preview, as they
//! were fetched for the people who write the page. Nothing here asks for one, and no visitor can.

use std::collections::BTreeSet;

use zettel_api::{LinkPreview, PageId, WebLink};

use super::shown::shown_cte;
use super::visitor::{Visitor, as_visitor};
use crate::previews::PreviewRow;
use crate::previews::life::link_key;
use crate::{Db, DbError};

/// Whether this server shows the previews of links that it has stored. Where previews are turned off it shows
/// them to nobody, and a visitor is nobody else: neither what was found behind a link nor its picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StoredPreviews {
    #[default]
    Shown,
    Hidden,
}

/// Whether the settled text `$t` (a row of `page_projection`) has a block that shows the link of `$v` (a row of
/// `link_previews`) as a preview: SQL that is true or false. Such a block has a line that is that link and
/// nothing else, so one piece of it under the link says it all. A link in a line, or one that is shown as a
/// player, has no card and so no picture for a visitor. A text that shows a link has it, so such a preview is
/// there by `shown_preview!` as well.
macro_rules! shows_preview {
    ($t:literal, $v:literal) => {
        concat!(
            $t,
            ".blocks @> jsonb_build_array(jsonb_build_object('content', ",
            "jsonb_build_object('type', 'link_preview', 'text', jsonb_build_array(",
            "jsonb_build_object('marks', jsonb_build_array(",
            "jsonb_build_object('type', 'link', 'href', ",
            $v,
            ".href)))))))"
        )
    };
}
pub(super) use shows_preview;

impl Db {
    /// What was found behind those of `links` that the settled text of the page shows as previews, for the ones
    /// where something was found. The caller has read the links in that text. Nothing on a server that shows no
    /// stored preview.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn visited_previews(
        &self,
        visitor: &Visitor,
        page: PageId,
        links: &BTreeSet<WebLink>,
    ) -> Result<Vec<LinkPreview>, DbError> {
        if links.is_empty() || self.stored_previews == StoredPreviews::Hidden {
            return Ok(Vec::new());
        }
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT v.id, v.href, v.state, v.fetched_at, v.host, v.title, v.description, v.picture_id FROM shown
               JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = shown.id
               JOIN link_previews v ON v.workspace_id = $1 AND v.page_id = shown.id
              WHERE v.href_sha256 = ANY($8) AND v.fetched_at IS NOT NULL AND ",
            shows_preview!("t", "v"),
            " ORDER BY v.id"
        );
        let keys: Vec<Vec<u8>> = links.iter().map(link_key).collect();
        let rows = as_visitor::<PreviewRow>(sql, visitor)
            .bind(page.0)
            .bind(keys);
        let rows = rows.fetch_all(&self.pool).await?;
        rows.into_iter().map(PreviewRow::read).collect()
    }
}
