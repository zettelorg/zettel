import { Fragment, type Node, type NodeType } from "@tiptap/pm/model";

import { inlineNodeAsText } from "../schema/inline";

function asPlainText(content: Fragment): string {
  const parts: string[] = [];
  content.forEach((node) => {
    parts.push(node.text ?? inlineNodeAsText(node.type.name, node.attrs));
  });
  return parts.join("");
}

function linesAsText(text: string, type: NodeType): Fragment {
  const { schema } = type;
  const lines = text.split("\n").map((line) => (line === "" ? [] : [schema.text(line)]));
  return Fragment.fromArray(
    lines.flatMap((line, index) => (index === 0 ? line : [schema.node("hardBreak"), ...line])),
  );
}

/**
 * The inline content of `node` as a block of another type may hold it. Code is plain text with line
 * feeds, where a text block has marks, links and line breaks.
 */
export function contentFor(type: NodeType, node: Node): Fragment {
  if (type === node.type) return node.content;
  const text = asPlainText(node.content);
  if (!type.spec.code) return linesAsText(text, type);
  return text === "" ? Fragment.empty : Fragment.from(type.schema.text(text));
}
