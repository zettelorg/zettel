import { Node } from "@tiptap/core";
import type { TagParseRule } from "@tiptap/pm/model";

import { blockAttributes, readWhole } from "./attributes";
import { displayLevel, START, textBlockAttributes } from "./kinds";

type Values = Record<string, unknown>;

/** Depth of a list item in its list, so that nested HTML lists keep their shape. */
function listDepth(element: HTMLElement): number {
  let depth = -1;
  for (let parent = element.parentElement; parent; parent = parent.parentElement) {
    if (parent.nodeName === "UL" || parent.nodeName === "OL") depth++;
  }
  return Math.max(depth, 0);
}

function listItem(element: HTMLElement): Values {
  const list = element.parentElement;
  if (list?.nodeName !== "OL") return { kind: "bulleted" };
  const isFirst = list.firstElementChild === element;
  const start = isFirst ? readWhole(list.getAttribute("start"), START) : null;
  return { kind: "numbered", start };
}

/** A quote around other blocks is not a block itself; they become the quote. */
const quote = (element: HTMLElement): Values | false =>
  element.querySelector("p, ul, ol, pre, blockquote, table, h1, h2, h3, h4, h5, h6") === null && {
    kind: "quote",
  };

const paragraph = (element: HTMLElement): Values => ({
  kind: element.closest("blockquote") ? "quote" : "paragraph",
});

function rule(tag: string, read: (element: HTMLElement) => Values | false): TagParseRule {
  return {
    tag,
    getAttrs: (element) => {
      const values = read(element);
      return values && { indent: listDepth(element), ...values };
    },
  };
}

const foreignRules: TagParseRule[] = [
  // The first paragraph of a list item is the item, and a table cell holds text, not blocks.
  { tag: "li > p:first-child, td p, th p", skip: true },
  ...[1, 2, 3, 4, 5, 6].map((level) =>
    rule(`h${level}`, () => ({ kind: "heading", level: displayLevel(level) })),
  ),
  rule("li", listItem),
  rule("blockquote", quote),
  rule("p", paragraph),
];

export const TextBlock = Node.create({
  name: "textBlock",
  priority: 1000,
  group: "block",
  content: "inline*",
  defining: true,
  addAttributes: () => ({ ...blockAttributes, ...textBlockAttributes }),
  parseHTML: () => [{ tag: "div[data-kind]" }, ...foreignRules],
  renderHTML: ({ HTMLAttributes }) => ["div", HTMLAttributes, 0],
});
