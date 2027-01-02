import { Mark, markInputRule, mergeAttributes, type AnyExtension } from "@tiptap/core";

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

/** What stands between two `$$` is a formula once the second is typed. A single `$` is money. */
function betweenSigns(typed: string) {
  const match = /(?<!\$)\$\$(?!\s)([^$]+)(?<!\s)\$\$$/u.exec(typed);
  const [whole, words] = match ?? [];
  return match === null || whole === undefined || words === undefined
    ? null
    : { index: match.index, text: whole, replaceWith: words };
}

/**
 * The text is a formula in the notation of LaTeX. It is text like any other, so two people can write in one, and its
 * comments, its copies and its undo are those of text. What draws it stands in its place while nobody is in it
 * (`ui/formula/drawing.ts`).
 */
const Formula = Mark.create({
  name: "math",
  // Beside every other mark, as code is: two people can give the same words both.
  excludes: "math",
  code: true,
  exitable: true,
  parseHTML: () => [{ tag: "span[data-math]" }],
  renderHTML: () => ["span", { "data-math": "" }, 0],
  addKeyboardShortcuts() {
    const toggle = () => this.editor.commands.toggleMark(this.name);
    return { "Mod-Shift-e": toggle, "Mod-Shift-E": toggle };
  },
  addInputRules() {
    return [markInputRule({ find: betweenSigns, type: this.type })];
  },
});

export const marks: AnyExtension[] = [...simpleMarks, Link, Color, Comment, Formula];
