import { Fragment, type Node, type NodeType, type Schema } from "@tiptap/pm/model";

import { inlineNodeAsText } from "./inline";

function asPlainText(content: Fragment): string {
  const parts: string[] = [];
  content.forEach((node) => {
    parts.push(node.text ?? inlineNodeAsText(node.type.name, node.attrs));
  });
  return parts.join("");
}

/** Every part on a line of its own. */
const joinLines = (schema: Schema, lines: readonly Fragment[]): Fragment =>
  lines.reduce(
    (all, line, at) => (at === 0 ? line : all.addToEnd(schema.node("hardBreak")).append(line)),
    Fragment.empty,
  );

/** Text as it may stand among marks and links: code has line feeds, all else has line breaks. */
function withBreaks({ type, content, textContent }: Node): Fragment {
  if (!type.spec.code) return content;
  const { schema } = type;
  const lines = textContent.split("\n");
  return joinLines(
    schema,
    lines.map((line) => (line === "" ? Fragment.empty : Fragment.from(schema.text(line)))),
  );
}

/** The inline content of `node` as a block of another type may hold it. Code is plain text. */
export function contentFor(type: NodeType, node: Node): Fragment {
  if (!type.spec.code) return withBreaks(node);
  const text = asPlainText(node.content);
  return text === "" ? Fragment.empty : Fragment.from(type.schema.text(text));
}

/** The cells of a row on one line, with a space between them. */
function rowAsLine(row: Node): Fragment {
  const space = Fragment.from(row.type.schema.text(" "));
  return row.children.reduce(
    (line, { content }, at) => (at === 0 ? content : line.append(space).append(content)),
    Fragment.empty,
  );
}

function linesOf(block: Node): Fragment[] {
  if (block.isTextblock) return [withBreaks(block)];
  return block.type.name === "table" ? block.children.map(rowAsLine) : [];
}

/** Blocks as a table cell can hold them, which has inline content only: one line after another. */
export const blocksAsLines = (schema: Schema, blocks: readonly Node[]): Fragment =>
  joinLines(schema, blocks.flatMap(linesOf));
