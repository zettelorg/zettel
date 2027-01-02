import type { ImportProblem } from "@/api/types";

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
    text: "Or it is damaged. An export is one file that ends in .zip: upload that file as it is, without unpacking it. If it is the right file, export again, since a download can break off unnoticed.",
    again: "new_export",
  },
  not_an_export: {
    title: "There are no notes in this ZIP that can be read",
    text: "It is no export of Notion, Trilium or Zettel, and it has no files that end in .md. For Obsidian or another program with notes in Markdown, zip the whole folder of your notes. In Trilium, right-click a note and choose Export. In Notion and in Zettel, choose Export in the menu of a page or a space.",
    again: "new_export",
  },
  not_a_trilium_export: {
    title: "This ZIP was not made by Trilium's export",
    text: "It has no list of notes that can be read as one of Trilium's. In Trilium, right-click a note and choose Export.",
    again: "new_export",
  },
  not_a_zettel_export: {
    title: "This export of Zettel is damaged",
    text: "The file that says what is in it cannot be read. Export again in the other workspace, and upload the new file as it is.",
    again: "new_export",
  },
  newer_export: {
    title: "A newer version of Zettel made this export",
    text: "This server could get it wrong, so it has read nothing. Whoever runs the server has to update it first. After that you can upload the same file again.",
    again: "same_file",
  },
  wrong_format: {
    title: "This export is in Markdown",
    text: "Zettel reads Trilium's HTML export, which keeps more of your notes. Export again, and choose “Text as HTML”, or “HTML” in older versions of Trilium.",
    again: "new_export",
  },
  unknown_packing: {
    title: "This archive cannot be unpacked here",
    text: "Its files are packed in another way than an export has them. That happens when it was unpacked and packed again: upload the file as it was exported, or pack it again as a normal ZIP archive.",
    again: "new_export",
  },
  too_large: {
    title: "This export is larger than this server takes",
    text: "It has more notes or files, or larger ones, than fit in one import: that is about 100,000 notes, and fewer on a server with little memory. Export a part at a time: in Trilium, right-click a note further down in the tree instead of the one at the top. In Zettel, export one space or one page.",
    again: "new_export",
  },
  unsafe: {
    title: "This file was not opened",
    text: "It has names that lead out of the archive, or it unpacks to far more than its size, which is how files are built that are meant to harm a server. If you have exported it yourself, export again.",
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
