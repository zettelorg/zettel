import { mergeAttributes, Node } from "@tiptap/core";

import { blockAttributes, choiceAttribute, numberAttribute, textAttribute } from "./attributes";

/** How high an HTML block can be made, in pixels. */
export const HTML_HEIGHT = { min: 40, max: 2000 };

/** What the language and the `view` of an HTML block are: code that is shown as what it makes. */
export const AS_HTML = "html";

/** The language of code that is shown as the diagram it describes. */
export const MERMAID = "mermaid";

/**
 * A node of its own, because its text carries no marks. Not Tiptap's code block, whose shortcuts
 * and input rules replace the block and drop its id and indent. Highlighting is a plugin.
 */
export const CodeBlock = Node.create({
  name: "codeBlock",
  group: "block",
  content: "text*",
  marks: "",
  code: true,
  defining: true,
  addAttributes: () => ({
    ...blockAttributes,
    language: textAttribute("language"),
    view: choiceAttribute("view", [AS_HTML]),
    height: numberAttribute("height", HTML_HEIGHT),
  }),
  parseHTML: () => [{ tag: "pre", preserveWhitespace: "full" }],
  renderHTML: ({ HTMLAttributes }) => ["pre", mergeAttributes(HTMLAttributes), ["code", 0]],
});
