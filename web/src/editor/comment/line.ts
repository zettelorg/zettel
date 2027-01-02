import type { JSONContent } from "@tiptap/core";
import type { Mark as StoredMark, Node } from "@tiptap/pm/model";

import { parseId, parseText } from "@/api/boundary";
import { parseHref } from "@/api/href";
import type { BlockColor, Inline, Mark } from "@/api/types";
import { tagColors } from "@/ui/Tag";

/**
 * A line of text as the server has it (`Inline[]`), and as the editor has it: the one place where
 * the two forms meet for something that is not the text of a page, such as a comment. The server's
 * form is the truth. `line.test.ts` holds both directions against the lines that the server's own
 * tests wrote (`contract/generated/`), so a piece or a mark that one side learns stops the build
 * here, and the tests there, until the other side knows it.
 */

type Text = Extract<Inline, { type: "text" }>;
type StoredMarkJson = NonNullable<JSONContent["marks"]>[number];

function storedMark(mark: Mark): StoredMarkJson {
  switch (mark.type) {
    case "bold":
    case "italic":
    case "underline":
    case "strike":
    case "code":
    case "math":
      return { type: mark.type };
    case "link":
      return { type: "link", attrs: { href: mark.href } };
    case "color":
      return { type: "color", attrs: { text: mark.text, background: mark.background } };
    case "comment":
      return { type: "comment", attrs: { threadId: mark.thread_id } };
  }
}

function stored(piece: Inline): JSONContent {
  switch (piece.type) {
    case "text":
      return { type: "text", text: piece.text, marks: piece.marks.map(storedMark) };
    case "line_break":
      return { type: "hardBreak" };
    case "mention":
      return { type: "mention", attrs: { id: piece.id, userId: piece.user_id } };
    case "page_link":
      return { type: "pageLink", attrs: { pageId: piece.page_id } };
  }
}

/** The editor has no text without letters. */
const hasLetters = (piece: Inline): boolean => piece.type !== "text" || piece.text !== "";

/** What a line of the server is in a text block of the editor. */
export const contentOf = (line: readonly Inline[]): JSONContent[] =>
  line.filter(hasLetters).map(stored);

type Attrs = Readonly<Record<string, unknown>>;

const textIn = (attrs: Attrs, name: string): string | undefined => {
  const value = attrs[name];
  return typeof value === "string" ? value : undefined;
};

const colorIn = (attrs: Attrs, name: string): BlockColor | null =>
  tagColors.find((color) => color === attrs[name]) ?? null;

/**
 * What the server reads of each mark of the editor, by the name both have for it. `null` for one
 * that it reads as no mark: a link whose address it refuses, a comment without a thread.
 */
const marks: { [Type in Mark["type"]]: (attrs: Attrs) => Extract<Mark, { type: Type }> | null } = {
  bold: () => ({ type: "bold" }),
  italic: () => ({ type: "italic" }),
  underline: () => ({ type: "underline" }),
  strike: () => ({ type: "strike" }),
  code: () => ({ type: "code" }),
  math: () => ({ type: "math" }),
  link: (attrs) => {
    const href = parseHref(attrs["href"]);
    return href === null ? null : { type: "link", href };
  },
  color: (attrs) => ({
    type: "color",
    text: colorIn(attrs, "text"),
    background: colorIn(attrs, "background"),
  }),
  comment: (attrs) => {
    const thread_id = parseId("ThreadId", textIn(attrs, "threadId"));
    return thread_id === null ? null : { type: "comment", thread_id };
  },
};

const markReaders = new Map<string, (attrs: Attrs) => Mark | null>(Object.entries(marks));

/** The order in which the server writes the marks of a piece, whatever order the editor has them in. */
const rank = {
  bold: 0,
  italic: 1,
  underline: 2,
  strike: 3,
  code: 4,
  math: 5,
  link: 6,
  color: 7,
  comment: 8,
} as const satisfies Record<Mark["type"], number>;

const threadOf = (mark: Mark): string => (mark.type === "comment" ? mark.thread_id : "");

const inOrder = (a: Mark, b: Mark): number =>
  rank[a.type] - rank[b.type] || threadOf(a).localeCompare(threadOf(b));

const marksOf = (of: readonly StoredMark[]): Mark[] =>
  of.flatMap(({ type, attrs }) => markReaders.get(type.name)?.(attrs) ?? []).sort(inOrder);

/** Each piece of a line, with the name that the editor has for its node. */
const pieces: {
  [Type in Inline["type"]]: {
    node: string;
    read: (node: Node) => Extract<Inline, { type: Type }> | null;
  };
} = {
  text: {
    node: "text",
    read: (node) => ({ type: "text", text: node.text ?? "", marks: marksOf(node.marks) }),
  },
  line_break: { node: "hardBreak", read: () => ({ type: "line_break" }) },
  mention: {
    node: "mention",
    read: ({ attrs }) => {
      const user_id = parseId("UserId", textIn(attrs, "userId"));
      const id = parseText("BlockId", textIn(attrs, "id"));
      return user_id === null ? null : { type: "mention", id, user_id };
    },
  },
  page_link: {
    node: "pageLink",
    read: ({ attrs }) => {
      const page_id = parseId("PageId", textIn(attrs, "pageId"));
      return page_id === null ? null : { type: "page_link", page_id };
    },
  },
};

const pieceReaders = new Map<string, (node: Node) => Inline | null>(
  Object.values(pieces).map(({ node, read }) => [node, read]),
);

const sameMarks = (a: Text, b: Text): boolean =>
  a.marks.length === b.marks.length &&
  a.marks.every((mark, at) => JSON.stringify(mark) === JSON.stringify(b.marks[at]));

/** Neighbours that read alike are one piece: a link that was refused leaves two of them. */
function joined(line: readonly Inline[]): Inline[] {
  const out: Inline[] = [];
  for (const piece of line) {
    const last = out.at(-1);
    if (piece.type === "text" && last?.type === "text" && sameMarks(last, piece)) {
      out[out.length - 1] = { ...last, text: last.text + piece.text };
    } else {
      out.push(piece);
    }
  }
  return out;
}

/** What the server reads in a text block of the editor: its line, in the one form that it has there. */
export function lineOf(block: Node): Inline[] {
  const line: Inline[] = [];
  block.forEach((node) => {
    const piece = pieceReaders.get(node.type.name)?.(node) ?? null;
    if (piece !== null) line.push(piece);
  });
  return joined(line);
}

/** How many letters a line has, as the server counts them for the limit of a comment. */
export const lettersIn = (line: readonly Inline[]): number =>
  line.reduce((sum, piece) => sum + (piece.type === "text" ? Array.from(piece.text).length : 0), 0);

/** Whether a line shows anything: a mention, a link to a page, or a letter that is no space. */
export const saysSomething = (line: readonly Inline[]): boolean =>
  line.some((piece) =>
    piece.type === "text"
      ? /\S/u.test(piece.text)
      : piece.type === "mention" || piece.type === "page_link",
  );
