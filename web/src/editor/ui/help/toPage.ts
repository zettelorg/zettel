import { Fragment, type Mark, type Node, type Schema } from "@tiptap/pm/model";

import type {
  Block,
  BlockContent,
  HeadingLevel,
  Inline,
  Mark as WireMark,
  TableRow,
} from "@/api/types";

import { AS_HTML, WRAP } from "../../schema/codeBlock";

/** Blocks of the server as those of a page. A block without an id gets one when it is on the page. */

const LEVELS: Record<HeadingLevel, number> = { one: 1, two: 2, three: 3 };

function markOf(schema: Schema, mark: WireMark): Mark[] {
  switch (mark.type) {
    case "link":
      return [schema.mark("link", { href: mark.href })];
    case "color":
      return [schema.mark("color", { text: mark.text, background: mark.background })];
    // A suggestion has none: a comment stands on words that are on the page.
    case "comment":
      return [];
    case "bold":
    case "italic":
    case "underline":
    case "strike":
    case "code":
    case "math":
      return [schema.mark(mark.type)];
  }
}

function inlineOf(schema: Schema, piece: Inline): Node[] {
  switch (piece.type) {
    case "text":
      return piece.text === ""
        ? []
        : [
            schema.text(
              piece.text,
              piece.marks.flatMap((mark) => markOf(schema, mark)),
            ),
          ];
    case "line_break":
      return [schema.node("hardBreak")];
    case "mention":
      return [schema.node("mention", { id: piece.id, userId: piece.user_id })];
    case "page_link":
      return [schema.node("pageLink", { pageId: piece.page_id })];
  }
}

export const lineTo = (schema: Schema, line: readonly Inline[]): Fragment =>
  Fragment.fromArray(line.flatMap((piece) => inlineOf(schema, piece)));

const rowOf = (schema: Schema, { cells }: TableRow): Node =>
  schema.node(
    "tableRow",
    null,
    cells.map(({ kind, columns, rows, text }) =>
      schema.node(
        kind === "header" ? "tableHeader" : "tableCell",
        { colspan: columns, rowspan: rows },
        lineTo(schema, text),
      ),
    ),
  );

const plain = (schema: Schema, text: string): Node[] => (text === "" ? [] : [schema.text(text)]);

type Values = Record<string, unknown>;

type Leaf = Extract<
  BlockContent,
  {
    type:
      | "code"
      | "html"
      | "divider"
      | "contents"
      | "image"
      | "file"
      | "page_link"
      | "database"
      | "table"
      | "unsupported";
  }
>;
type Line = Exclude<BlockContent, Leaf>;

/** What the attributes of a line of text say of its kind. */
function kindOf(content: Line): Values {
  switch (content.type) {
    case "paragraph":
    case "bulleted":
    case "toggle":
    case "quote":
    case "link_preview":
    case "embed":
      return { kind: content.type };
    case "heading":
      return { kind: "heading", level: LEVELS[content.level] };
    case "numbered":
      return { kind: "numbered", start: content.start };
    case "todo":
      return { kind: "todo", checked: content.state === "done" ? true : null };
    case "callout":
      return { kind: "callout", icon: content.icon, color: content.color };
  }
}

/** `null` for a block of which nothing can be on a page. */
function leafOf(schema: Schema, content: Leaf, shared: Values): Node | null {
  switch (content.type) {
    case "code": {
      const longLines = content.long_lines === "wrap" ? WRAP : null;
      const values = { ...shared, language: content.language, longLines };
      return schema.node("codeBlock", values, plain(schema, content.text));
    }
    case "html": {
      const values = { ...shared, language: AS_HTML, view: AS_HTML, height: content.height };
      return schema.node("codeBlock", values, plain(schema, content.text));
    }
    case "divider":
    case "contents":
      return schema.node(content.type, shared);
    case "image":
      return schema.node("image", { ...shared, fileId: content.file_id, alt: content.alt });
    case "file":
      return schema.node("file", { ...shared, fileId: content.file_id, name: content.name });
    case "page_link":
      return schema.node("pageBlock", { ...shared, pageId: content.page_id });
    case "database":
      return schema.node("databaseBlock", {
        ...shared,
        pageId: content.page_id,
        viewId: content.view_id,
      });
    case "table": {
      const rows = content.rows.map((row) => rowOf(schema, row));
      return schema.node("table", shared, rows);
    }
    case "unsupported":
      return null;
  }
}

function nodeOf(schema: Schema, content: BlockContent, shared: Values): Node | null {
  if (
    content.type === "code" ||
    content.type === "html" ||
    content.type === "divider" ||
    content.type === "contents" ||
    content.type === "image" ||
    content.type === "file" ||
    content.type === "page_link" ||
    content.type === "database" ||
    content.type === "table" ||
    content.type === "unsupported"
  )
    return leafOf(schema, content, shared);
  return schema.node("textBlock", { ...shared, ...kindOf(content) }, lineTo(schema, content.text));
}

export const nodesOf = (schema: Schema, blocks: readonly Block[]): Node[] =>
  blocks.flatMap(({ id, indent, content }) => nodeOf(schema, content, { id, indent }) ?? []);
