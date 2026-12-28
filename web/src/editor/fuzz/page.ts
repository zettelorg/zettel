import { getSchema, type JSONContent } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type Command, EditorState, TextSelection } from "@tiptap/pm/state";

import { idOf, readBlocks, storedIndent } from "../flat/model";
import { displayKind } from "../schema/kinds";
import { schemaExtensions } from "../schema/nodes";

export const schema = getSchema(schemaExtensions);

/** `">>todo:text"`: a level per `>`, a kind or a type of block if it is no paragraph, its text. */
function blockFrom(line: string, index: number): Node {
  const [, levels = "", name = "paragraph", text = ""] = /^(>*)(?:(\w+):)?(.*)$/.exec(line) ?? [];
  const attrs = { id: `b${index}`, indent: levels.length };
  const content = text === "" ? [] : [schema.text(text)];
  return name in schema.nodes
    ? schema.node(name, attrs, content)
    : schema.node("textBlock", { ...attrs, kind: name }, content);
}

/** A page without collaboration, with the caret in the first block. */
export const pageOf = (...lines: string[]): EditorState =>
  EditorState.create({ doc: schema.node("doc", null, lines.map(blockFrom)) });

export const shownPage = ({ doc }: EditorState): string[] =>
  readBlocks(doc).map(({ node, indent }) => {
    const kind = node.type.name === "textBlock" ? displayKind(node.attrs["kind"]) : node.type.name;
    return `${">".repeat(indent)}${kind === "paragraph" ? "" : `${kind}:`}${node.textContent}`;
  });

/** Selects from an offset in one block to an offset in the same or another one. */
export function selecting(
  state: EditorState,
  [fromBlock, from]: [number, number],
  [toBlock, to]: [number, number] = [fromBlock, from],
): EditorState {
  const blocks = readBlocks(state.doc);
  const at = (index: number, offset: number) => (blocks[index]?.pos ?? 0) + 1 + offset;
  const selection = TextSelection.create(state.doc, at(fromBlock, from), at(toBlock, to));
  return state.apply(state.tr.setSelection(selection));
}

/** The state after the command, or null when it does not apply. */
export function after(state: EditorState, command: Command): EditorState | null {
  let next = state;
  const applied = command(state, (tr) => {
    next = state.apply(tr);
  });
  if (command(state) !== applied) throw new Error("It says something else without a dispatch");
  return applied ? next : null;
}

/** The page after the command, or null when it does not apply. */
export function pageAfter(state: EditorState, command: Command): string[] | null {
  const next = after(state, command);
  return next && shownPage(next);
}

/** The text before the caret in its block, and the id of the block. */
export function caretOf({ selection }: EditorState): [string | null, number] {
  const { $head } = selection;
  return [idOf($head.parent), $head.parentOffset];
}

/** Whether every block is stored with the indent it is shown at. */
export const hasNoGaps = ({ doc }: EditorState): boolean =>
  readBlocks(doc).every(({ node, indent }) => storedIndent(node) === indent);

/** Somebody, and a comment thread. */
const SOMEBODY = "0190a1b2-0000-7000-8000-000000000001";
const THREAD = "0190a1b2-0000-7000-8000-0000000000a1";

/** Two blocks. The first has a comment on a bold word, and the mention `m1` at its end. */
export const notedBlocks: JSONContent[] = [
  {
    type: "textBlock",
    attrs: { id: "a", indent: 0 },
    content: [
      { type: "text", text: "buy " },
      {
        type: "text",
        text: "eggs",
        marks: [{ type: "bold" }, { type: "comment", attrs: { threadId: THREAD } }],
      },
      { type: "text", text: " with ", marks: [{ type: "comment", attrs: { threadId: THREAD } }] },
      { type: "mention", attrs: { id: "m1", userId: SOMEBODY } },
    ],
  },
  { type: "textBlock", attrs: { id: "b", indent: 0 }, content: [{ type: "text", text: "later" }] },
];

/** The first line of `notedBlocks`, as `piecesOf` says it. */
export const notedPieces = ["buy ", "eggs:bold+comment", " with :comment", "@m1"];

/** The pieces of a line: `"word:bold+comment"` for text, and `"@id"` for a mention. */
export const piecesOf = (line: Node | undefined): string[] =>
  (line?.children ?? []).map((node) => {
    if (!node.isText) return `@${String(node.attrs["id"])}`;
    const marks = node.marks.map((mark) => mark.type.name).toSorted();
    return [node.text ?? "", ...(marks.length > 0 ? [marks.join("+")] : [])].join(":");
  });
