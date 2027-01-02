import type { ImportSkip } from "@/api/types";

/** What is said of the notes of an export: of which type they are, and why one is left out. */

/** What the types of notes in an export are called here, in the plural. */
const types: Partial<Record<string, string>> = {
  page: "Pages",
  database: "Databases",
  row: "Rows of databases",
  space: "Spaces",
  note: "Notes",
  folder: "Folders",
  files: "Files that no note shows",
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
