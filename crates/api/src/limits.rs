//! The limits that the UI has to know, in one place.

use serde::Serialize;

use crate::{
    AiConversationTitle, AiQuestion, BlockId, CellText, ChangeRows, CommentBody, CommentQuote,
    Database, FileName, ID_ALPHABET, Indent, LinkHref, OtherName, PageEdit, PropertyName,
    PublicLinkName, PublicLinkSettings, SaidValue, SearchRequest, SearchText, SeveralPages,
    TagName, ViewSetup,
};

/// What [`WIRE_LIMITS`] holds. It is not part of any request or answer: the UI gets the numbers when
/// its types are generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WireLimits {
    /// The version of the nodes, attributes and marks in a document. A client with another one may
    /// not join a page.
    pub doc_schema_version: u32,
    pub max_indent: u8,
    /// Bytes of one update on the page socket.
    pub update_bytes: usize,
    /// Bytes of a whole document as Yjs encodes it.
    pub document_bytes: usize,
    /// Blocks of a page. In memory a short one takes some fifty times as much as in the document.
    pub page_blocks: usize,
    /// Bytes of a request that writes the body of a page, and of the Markdown in one.
    pub body_request_bytes: usize,
    /// Bytes of the archive of an import, as a server is set up at first. It is a setting of its own there, so a
    /// server where somebody has changed that says `payload_too_large` earlier or later.
    pub import_bytes: usize,
    /// Of the name of an uploaded file. In the block of a file the name is a text of the page like any
    /// other, and only the size of the page limits it.
    pub file_name_chars: usize,
    pub link_chars: usize,
    pub tag_name_chars: usize,
    /// How many other names a page has at most.
    pub other_names: usize,
    pub other_name_chars: usize,
    pub search_text_chars: usize,
    /// How many tags, pages, spaces or people each list of a search names at most.
    pub search_named: usize,
    /// Of the id of a block or a mention in a document.
    pub id_chars: usize,
    /// The characters that such an id is made of. Whoever edits a page makes ids and reads them.
    pub id_alphabet: &'static str,
    /// How much text one comment may be about: UTF-16 units, which is what a selection in a browser counts in,
    pub comment_range_units: usize,
    /// and the pieces of text that they are in. A line has one, and one more after each line break and mention.
    pub comment_range_texts: usize,
    /// How many comments may be about the same letter. Of more than that, which only a document written by hand
    /// has, a reader gets the first by their ids.
    pub comment_overlap: usize,
    /// Characters of text in one comment.
    pub comment_chars: usize,
    /// Bytes of one comment as it is stored and sent, which is as JSON: its text, marks, addresses of links,
    /// mentions and line breaks together.
    pub comment_bytes: usize,
    /// Different people that one comment mentions.
    pub comment_people: usize,
    /// Comments in one thread.
    pub thread_comments: usize,
    /// Threads on one page, open and resolved together.
    pub page_threads: usize,
    /// Characters of the words that a thread is about, as it quotes them.
    pub quote_chars: usize,
    /// Of the name of a property, an option or a view.
    pub property_name_chars: usize,
    /// Properties of a workspace, not counting the columns of its databases.
    pub workspace_properties: usize,
    /// Options of a select. Tags, which are the options of one property, have their own number.
    pub property_options: usize,
    pub database_columns: usize,
    pub database_views: usize,
    /// Characters of a text in a cell.
    pub cell_chars: usize,
    /// Options, tags, people or pages in one cell.
    pub cell_things: usize,
    /// Characters of a formula that is drawn, as JavaScript counts them.
    pub formula_chars: usize,
    /// Tests in the filter of a view, those in groups counted.
    pub filter_tests: usize,
    pub view_sorts: usize,
    /// Rows that are changed at once.
    pub row_changes: usize,
    /// How many public links one page has at most.
    pub public_links_per_page: usize,
    pub public_link_name_chars: usize,
    /// Pages that one request moves, puts in the trash or changes otherwise together.
    pub several_pages: usize,
    /// Characters of the name of a conversation with the assistant.
    pub assistant_title_chars: usize,
    /// Characters of one question to the assistant.
    pub assistant_question_chars: usize,
    /// Characters of one answer of the assistant, as its model wrote it.
    pub assistant_answer_chars: usize,
    /// What the questions with their answers in one part of a conversation weigh together at most, in characters:
    /// every answer as its model wrote it, and 700 for each page that it rests on and each thing that was looked up
    /// for it. One question is always sent, whatever it weighs.
    pub assistant_part_chars: usize,
    /// Characters of a text that somebody marks to have help with it.
    pub help_text_chars: usize,
    /// Characters of what stands before the place where something new is to be written.
    pub help_before_chars: usize,
}

const MIB: usize = 1 << 20;

