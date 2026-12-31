import type { ImportProblem, ImportSkip, ImportWarning } from "@/api/types";

/**
 * The words of the import: what Trilium's names mean, why a note is left out, what will differ,
 * and why an import failed. Written for somebody who has never looked inside an export.
 */

/** What Trilium's types of notes are called here, in the plural. */
const types: Partial<Record<string, string>> = {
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

/** The name of a type of note. One that is not known here keeps the name Trilium gave it. */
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
    "Its content is packed in a way that this server cannot read. Trilium does not do that: upload the file as Trilium made it.",
} as const satisfies Record<ImportSkip, string>;

/** What a warning means for the pages, from what is lost to what only looks different. */
export type WarningGroup = "empty" | "text_only" | "left_out" | "changed" | "moved" | "export";

/** The groups, the gravest first, each under a heading that is right before an import and after it. */
export const warningGroups: readonly { group: WarningGroup; title: string }[] = [
  { group: "empty", title: "Empty pages" },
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
    what: "Notes whose content is damaged in the export.",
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
  comment_removed: { group: "left_out", what: "Hidden comments in the markup of notes." },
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
  shared_file: {
    group: "left_out",
    what: "Attachments whose file belongs to another note of the export. They come without it.",
  },
  continued_on_subpages: {
    group: "changed",
    what: "Further pages for notes that are too long for one. The rest of such a note goes on in pages below it, and each says where.",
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
    what: "Links to notes that are not imported. Their text is kept.",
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
    what: "Notes under a note that is left out. They move up to the nearest page above it.",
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

interface ProblemWords {
  /** What is wrong, in a line. */
  title: string;
  /** What that means, and what to do next. */
  text: string;
  /** Whether choosing the same file again can help. */
  again: "same_file" | "new_export" | "ask_admin";
}

/** Why an import failed as a whole. */
export const problemWords = {
  not_a_zip: {
    title: "This file is not a ZIP archive",
    text: "Or it is damaged. Trilium's export makes one file that ends in .zip: upload that file as it is, without unpacking it. If it is the right file, export again, since a download can break off unnoticed.",
    again: "new_export",
  },
  not_a_trilium_export: {
    title: "This ZIP was not made by Trilium's export",
    text: "It lacks the list of notes that Trilium puts into every export. A folder that was zipped by hand does not have it. In Trilium, right-click a note and choose Export.",
    again: "new_export",
  },
  wrong_format: {
    title: "This export is in Markdown",
    text: "Zettel reads Trilium's HTML export, which keeps more of your notes. Export again, and choose “Text as HTML”, or “HTML” in older versions of Trilium.",
    again: "new_export",
  },
  unknown_packing: {
    title: "This archive cannot be unpacked here",
    text: "Its files are packed in another way than Trilium does it. That happens when an export was unpacked and packed again: upload the file as Trilium made it, or pack it again as a normal ZIP archive.",
    again: "new_export",
  },
  too_large: {
    title: "This export is larger than this server takes",
    text: "It has more notes or files, or larger ones, than fit in one import: that is about 100,000 notes, and fewer on a server with little memory. Export a part at a time: right-click a note further down in Trilium's tree instead of the one at the top.",
    again: "new_export",
  },
  unsafe: {
    title: "This file was not opened",
    text: "It has names that lead out of the archive, or it unpacks to far more than its size, which is how files are built that are meant to harm a server. If Trilium made this file, export again.",
    again: "new_export",
  },
  interrupted: {
    title: "The upload broke off",
    text: "The whole file did not arrive, so nothing was read and nothing was imported. Upload it again.",
    again: "same_file",
  },
  no_room: {
    title: "The workspace has no room for the files of this export",
    text: "An admin of the workspace can make room, or you can export a smaller part of your notes.",
    again: "ask_admin",
  },
  place_lost: {
    title: "The place for the pages is gone",
    text: "The page that everything goes under was moved to the trash or deleted, or you may not write there any more. Import the same file again, and choose a place where you can add pages.",
    again: "same_file",
  },
  internal: {
    title: "Something went wrong on the server",
    text: "That is a fault of the server, not of your export. Try again. If it fails again, whoever runs the server finds the reason in its log.",
    again: "same_file",
  },
} as const satisfies Record<ImportProblem, ProblemWords>;
