import { Mark, mergeAttributes, type AnyExtension } from "@tiptap/core";
import { Bold } from "@tiptap/extension-bold";
import { Code } from "@tiptap/extension-code";
import { Italic } from "@tiptap/extension-italic";
import { Strike } from "@tiptap/extension-strike";
import { Underline } from "@tiptap/extension-underline";

import { tagColors } from "@/ui/Tag";

import { choiceAttribute, textAttribute } from "./attributes";
import { Link } from "./href";

/**
 * Tiptap's inline code refuses every other mark. Two people who format the same words, one as code
 * and one as bold, would then make a page that breaks the schema, which stops it for everybody.
 */
const InlineCode = Code.extend({ excludes: "code" });

const Color = Mark.create({
  name: "color",
  addAttributes: () => ({
    text: choiceAttribute("text", tagColors),
    background: choiceAttribute("background", tagColors),
  }),
  parseHTML: () => [{ tag: "span[data-text]" }, { tag: "span[data-background]" }],
  renderHTML: ({ HTMLAttributes }) => ["span", mergeAttributes(HTMLAttributes), 0],
});

/** `excludes: ""` lets two comments cover the same text. The binding then stores `comment--hash`. */
const Comment = Mark.create({
  name: "comment",
  excludes: "",
  inclusive: false,
  addAttributes: () => ({ threadId: textAttribute("threadId") }),
  parseHTML: () => [],
  renderHTML: ({ HTMLAttributes }) => ["span", mergeAttributes(HTMLAttributes), 0],
});

export const marks: AnyExtension[] = [
  Bold,
  Italic,
  Underline,
  Strike,
  InlineCode,
  Link,
  Color,
  Comment,
];