/// The numbers of this version. The tests of `zettel-doc` compare those of the document with the
/// limits of its engine.
pub const WIRE_LIMITS: WireLimits = WireLimits {
    doc_schema_version: 7,
    max_indent: Indent::MAX.get(),
    update_bytes: 8 * MIB,
    document_bytes: 16 * MIB,
    page_blocks: 20_000,
    body_request_bytes: 8 * MIB,
    import_bytes: 8192 * MIB,
    file_name_chars: FileName::MAX_CHARS,
    link_chars: LinkHref::MAX_CHARS,
    tag_name_chars: TagName::MAX_CHARS,
    other_names: PageEdit::MAX_OTHER_NAMES,
    other_name_chars: OtherName::MAX_CHARS,
    search_text_chars: SearchText::MAX_CHARS,
    search_named: SearchRequest::MAX_NAMED,
    id_chars: BlockId::MAX_CHARS,
    id_alphabet: ID_ALPHABET,
    comment_range_units: 5_000,
    comment_range_texts: 100,
    comment_overlap: 20,
    comment_chars: CommentBody::MAX_CHARS,
    comment_bytes: CommentBody::MAX_BYTES,
    comment_people: CommentBody::MAX_PEOPLE,
    thread_comments: 100,
    page_threads: 2_000,
    quote_chars: CommentQuote::MAX_CHARS,
    property_name_chars: PropertyName::MAX_CHARS,
    workspace_properties: 500,
    property_options: 500,
    database_columns: Database::MAX_COLUMNS,
    database_views: Database::MAX_VIEWS,
    cell_chars: CellText::MAX_CHARS,
    cell_things: SaidValue::MAX_IN_A_CELL,
    formula_chars: 5_000,
    filter_tests: crate::MAX_FILTERS,
    view_sorts: ViewSetup::MAX_SORTS,
    row_changes: ChangeRows::MAX_ROWS,
    public_links_per_page: PublicLinkSettings::MAX_PER_PAGE,
    public_link_name_chars: PublicLinkName::MAX_CHARS,
    several_pages: SeveralPages::MAX,
    assistant_title_chars: AiConversationTitle::MAX_CHARS,
    assistant_question_chars: AiQuestion::MAX_CHARS,
    assistant_answer_chars: 200_000,
    assistant_part_chars: 200_000,
    help_text_chars: 20_000,
    help_before_chars: 4_000,
};

#[cfg(test)]
mod tests {
    use utoipa::PartialSchema as _;

    use super::*;

    /// No text in a request is longer than the request, and a program is refused one that is longer than the
    /// document says. The attribute takes a number only.
    #[test]
    fn a_text_of_a_page_may_be_as_long_as_the_request_that_brings_it() {
        let longest = |schema: &serde_json::Value| schema["maxLength"].as_u64();
        let schema = |of| serde_json::to_value(of).unwrap();
        let exchange = schema(crate::TextExchange::schema());
        let write = schema(crate::WriteMarkdown::schema());
        let most = u64::try_from(WIRE_LIMITS.body_request_bytes).unwrap();
        assert_eq!(longest(&exchange["properties"]["new"]), Some(most));
        assert_eq!(longest(&write["properties"]["markdown"]), Some(most));
        // The request that makes a page is one of the usual size, which the server says to be 1 MiB.
        let new = schema(crate::NewPage::schema());
        assert_eq!(longest(&new["properties"]["markdown"]), Some(1 << 20));
    }

    #[test]
    fn the_numbers_are_the_published_ones() {
        let json = serde_json::json!({
            "doc_schema_version": 7,
            "max_indent": 32,
            "update_bytes": 8_388_608,
            "document_bytes": 16_777_216,
            "page_blocks": 20_000,
            "body_request_bytes": 8_388_608,
            "import_bytes": 8_589_934_592_u64,
            "file_name_chars": 255,
            "link_chars": 2048,
            "tag_name_chars": 100,
            "other_names": 10,
            "other_name_chars": 200,
            "search_text_chars": 500,
            "search_named": 20,
            "id_chars": 200,
            "id_alphabet": "-.0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz",
            "comment_range_units": 5_000,
            "comment_range_texts": 100,
            "comment_overlap": 20,
            "comment_chars": 2_000,
            "comment_bytes": 16_384,
            "comment_people": 20,
            "thread_comments": 100,
            "page_threads": 2_000,
            "quote_chars": 200,
            "property_name_chars": 100,
            "workspace_properties": 500,
            "property_options": 500,
            "database_columns": 100,
            "database_views": 50,
            "cell_chars": 2_000,
            "cell_things": 100,
            "formula_chars": 5_000,
            "filter_tests": 50,
            "view_sorts": 3,
            "row_changes": 100,
            "public_links_per_page": 20,
            "public_link_name_chars": 100,
            "several_pages": 100,
        });
        // By itself, because the macro takes no more at once.
        let assistant = serde_json::json!({
            "assistant_title_chars": 200,
            "assistant_question_chars": 8_000,
            "assistant_answer_chars": 200_000,
            "assistant_part_chars": 200_000,
            "help_text_chars": 20_000,
            "help_before_chars": 4_000,
        });
        let published = serde_json::to_value(WIRE_LIMITS).unwrap();
        let mut both = json.as_object().unwrap().clone();
        both.extend(assistant.as_object().unwrap().clone());
        assert_eq!(published, serde_json::Value::Object(both));
    }
}
