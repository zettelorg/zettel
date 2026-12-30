//! What a comment says, as Markdown and back.

use proptest::prelude::*;
use zettel_api::CommentBody;
use zettel_doc::markdown::{remark, render_remark};

use crate::generate::plain_line;
use crate::markdown_support::{names, parse};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// Whoever sends back the Markdown of a comment that they have read changes nothing.
    #[test]
    fn a_comment_comes_back_from_its_markdown(line in plain_line()) {
        // Not every line says something.
        let Ok(body) = CommentBody::try_from(line) else {
            return Ok(());
        };
        let markdown = render_remark(body.as_slice(), &names());
        let read = remark(parse(&markdown).unwrap());
        let read = read.map_err(|error| TestCaseError::fail(format!("{error}: {markdown}")))?;
        prop_assert_eq!(CommentBody::try_from(read).unwrap(), body, "\n{}", markdown);
    }
}
