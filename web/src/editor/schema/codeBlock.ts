import { mergeAttributes, Node } from "@tiptap/core";

import { blockAttributes, textAttribute } from "./attributes";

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
  addAttributes: () => ({ ...blockAttributes, language: textAttribute("language") }),
  parseHTML: () => [{ tag: "pre", preserveWhitespace: "full" }],
  renderHTML: ({ HTMLAttributes }) => ["pre", mergeAttributes(HTMLAttributes), ["code", 0]],
});
