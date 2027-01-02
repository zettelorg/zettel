import type { Mark, Node } from "@tiptap/pm/model";

import { parseId } from "@/api/boundary";
import type { Block, BlockContent, Inline, Mark as WireMark, TableCell } from "@/api/types";

import { idOf } from "../../flat/model";
import { readIndent } from "../../schema/attributes";
import { AS_HTML, WRAP } from "../../schema/codeBlock";
import { parseHref } from "../../schema/href";
import { displayKind, displayLevel } from "../../schema/kinds";

/**
 * Blocks of the page as the server reads them. It is told what a model needs: the words, what they
 * are, and the marks that Markdown has. Colours and comments stay here, where the text is.
 */

/** A label that the server takes as one. Any other is left on the block. */
const LANGUAGE = /^[A-Za-z0-9+#.-]{1,40}$/u;

const SIMPLE = ["bold", "italic", "underline", "strike", "code", "math"] as const;

/** In the order in which the server has them. */
function marksOf(marks: readonly Mark[]): WireMark[] {
  const simple = SIMPLE.filter((name) => marks.some(({ type }) => type.name === name));
  const link = marks.find(({ type }) => type.name === "link");
  const href = parseHref(link?.attrs["href"]);
  return [
    ...simple.map((type): WireMark => ({ type })),
    ...(href === null ? [] : [{ type: "link", href } as const]),
  ];
}

const textOf = (value: unknown): string => (typeof value === "string" ? value : "");
const numberOf = (value: unknown): number | null => (typeof value === "number" ? value : null);

function inlineOf(node: Node): Inline[] {
  if (node.isText) return [{ type: "text", text: node.text ?? "", marks: marksOf(node.marks) }];
  switch (node.type.name) {
    case "hardBreak":
      return [{ type: "line_break" }];
    case "mention": {
      const user_id = parseId("UserId", textOf(node.attrs["userId"]));
      return user_id === null ? [] : [{ type: "mention", id: idOf(node), user_id }];
    }
    case "pageLink": {
      const page_id = parseId("PageId", textOf(node.attrs["pageId"]));
      return page_id === null ? [] : [{ type: "page_link", page_id }];
    }
    default:
      return [];
  }
}

/** What stands in a line. Two pieces of text that only a colour or a comment holds apart are one. */
export function lineOf(node: Node): Inline[] {
  const line: Inline[] = [];
  for (const piece of node.children.flatMap(inlineOf)) {
    const last = line.at(-1);
    const isSame =
      last?.type === "text" &&
      piece.type === "text" &&
      JSON.stringify(last.marks) === JSON.stringify(piece.marks);
    if (isSame) line[line.length - 1] = { ...last, text: last.text + piece.text };
    else line.push(piece);
  }
  return line;
}

function textContent(node: Node): BlockContent {
  const [text, { attrs }] = [lineOf(node), node];
  const kind = displayKind(attrs["kind"]);
  switch (kind) {
    case "heading":
      return {
        type: "heading",
        level: (["one", "two", "three"] as const)[displayLevel(attrs["level"]) - 1] ?? "three",
        text,
      };
    case "numbered":
      return { type: "numbered", start: numberOf(attrs["start"]), text };
    case "todo":
      return { type: "todo", state: attrs["checked"] === true ? "done" : "open", text };
    case "callout":
      // Its icon and its colour stay on the block, which is still the same one.
      return { type: "callout", icon: null, color: "grey", text };
    case "paragraph":
    case "bulleted":
    case "toggle":
    case "quote":
    case "link_preview":
    case "embed":
      return { type: kind, text };
  }
}

const cellOf = (node: Node): TableCell => ({
  kind: node.type.name === "tableHeader" ? "header" : "data",
  columns: numberOf(node.attrs["colspan"]) ?? 1,
  rows: numberOf(node.attrs["rowspan"]) ?? 1,
  text: lineOf(node),
});

function contentOf(node: Node): BlockContent | null {
  const { attrs } = node;
  switch (node.type.name) {
    case "textBlock":
      return textContent(node);
    case "codeBlock":
      return attrs["view"] === AS_HTML
        ? { type: "html", height: numberOf(attrs["height"]), text: node.textContent }
        : {
            type: "code",
            language: LANGUAGE.test(textOf(attrs["language"])) ? textOf(attrs["language"]) : null,
            long_lines: attrs["longLines"] === WRAP ? "wrap" : "scroll",
            text: node.textContent,
          };
    case "divider":
      return { type: "divider" };
    case "contents":
      return { type: "contents" };
    case "image":
      return {
        type: "image",
        file_id: parseId("FileId", textOf(attrs["fileId"])),
        alt: textOf(attrs["alt"]),
        width: null,
        align: "start",
      };
    case "file":
      return {
        type: "file",
        file_id: parseId("FileId", textOf(attrs["fileId"])),
        name: textOf(attrs["name"]),
      };
    case "pageBlock": {
      const page_id = parseId("PageId", textOf(attrs["pageId"]));
      return page_id === null ? null : { type: "page_link", page_id };
    }
    case "databaseBlock": {
      const page_id = parseId("PageId", textOf(attrs["pageId"]));
      const view_id = parseId("ViewId", textOf(attrs["viewId"]));
      return page_id === null ? null : { type: "database", page_id, view_id };
    }
    case "table":
      return {
        type: "table",
        rows: node.children.map((row) => ({ cells: row.children.map(cellOf) })),
      };
    default:
      return null;
  }
}

export function blockOf(node: Node): Block[] {
  const content = contentOf(node);
  return content === null
    ? []
    : [{ id: idOf(node), indent: readIndent(node.attrs["indent"]), content }];
}
