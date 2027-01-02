//! What an import loses or changes: a word for each, which a report counts.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;

/// Something that will differ from the original, or was wrong with it.
///
/// The page is empty after `damaged_content`, `missing_file` and `unusable_file`, and has only text, addresses
/// and alternative texts after `markup_too_complex`. After `…_lost`, `unsupported_element`, `unknown_callout`,
/// `custom_task_state`, `nesting_flattened` and `invalid_utf8` the text is there and looks different.
/// `…_as_link` says what something became, and `formula_as_text` that a formula is too long to be drawn and stays as code. What `…_removed`, `missing_image` and
/// `missing_attachment` are about is gone. `parent_not_imported` and `parent_unusable`: the page moves up to the
/// nearest one that is imported. `nested_too_deep`: the note is more than 62 levels down, so its page is beside
/// those of the 62nd. `title_…`, `malformed_…`, `invalid_…` and `shared_file` are about what the
/// export says of a note. `truncated`: there were more kinds of warnings than are counted.
///
/// The others are about what a page here cannot hold or the export has no place for. `heading_level_lost`: a
/// heading below the third level is one of that. `color_changed`: a colour is the nearest there is.
/// `merged_cells`: the content is in the first of them. `cell_flattened`: a list or the like in a cell is lines
/// of text, and its pictures follow the table. `remote_image_as_link`: a picture on the web is a link, because
/// loading it would tell its server who reads. `address_as_text`: an address that no link can have here stands
/// behind the text. `diagram_as_code`: a Mermaid diagram is its source, and is not drawn. `script_as_code`: a script or a
/// widget of Trilium is its source, and does not run. `link_in_code`: code has no links, so what one led to stands after
/// the code. `search_as_text`: of a saved
/// search there is what it asks for. `web_view_as_link` and `rendered_note_as_link`: what the note showed is behind a
/// link. `drawing_as_text`: of a drawing, a mind map or a spreadsheet there are the words that could be found, and the
/// original as a file. `relation_map_redrawn`: of a relation map there is a diagram that is drawn anew, without the places of its
/// notes, and a list of links; only the list if there are too many. `relation_map_notes_gone`: notes on such a map that the
/// export does not have, which Trilium keeps there when somebody deletes them. `link_unresolved`: a link leads to a note that is not imported, and is text. On a page that was
/// there before it is still a link, to a page that never came or that the importer cannot open.
/// `continued_on_subpages`: the note has more blocks than a page can have, and goes on in pages below its own;
/// the count is how many. `page_too_large`: the page has the original as a file, because its text
/// does not fit, or takes more memory than the server has for it. `files_left_out`: a
/// page has at most 2,000 files, none of them larger than this server takes, and the names of the others. `tags_left_out`: a page has at most 100 tags.
/// `prefix_left_out`: the text that stood before a title in the tree. `attachment_without_content`,
/// `unusable_entry` and `unknown_file`: files that the export does not have, that could not be read from it, or
/// that belong to no note. `damaged_file`: its content turned out to be damaged, and the page has its name.
///
/// The last ones are about an export of Zettel. `people_and_access_left_out`: who made and changed the pages, who could
/// open them, and their public links are never imported. `space_as_page`: a space is a page with its pages below
/// it. `mention_as_text`: a mention of somebody is their name. `comment_by_another`: whoever imports a comment has written
/// it here, and it begins with the name of who wrote it. `comment_as_own`: the file says that whoever imports it has written
/// that comment, so it has no name before it. `comments_left_out`: a comment that could not be read, or one of more than a
/// page can have, or than there is memory for. An export says `damaged_content` also of a page whose text is there, if its
/// file is damaged after that.
///
/// And these about a folder of Markdown or a vault of Obsidian. `hidden_files`: files that are hidden there, such as the settings
/// and the trash of Obsidian, stay out. `properties_as_table`: what stands at the top of a note is a table at the top of its page,
/// and `front_matter_as_code`: it cannot be read, and stands there as it was written. `footnote_as_text`, `html_as_text`: these
/// stay as they are written. `callout_as_toggle`: a callout that was folded. `picture_moved`: one in a heading or a table comes
/// after that. `picture_as_link`: one inside of bold words or the like. `comment_removed`: a comment that Obsidian shows nobody.
/// `comment_unclear`: two signs `%%` can be the beginning and the end of a comment or not, so they stay with all that is between them.
/// `picture_version_left_out`: another file for the same picture, such as one for a dark screen.
/// `anchor_lost`: a link to a heading leads to its page. `name_guessed`: the ZIP has the name of a file in the letters of an older
/// system, and it can be another one.
///
/// And about properties. `people_in_values_left_out`: a value or a filter names somebody, and no file can say who that is here.
/// Only whoever imports it stays, if the file says that it is them. `relations_left_out`: a relation leads to a page that is not
/// in the export, or that whoever made it could not open. `property_taken`: the workspace has a property with this name and
/// of another kind, so the value or the column stays out. `property_without_database`: the export does not have the database
/// that the property of a value belongs to, so it is a property of the workspace. `option_added`: an existing property has
/// one more option now. `properties_left_out`: a value, a column, a view or an option that could not be read, one of more
/// than there can be, a value of one of several rows that cannot be told apart, or an option for a database that whoever imports it may not edit. `view_parts_left_out`: a filter, a sort or the like of a view that names something of these.
/// `property_kind_guessed`: the file says nothing of the kinds of the columns of a database, so each is what all of its cells look
/// like, and text in doubt. `property_as_text`: a column of a kind that there is none of here, such as a formula, is text, and a
/// value that no cell can hold stands on its page. A report that is ready
/// says `property_taken` and `option_added` as they are at that moment.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportWarning {
    MalformedEntry,
    MalformedChildren,
    MalformedAttributes,
    MalformedAttachments,
    TitleShortened,
    TitleCleaned,
    InvalidMimeType,
    SharedFile,
    InvalidFileName,
    UnusableFile,
    MissingFile,
    ParentNotImported,
    ParentUnusable,
    NestedTooDeep,
    CollectionLayoutLost,
    DamagedContent,
    InvalidUtf8,
    MarkupTooComplex,
    NestingFlattened,
    UnsupportedElement,
    FormattingLost,
    LayoutLost,
    ActiveContentRemoved,
    CommentRemoved,
    UnknownCallout,
    CustomTaskState,
    FormulaAsText,
    DiagramAsCode,
    SearchAsText,
    WebViewAsLink,
    RenderedNoteAsLink,
    DrawingAsText,
    IncludedNoteAsLink,
    EmbedAsLink,
    NoteImageAsLink,
    MissingImage,
    DrawingRemoved,
    EmbeddedDataRemoved,
    MissingAttachment,
    CheckboxLost,
    LinkRemoved,
    AnchorLost,
    Truncated,
    HeadingLevelLost,
    ColorChanged,
    MergedCells,
    CellFlattened,
    RemoteImageAsLink,
    AddressAsText,
    LinkUnresolved,
    ContinuedOnSubpages,
    PageTooLarge,
    FilesLeftOut,
    TagsLeftOut,
    PrefixLeftOut,
    AttachmentWithoutContent,
    UnusableEntry,
    UnknownFile,
    DamagedFile,
    ScriptAsCode,
    LinkInCode,
    PeopleAndAccessLeftOut,
    SpaceAsPage,
    MentionAsText,
    CommentByAnother,
    CommentAsOwn,
    CommentsLeftOut,
    HiddenFiles,
    PropertiesAsTable,
    FrontMatterAsCode,
    FootnoteAsText,
    HtmlAsText,
    CalloutAsToggle,
    PictureMoved,
    PictureAsLink,
    NameGuessed,
    CommentUnclear,
    PictureVersionLeftOut,
    RelationMapRedrawn,
    RelationMapNotesGone,
    PeopleInValuesLeftOut,
    RelationsLeftOut,
    PropertyTaken,
    PropertyWithoutDatabase,
    OptionAdded,
    PropertiesLeftOut,
    ViewPartsLeftOut,
    PropertyKindGuessed,
    PropertyAsText,
}
words!(ImportWarning {
    MalformedEntry = "malformed_entry",
    MalformedChildren = "malformed_children",
    MalformedAttributes = "malformed_attributes",
    MalformedAttachments = "malformed_attachments",
    TitleShortened = "title_shortened",
    TitleCleaned = "title_cleaned",
    InvalidMimeType = "invalid_mime_type",
    SharedFile = "shared_file",
    InvalidFileName = "invalid_file_name",
    UnusableFile = "unusable_file",
    MissingFile = "missing_file",
    ParentNotImported = "parent_not_imported",
    ParentUnusable = "parent_unusable",
    NestedTooDeep = "nested_too_deep",
    CollectionLayoutLost = "collection_layout_lost",
    DamagedContent = "damaged_content",
    InvalidUtf8 = "invalid_utf8",
    MarkupTooComplex = "markup_too_complex",
    NestingFlattened = "nesting_flattened",
    UnsupportedElement = "unsupported_element",
    FormattingLost = "formatting_lost",
    LayoutLost = "layout_lost",
    ActiveContentRemoved = "active_content_removed",
    CommentRemoved = "comment_removed",
    UnknownCallout = "unknown_callout",
    CustomTaskState = "custom_task_state",
    FormulaAsText = "formula_as_text",
    DiagramAsCode = "diagram_as_code",
    SearchAsText = "search_as_text",
    WebViewAsLink = "web_view_as_link",
    RenderedNoteAsLink = "rendered_note_as_link",
    DrawingAsText = "drawing_as_text",
    IncludedNoteAsLink = "included_note_as_link",
    EmbedAsLink = "embed_as_link",
    NoteImageAsLink = "note_image_as_link",
    MissingImage = "missing_image",
    DrawingRemoved = "drawing_removed",
    EmbeddedDataRemoved = "embedded_data_removed",
    MissingAttachment = "missing_attachment",
    CheckboxLost = "checkbox_lost",
    LinkRemoved = "link_removed",
    AnchorLost = "anchor_lost",
    Truncated = "truncated",
    HeadingLevelLost = "heading_level_lost",
    ColorChanged = "color_changed",
    MergedCells = "merged_cells",
    CellFlattened = "cell_flattened",
    RemoteImageAsLink = "remote_image_as_link",
    AddressAsText = "address_as_text",
    LinkUnresolved = "link_unresolved",
    ContinuedOnSubpages = "continued_on_subpages",
    PageTooLarge = "page_too_large",
    FilesLeftOut = "files_left_out",
    TagsLeftOut = "tags_left_out",
    PrefixLeftOut = "prefix_left_out",
    AttachmentWithoutContent = "attachment_without_content",
    UnusableEntry = "unusable_entry",
    UnknownFile = "unknown_file",
    DamagedFile = "damaged_file",
    ScriptAsCode = "script_as_code",
    LinkInCode = "link_in_code",
    PeopleAndAccessLeftOut = "people_and_access_left_out",
    SpaceAsPage = "space_as_page",
    MentionAsText = "mention_as_text",
    CommentByAnother = "comment_by_another",
    CommentAsOwn = "comment_as_own",
    CommentsLeftOut = "comments_left_out",
    HiddenFiles = "hidden_files",
    PropertiesAsTable = "properties_as_table",
    FrontMatterAsCode = "front_matter_as_code",
    FootnoteAsText = "footnote_as_text",
    HtmlAsText = "html_as_text",
    CalloutAsToggle = "callout_as_toggle",
    PictureMoved = "picture_moved",
    PictureAsLink = "picture_as_link",
    NameGuessed = "name_guessed",
    CommentUnclear = "comment_unclear",
    PictureVersionLeftOut = "picture_version_left_out",
    RelationMapRedrawn = "relation_map_redrawn",
    RelationMapNotesGone = "relation_map_notes_gone",
    PeopleInValuesLeftOut = "people_in_values_left_out",
    RelationsLeftOut = "relations_left_out",
    PropertyTaken = "property_taken",
    PropertyWithoutDatabase = "property_without_database",
    OptionAdded = "option_added",
    PropertiesLeftOut = "properties_left_out",
    ViewPartsLeftOut = "view_parts_left_out",
    PropertyKindGuessed = "property_kind_guessed",
    PropertyAsText = "property_as_text",
});
