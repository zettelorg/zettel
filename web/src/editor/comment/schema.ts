import { type AnyExtension, Node } from "@tiptap/core";

import { inlineNodes } from "../schema/inline";
import { marks } from "../schema/marks";

/**
 * What a comment is written in: lines of text and nothing else. A line is what a text block of a
 * page holds, so that whatever reads or writes one of those reads and writes a comment too.
 * Several lines only while they are written: what is sent is one line, with its ends in it.
 */
const Comment = Node.create({ name: "doc", topNode: true, content: "line+" });

const Line = Node.create({
  name: "line",
  content: "inline*",
  parseHTML: () => [{ tag: "p" }],
  renderHTML: () => ["p", 0],
});

const Text = Node.create({ name: "text", group: "inline" });

/** What the server takes no comment with: a colour, a formula, and a comment on a comment. */
const NOT_IN_A_COMMENT: ReadonlySet<string> = new Set(["color", "comment", "math"]);

/** Everything a comment can hold: the pieces and the marks of a line of a page, but those. */
export const commentSchema: AnyExtension[] = [
  Comment,
  Line,
  Text,
  ...inlineNodes,
  ...marks.filter(({ name }) => !NOT_IN_A_COMMENT.has(name)),
];
