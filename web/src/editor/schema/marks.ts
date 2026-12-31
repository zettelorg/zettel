import { Mark, mergeAttributes, type AnyExtension } from "@tiptap/core";

import { tagColors } from "@/ui/Tag";

import { choiceAttribute, textAttribute } from "./attributes";
import { Link } from "./href";
import { simpleMarks } from "./simpleMarks";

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

export const marks: AnyExtension[] = [...simpleMarks, Link, Color, Comment];
