import type { ImportSource } from "@/api/types";

interface SourceWords {
  /** What the page is called that everything is put under. */
  root: string;
  /** One note of it, and several. */
  note: string;
  notes: string;
  /** What can become tags, and what the reader has to know of them. */
  tags: { title: string; one: string; many: string; find: string; what: string; more: string };
}

/** What is different about an export by the program that has made it. */
export const sourceWords = {
  trilium: {
    root: "Imported from Trilium",
    note: "note",
    notes: "notes",
    tags: {
      title: "Labels that become tags",
      one: "label is",
      many: "labels are",
      find: "Find a label",
      what: "on the notes of this export. The ticked ones become tags on their pages.",
      more: "Only labels without a value are listed. The labels that Trilium uses for itself are not among them. Labels with a value and relations are kept with the import, and are not shown in Zettel yet.",
    },
  },
  zettel: {
    root: "Imported from Zettel",
    note: "page",
    notes: "pages",
    tags: {
      title: "Tags that come along",
      one: "tag is",
      many: "tags are",
      find: "Find a tag",
      what: "on the pages of this export. The ticked ones come along.",
      more: "A tag that this workspace has already is used as it is. A new one gets the color that it had.",
    },
  },
  markdown: {
    root: "Imported from Markdown",
    note: "note",
    notes: "notes",
    tags: {
      title: "Tags that come along",
      one: "tag is",
      many: "tags are",
      find: "Find a tag",
      what: "at the top of these notes. The ticked ones come along.",
      more: "A tag that this workspace has already is used as it is.",
    },
  },
  obsidian: {
    root: "Imported from Obsidian",
    note: "note",
    notes: "notes",
    tags: {
      title: "Tags that come along",
      one: "tag is",
      many: "tags are",
      find: "Find a tag",
      what: "in the notes of this vault, at their top or in their text. The ticked ones come along.",
      more: "A tag that this workspace has already is used as it is. One in the text also stays there. A tag inside of another, such as home/kitchen, is one tag with that name.",
    },
  },
} as const satisfies Record<ImportSource, SourceWords>;
