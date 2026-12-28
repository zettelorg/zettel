//! How long a preview is there: as long as its link is in the text of its page.
//!
//! The text is read in the background (`body/projection.rs`), which stores the links that it has with it
//! (`page_projection.web_links`) and removes the previews of those that have gone, in the same transaction. Whoever
//! pastes a link asks for its preview at once, a moment before the text is stored: that one is there for
//! [`UNLINKED_MINUTES`], and after that only if the text has its link.
//!
//! [`shown_preview!`] is the one place that says so. Whatever shows a preview, counts them or gives out a picture
//! asks with it.

use sha2::{Digest as _, Sha256};
use zettel_api::WebLink;

/// How long a preview is there whose link the text of its page has not had yet. The text of an open page is stored
/// and read within about ten seconds of an edit, so this is a dozen times what a pasted link needs. It is also how
/// long everybody who reads the page can see the preview of a link that was pasted by mistake and taken out again.
pub const UNLINKED_MINUTES: i64 = 2;

/// What a link is known by in the tables: its address can be too long for an index. The address is compared as it
/// is written, so a block and its preview have exactly the same one.
pub(crate) fn link_key(href: &WebLink) -> Vec<u8> {
    Sha256::digest(href.as_str()).to_vec()
}

/// Whether the row of `link_previews` with the name `$v` is there for anybody: SQL that is true or false.
macro_rules! shown_preview {
    ($v:literal) => {
        concat!(
            "(",
            $v,
            ".asked_at > now() - interval '2 minutes' OR ",
            $v,
            ".href_sha256 = ANY (COALESCE((SELECT of_page.web_links FROM page_projection of_page WHERE of_page.workspace_id = ",
            $v,
            ".workspace_id AND of_page.page_id = ",
            $v,
            ".page_id), '{}')))"
        )
    };
}
pub(crate) use shown_preview;

#[cfg(test)]
mod tests {
    use super::*;

    /// The macro cannot take the number, and has it once more.
    #[test]
    fn the_time_is_the_same_in_the_statement() {
        let minutes = format!("interval '{UNLINKED_MINUTES} minutes'");
        assert!(shown_preview!("v").contains(&minutes));
    }
}
