import type { ImportSkip, ImportWarning } from "@/api/types";

/**
 * The words of the import: what the names in an export mean, why a note is left out and what will
 * differ. Written for somebody who has never looked inside an export.
 */

/** What the types of notes in an export are called here, in the plural. */
const types: Partial<Record<string, string>> = {
  page: "Pages",
  space: "Spaces",
  note: "Notes",
  folder: "Folders",
  files: "Files that no note shows",
  file: "Files",
  text: "Text notes",
  code: "Code notes",
  file: "Files",
  image: "Images",
  book: "Books and collections",
  canvas: "Canvas drawings",
  mermaid: "Mermaid diagrams",
  mindMap: "Mind maps",
  relationMap: "Relation maps",
  render: "Rendered notes",
  search: "Saved searches",
  webView: "Web views",
  noteMap: "Note maps",
  launcher: "Launcher entries",
  doc: "Built-in help pages",
  contentWidget: "Built-in widgets",
  spreadsheet: "Spreadsheets",
};

/** The name of a type of note. One that is not known here keeps the name that it has there. */
export function typeName(noteType: string): string {
  const known = Object.hasOwn(types, noteType) ? types[noteType] : undefined;
  if (known !== undefined) return known;
  return noteType === "" ? "Notes without a type" : `Notes of the type “${noteType}”`;
}

/** Why a note does not become a page. */
export const skipWords = {
  unsupported_type: "Zettel has nothing that could hold a note of this type.",
  // Only an older server says so: today's keeps them as code.
  script:
    "It is a script or a widget of Trilium, which older versions of Zettel left out. Import the export again to bring it along as code.",
  protected:
    "It is protected in Trilium, and the export holds only a placeholder for it. Unlock your protected notes in Trilium and export again to bring it along.",
  unsupported_format: "Its text was not exported as HTML.",
  missing_file: "The export does not contain its file.",
  too_large: "It is larger than this server takes.",
  invalid_id: "The export gives it no usable id.",
  duplicate_id: "The export gives another note the same id.",
  clone_without_original: "It is a second place of a note that is not in this export.",
  shared_file: "Its file is the content of another note in the export.",
  unknown_packing:
    "Its content is packed in a way that this server cannot read. Upload the file as it was exported.",
  unreadable: "What the export says about it is damaged.",
  unsafe_name:
    "Its name is one that no path can have. Give it another one, and import the folder again.",
  unpacks_too_far:
    "It unpacks to far more than it takes in the ZIP, as a file does that attacks a server. A picture of one colour does so as well.",
  no_file: "It is a link to something else, or no file at all.",
} as const satisfies Record<ImportSkip, string>;

/** What a warning means for the pages, from what is lost to what only looks different. */
export type WarningGroup = "empty" | "text_only" | "left_out" | "changed" | "moved" | "export";

/** The groups, the gravest first, each under a heading that is right before an import and after it. */
export const warningGroups: readonly { group: WarningGroup; title: string }[] = [
  { group: "empty", title: "Empty and damaged pages" },
  { group: "text_only", title: "Pages with only their text" },
  { group: "left_out", title: "Left out of pages" },
  { group: "changed", title: "Kept, and different from the original" },
  { group: "moved", title: "Pages in another place" },
  { group: "export", title: "Oddities in the export itself" },
];

interface WarningWords {
  group: WarningGroup;
  /** What it is, and what becomes of it. */
  what: string;
}

