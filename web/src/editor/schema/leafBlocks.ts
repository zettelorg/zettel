import { mergeAttributes, Node, type AnyExtension, type Attributes } from "@tiptap/core";

import { blockAttributes, numberAttribute, textAttribute } from "./attributes";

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

/** Blocks without text. They hold ids only: names and addresses depend on who reads the page. */
export const leafBlocks: AnyExtension[] = [
  leafBlock("divider", {}, ["hr"]),
  leafBlock("image", {
    fileId: textAttribute("fileId"),
    alt: textAttribute("alt"),
    /** Percent of the text width. */
    width: numberAttribute("width", { min: 10, max: 100 }),
  }),
  leafBlock("file", { fileId: textAttribute("fileId"), name: textAttribute("name") }),
  leafBlock("pageBlock", { pageId: textAttribute("pageId") }),
];
