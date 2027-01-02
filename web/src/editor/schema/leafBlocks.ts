import { mergeAttributes, Node, type AnyExtension, type Attributes } from "@tiptap/core";

import type { ImageAlign } from "@/api/types";

import { blockAttributes, choiceAttribute, numberAttribute, textAttribute } from "./attributes";

function leafBlock(name: string, attributes: Attributes, foreignTags: string[] = []): AnyExtension {
  return Node.create({
    name,
    group: "block",
    atom: true,
    draggable: true,
    addAttributes: () => ({ ...blockAttributes, ...attributes }),
    parseHTML: () => [`div[data-type="${name}"]`, ...foreignTags].map((tag) => ({ tag })),
    renderHTML: ({ HTMLAttributes }) => [
      "div",
      mergeAttributes(HTMLAttributes, { "data-type": name }),
    ],
  });
}

/** No picture is larger, and a number that is none says nothing. */
const PIXELS = { min: 1, max: 100_000 };

/** Where a picture can be but where the text begins, which is not written. */
const ALIGNS = ["center", "end"] satisfies ImageAlign[];

/** Blocks without text. They hold ids only: names and addresses depend on who reads the page. */
export const leafBlocks: AnyExtension[] = [
  leafBlock("divider", {}, ["hr"]),
  leafBlock("image", {
    fileId: textAttribute("fileId"),
    alt: textAttribute("alt"),
    /** Percent of the text width. */
    width: numberAttribute("width", { min: 10, max: 100 }),
    /** Where on its line it is, when it is narrower than the text. */
    align: choiceAttribute("align", ALIGNS),
    /** How large the picture is in its own pixels: its place is kept before it has loaded. */
    naturalWidth: numberAttribute("naturalWidth", PIXELS),
    naturalHeight: numberAttribute("naturalHeight", PIXELS),
  }),
  leafBlock("file", { fileId: textAttribute("fileId"), name: textAttribute("name") }),
  leafBlock("pageBlock", { pageId: textAttribute("pageId") }),
  leafBlock("databaseBlock", { pageId: textAttribute("pageId"), viewId: textAttribute("viewId") }),
  leafBlock("contents", {}),
];
