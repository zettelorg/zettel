import type { ImportSource } from "@/api/types";

export interface SourceWords {
  /** What the page is called that everything is put under. */
  root: string;
  /** One note of it, and several, also at the start of a line. */
  note: string;
  notes: string;
  Notes: string;
  /** What can become tags, and what the reader has to know of them. */
  tags: {
    title: string;
    one: string;
    many: string;
    find: string;
    /** What the list of them is called, and what is said if none of them fits. */
    list: string;
    none: string;
    what: string;
    more: string;
  };
}

/** What is different about an export by the program that has made it. */
export const sourceWords = {
  trilium: {
    root: "Imported from Trilium",
    note: "note",
    notes: "notes",
    Notes: "Notes",
    tags: {
      title: "Labels that become tags",
      one: "label is",
      many: "labels are",
      find: "Find a label",
      list: "Labels of the export",
      none: "No label has",
      what: "on the notes of this export. The ticked ones become tags on their pages.",
      more: "Only labels without a value are listed. The labels that Trilium uses for itself are not among them. Labels with a value and relations are kept with the import, and are not shown in Zettel yet.",
    },
  },
  zettel: {
    root: "Imported from Zettel",
    note: "page",
    notes: "pages",
    Notes: "Pages",
    tags: {
      title: "Tags that come along",
      one: "tag is",
      many: "tags are",
      find: "Find a tag",
      list: "Tags of the export",
      none: "No tag has",
      what: "on the pages of this export. The ticked ones come along.",
      more: "A tag that this workspace has already is used as it is. A new one gets the color that it had.",
    },
  },
} as const satisfies Record<ImportSource, SourceWords>;
