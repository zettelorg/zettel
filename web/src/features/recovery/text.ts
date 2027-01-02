import type { Block, BlockContent, HeadingLevel, Inline, PageId, TableRow } from "@/api/types";

/** What a page as text needs to know of the workspace: what a linked page is called. */
export interface Names {
  /** The title of a page that the reader can open, or `null`. */
  title: (page: PageId) => string | null;
}

const NO_PAGE = "a page that you cannot open";

const pageName = (page: PageId, names: Names): string => {
  const title = names.title(page);
  if (title === null) return NO_PAGE;
  return title === "" ? "Untitled" : title;
};

function inlineText(piece: Inline, names: Names): string {
  switch (piece.type) {
    case "text":
      return piece.text;
    case "line_break":
      return "\n";
    case "mention":
      // Who it is depends on who reads, and the text of a page does not hold the name.
      return "@somebody";
    case "page_link":
      return pageName(piece.page_id, names);
  }
}

const lineText = (line: readonly Inline[], names: Names): string =>
  line.map((piece) => inlineText(piece, names)).join("");

const hashes: Record<HeadingLevel, string> = { one: "#", two: "##", three: "###" };

const tableText = (rows: readonly TableRow[], names: Names): string =>
  rows.map(({ cells }) => cells.map(({ text }) => lineText(text, names)).join("\t")).join("\n");

/** The blocks that are a line of text, of whatever kind. */
export type LineContent = Extract<BlockContent, { text: Inline[] }>;

/** A line of text, with the mark that plain text has for its kind before it. */
function lineOf(content: LineContent, number: number, names: Names): string {
  const text = lineText(content.text, names);
  switch (content.type) {
    // A link that is shown as a preview or a player is the line that it is.
    case "paragraph":
    case "toggle":
    case "callout":
    case "link_preview":
    case "embed":
      return text;
    case "heading":
      return `${hashes[content.level]} ${text}`;
    case "bulleted":
      return `- ${text}`;
    case "numbered":
      return `${number}. ${text}`;
    case "todo":
      return `${content.state === "done" ? "[x]" : "[ ]"} ${text}`;
    case "quote":
      return `> ${text}`;
  }
}

/** What stands for the block that lists the headings, where they are not drawn. */
export const CONTENTS = "The headings of the page";

/** A block as text. What is no text is named. */
function contentText(content: BlockContent, number: number, names: Names): string {
  if (content.type === "code" || content.type === "html" || content.type === "unsupported") {
    return content.text;
  }
  if (content.type === "divider") return "---";
  if (content.type === "contents") return `[${CONTENTS}]`;
  if (content.type === "image")
    return content.alt === "" ? "[Picture]" : `[Picture: ${content.alt}]`;
  if (content.type === "file") return `[File: ${content.name}]`;
  if (content.type === "page_link" || content.type === "database")
    return pageName(content.page_id, names);
  if (content.type === "table") return tableText(content.rows, names);
  return lineOf(content, number, names);
}

/** The number of each block that is an item of a numbered list, by its place in `blocks`. */
export function numbers(blocks: readonly Block[]): number[] {
  /** The number of the last item on each level, while the list there goes on. */
  const running = new Map<number, number>();
  return blocks.map(({ indent, content }) => {
    // Whatever is further in belonged to a list that has ended.
    for (const level of [...running.keys()]) if (level > indent) running.delete(level);
    if (content.type !== "numbered") {
      running.delete(indent);
      return 0;
    }
    const number = content.start ?? (running.get(indent) ?? 0) + 1;
    running.set(indent, number);
    return number;
  });
}

/**
 * The blocks of a page as plain text, to copy elsewhere: one block to a line, nested ones moved
 * in, each kind of line in the mark that plain text has for it. Formatting inside a line is not
 * kept, and neither are the bytes of pictures and files, which are named.
 */
export function blocksAsText(blocks: readonly Block[], names: Names): string {
  const numbered = numbers(blocks);
  return blocks
    .map(({ indent, content }, at) => {
      const margin = "  ".repeat(indent);
      return contentText(content, numbered[at] ?? 1, names)
        .split("\n")
        .map((line) => margin + line)
        .join("\n");
    })
    .join("\n");
}

const depth: Record<HeadingLevel, number> = { one: 1, two: 2, three: 3 };

/**
 * The level each heading of `blocks` has in the outline of the page that shows them, below a
 * heading of the level `under`; 0 for a block that is no heading. A document may begin with any
 * level and skip one, and an outline may not: it goes deeper one step at a time. So the first
 * heading is one below `under`, a deeper one is one step further in, and one that is not deeper
 * goes back as far as it says, and never above the first.
 */
export function headingLevels(blocks: readonly Block[], under: number): number[] {
  const top = under + 1;
  /** The headings that are open, as the document has them and as the outline does. */
  let last: { own: number; shown: number } | null = null;
  return blocks.map(({ content }) => {
    if (content.type !== "heading") return 0;
    const own = depth[content.level];
    let shown = top;
    if (last !== null) {
      shown = own > last.own ? last.shown + 1 : Math.max(top, last.shown - (last.own - own));
    }
    last = { own, shown };
    return shown;
  });
}