export const warningWords = {
  damaged_content: {
    group: "empty",
    what: "Notes or pages that are damaged in the export. What can be read of them is there.",
  },
  missing_file: {
    group: "empty",
    what: "Notes whose content the export lists and does not contain.",
  },
  damaged_file: {
    group: "left_out",
    what: "Files that turned out to be damaged in the export. Their name is on the page.",
  },
  files_left_out: {
    group: "left_out",
    what: "Files that are larger than this server takes, or more than the 2,000 that a page can have. Their name is on the page.",
  },
  attachment_without_content: {
    group: "left_out",
    what: "Attachments that the export lists and does not contain.",
  },
  tags_left_out: {
    group: "left_out",
    what: "Labels beyond the first hundred of a note. A page has at most a hundred tags.",
  },
  prefix_left_out: {
    group: "left_out",
    what: "Prefixes that Trilium showed before a title in the tree.",
  },
  unusable_file: {
    group: "empty",
    what: "Notes whose content has a file name that cannot be used.",
  },
  markup_too_complex: {
    group: "text_only",
    what: "Notes too large or too deeply nested to convert. Their text, the addresses of their links and the descriptions of their images are kept.",
  },
  page_too_large: {
    group: "text_only",
    what: "Notes whose text no page can hold. Their page has the original as a file.",
  },
  active_content_removed: {
    group: "left_out",
    what: "Scripts and style sheets inside notes.",
  },
  comment_removed: { group: "left_out", what: "Comments in the notes that a reader does not see." },
  drawing_removed: {
    group: "left_out",
    what: "Drawings inside the text of a note. Their text is kept.",
  },
  embedded_data_removed: {
    group: "left_out",
    what: "Files, pictures and videos that were written into the text of a note itself.",
  },
  link_removed: {
    group: "left_out",
    what: "Links whose address is not safe or not understood. Their text is kept.",
  },
  missing_image: {
    group: "left_out",
    what: "Images that are not in the export, or in a format that is not safe to show.",
  },
  missing_attachment: {
    group: "left_out",
    what: "Links to attachments that the export does not contain. Their text is kept.",
  },
  malformed_attributes: {
    group: "left_out",
    what: "Labels and relations that the export gives no name.",
  },
  malformed_attachments: {
    group: "left_out",
    what: "Attachments that the export gives no usable id.",
  },
  malformed_children: {
    group: "left_out",
    what: "Notes whose list of sub-notes cannot be read. What was under them is not imported.",
  },
  people_and_access_left_out: {
    group: "left_out",
    what: "Who made and changed the pages, who could open them, and their public links. The pages are yours now, and whoever can open the place that you choose can open them.",
  },
  hidden_files: {
    group: "left_out",
    what: "Hidden files, such as the settings and the trash of Obsidian.",
  },
  comments_left_out: {
    group: "left_out",
    what: "Comments that cannot be read, or that are more than a page can have or than there was memory for.",
  },
  shared_file: {
    group: "left_out",
    what: "Attachments whose file belongs to another note of the export. They come without it.",
  },
  continued_on_subpages: {
    group: "changed",
    what: "Further pages for notes that are too long for one. The rest of such a note goes on in pages below it, and each says where.",
  },
  space_as_page: {
    group: "changed",
    what: "Spaces of the other workspace. Each becomes a page with its pages inside, because a space of its own could be open to more people.",
  },
  mention_as_text: {
    group: "changed",
    what: "Mentions of people. Their name is kept as text, and nobody is told.",
  },
  comment_by_another: {
    group: "changed",
    what: "Comments by other people. They come in your name, and begin with the name of who wrote them.",
  },
  comment_as_own: {
    group: "changed",
    what: "Comments that you wrote yourself, as the file says. They come in your name, without a name before them.",
  },
  properties_as_table: {
    group: "changed",
    what: "Notes with properties at their top. They are a table at the top of the page. Titles, tags, aliases and dates are taken over.",
  },
  front_matter_as_code: {
    group: "changed",
    what: "Notes whose front matter cannot be read. It stands at the top of the page as it was written.",
  },
  callout_as_toggle: {
    group: "changed",
    what: "Callouts that were folded. They become toggles, with their icon and without their color.",
  },
  footnote_as_text: {
    group: "changed",
    what: "Footnotes. They stand where they were written, with their mark as text.",
  },
  html_as_text: {
    group: "changed",
    what: "HTML in the text of a note. It stays as it was written.",
  },
  picture_moved: {
    group: "changed",
    what: "Pictures in a heading or a table. They come after it.",
  },
  picture_as_link: {
    group: "changed",
    what: "Pictures between bold words or the like. They become links to the picture.",
  },
  heading_level_lost: {
    group: "changed",
    what: "Headings below the third level. They become headings of the third level.",
  },
  color_changed: {
    group: "changed",
    what: "Colors that Zettel does not have. The text gets the nearest one.",
  },
  merged_cells: {
    group: "changed",
    what: "Cells of tables that were merged. Their content is in the first of them.",
  },
  cell_flattened: {
    group: "changed",
    what: "Lists, pictures and the like in the cell of a table. They become lines of text, and the pictures follow the table.",
  },
  remote_image_as_link: {
    group: "changed",
    what: "Pictures that are loaded from the web. They become links, since loading one tells its server who reads the page.",
  },
  address_as_text: {
    group: "changed",
    what: "Links whose address Zettel cannot use. The address stands behind the text.",
  },
  link_unresolved: {
    group: "changed",
    what: "Links to notes or files that are not there. Their text is kept.",
  },
  diagram_as_code: {
    group: "changed",
    what: "Mermaid diagrams. Their source is on the page as code, and is not drawn yet.",
  },
  script_as_code: {
    group: "changed",
    what: "Scripts and widgets of Trilium. They are kept as code and do not run here.",
  },
  link_in_code: {
    group: "changed",
    what: "Links in code. The code is unchanged and has no links in it, so they stand below it.",
  },
  search_as_text: {
    group: "changed",
    what: "Saved searches. What they look for is on the page as text, and does not run.",
  },
  web_view_as_link: {
    group: "changed",
    what: "Web views. Their page has a link to what they showed.",
  },
  rendered_note_as_link: {
    group: "changed",
    what: "Notes that show what another note makes. Their page has a link to that note.",
  },
  drawing_as_text: {
    group: "changed",
    what: "Drawings, mind maps and spreadsheets. Their page has the words in them, and the original as a file.",
  },
  formula_as_text: { group: "changed", what: "Formulas. They are kept as their TeX source." },
  included_note_as_link: {
    group: "changed",
    what: "Notes shown inside other notes. They become links to their page.",
  },
  embed_as_link: {
    group: "changed",
    what: "Embedded media, such as a video from the web. It becomes a link.",
  },
  note_image_as_link: {
    group: "changed",
    what: "Pictures that show another note, such as a drawing. They become links to its page.",
  },
  collection_layout_lost: {
    group: "changed",
    what: "Notes that showed their sub-notes as a table, a board or the like. They become ordinary pages with their sub-pages inside.",
  },
  formatting_lost: {
    group: "changed",
    what: "Formatting that Zettel does not have, such as subscript or a font size. The text is kept.",
  },
  layout_lost: {
    group: "changed",
    what: "Columns, tabs and similar layouts. Their content is kept, in the order it reads.",
  },
  unsupported_element: {
    group: "changed",
    what: "Elements that Zettel has no block for. Their text is kept.",
  },
  unknown_callout: {
    group: "changed",
    what: "Callouts of a kind that Zettel does not know. They become plain note callouts.",
  },
  custom_task_state: {
    group: "changed",
    what: "To-do items in a state other than open and done. They become open.",
  },
  checkbox_lost: {
    group: "changed",
    what: "Checkboxes outside to-do lists. Whether they were ticked is lost.",
  },
  anchor_lost: {
    group: "changed",
    what: "Links to a place inside a page. They lead to the page, and not to the place.",
  },
  nesting_flattened: {
    group: "changed",
    what: "Blocks nested more than 32 levels deep. They move up to the 32nd level.",
  },
  invalid_utf8: {
    group: "changed",
    what: "Characters that cannot be read. Each becomes a replacement mark.",
  },
  title_shortened: {
    group: "changed",
    what: "Titles that are too long. They are cut, and a text note keeps its full title as a heading.",
  },
  title_cleaned: {
    group: "changed",
    what: "Titles with a line break or a control character in them. Those become spaces.",
  },
  parent_not_imported: {
    group: "moved",
    what: "Notes or pages under one that is left out, or that whoever made the export could not open. They move up to the nearest page above it.",
  },
  parent_unusable: {
    group: "moved",
    what: "Notes under an entry that cannot be read. They move up to the nearest page above it.",
  },
  nested_too_deep: {
    group: "moved",
    what: "Notes more than 62 levels down. Their pages are beside those of the 62nd level.",
  },
  malformed_entry: {
    group: "export",
    what: "Entries in the export's list of notes that are no notes. They are passed over.",
  },
  invalid_mime_type: {
    group: "export",
    what: "Files whose kind the export states in a way that cannot be right. It is worked out from the file instead.",
  },
  name_guessed: {
    group: "export",
    what: "Files whose name was written by an older system. It is read with the likeliest letters, and links to them may not be found.",
  },
  invalid_file_name: {
    group: "export",
    what: "Files that the export names in a way that cannot be used.",
  },
  unusable_entry: {
    group: "export",
    what: "Files of the export that cannot be read from it.",
  },
  unknown_file: {
    group: "export",
    what: "Files of the export that belong to no note. They are not imported.",
  },
  truncated: {
    group: "export",
    what: "Further kinds of differences. There were more than are counted one by one.",
  },
} as const satisfies Record<ImportWarning, WarningWords>;
