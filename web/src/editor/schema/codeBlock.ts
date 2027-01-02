import { mergeAttributes, Node } from "@tiptap/core";

import type { LongLines } from "@/api/types";
import type { HTML_HEIGHT as SHOWN_HEIGHT } from "@/ui/shown/html/height";

import { blockAttributes, choiceAttribute, numberAttribute, textAttribute } from "./attributes";

/**
 * How high an HTML block can be made, in pixels. What shows one has the same numbers, and `tsc`
 * fails when the two differ. They are written here once more because the editor itself would
 * otherwise share a file with what is fetched for such a block alone.
 */
export const HTML_HEIGHT: typeof SHOWN_HEIGHT = { min: 40, max: 2000 };

/** What the language and the `view` of an HTML block are: code that is shown as what it makes. */
export const AS_HTML = "html";

/** What `longLines` is of code whose long lines are broken. Without it they go on, and the code scrolls. */
export const WRAP = "wrap" satisfies LongLines;

/** The language of code that is shown as the diagram it describes: one word for whoever draws one. */
export { MERMAID } from "@/ui/shown/diagram/language";
/** And that of code that is shown as a formula. */
export { MATH } from "@/ui/shown/formula/language";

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
    longLines: choiceAttribute("longLines", [WRAP]),
    view: choiceAttribute("view", [AS_HTML]),
    height: numberAttribute("height", HTML_HEIGHT),
  }),
  parseHTML: () => [{ tag: "pre", preserveWhitespace: "full" }],
  renderHTML: ({ HTMLAttributes }) => ["pre", mergeAttributes(HTMLAttributes), ["code", 0]],
});
