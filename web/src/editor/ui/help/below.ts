import { Fragment, type Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";

import { type FlatBlock, isTextBlock, readBlocks } from "../../flat/model";
import { MAX_INDENT } from "../../schema/attributes";
import { asCopy } from "../../schema/copy";
import { displayKind, type TextKind } from "../../schema/kinds";
import { belowFamily } from "../steps";

/** Puts something new on the page, beside what is there. */

/** Puts copies of `nodes` below the last block of the range, and of what is under that. */
export function insertBelow(
  state: EditorState,
  pos: number,
  nodes: readonly Node[],
): Transaction | null {
  if (nodes.length === 0) return null;
  const blocks = readBlocks(state.doc);
  const block = blocks.find(({ end }) => end >= pos) ?? blocks.at(-1);
  const at = block ? belowFamily(blocks, block) : state.doc.content.size;
  const indent = block?.indent ?? 0;
  return state.tr.insert(at, asCopy(Fragment.fromArray(nodes.map((node) => under(node, indent)))));
}

const under = (node: Node, indent: number): Node =>
  node.type.create(
    {
      ...node.attrs,
      id: null,
      indent: Math.min(Number(node.attrs["indent"]) + indent, MAX_INDENT),
    },
    node.content,
    node.marks,
  );

/** Words that go on behind others: with a space between them, unless one of the two has it or begins with a sign. */
function goingOn(before: Node, said: Fragment): Fragment {
  const [last, first] = [before.lastChild?.text, said.firstChild?.text ?? ""];
  const isApart =
    before.childCount === 0 || /\s$/u.test(last ?? "") || /^[\s.,;:!?…)\]]/u.test(first);
  return isApart ? said : Fragment.from(before.type.schema.text(" ")).append(said);
}

/** Kinds of a line that ends with it. What goes on after a heading is the text below it, and a link is a link alone. */
const ENDS: readonly TextKind[] = ["heading", "toggle", "link_preview", "embed"];

const kindOf = (node: Node): TextKind => displayKind(node.attrs["kind"]);

const goesOnInLine = ({ node }: FlatBlock): boolean =>
  isTextBlock(node) && !ENDS.includes(kindOf(node));

/**
 * Goes on behind the text of a block: a first paragraph goes on in its line, and the others stand below it. An empty line
 * is where it begins.
 */
export function goOn(state: EditorState, pos: number, nodes: readonly Node[]): Transaction | null {
  const block = readBlocks(state.doc).find((one) => one.pos === pos);
  const [first, ...rest] = nodes;
  if (!block || first === undefined) return null;
  const { node, end, indent } = block;
  if (!goesOnInLine(block)) return insertBelow(state, end, nodes);
  if (!isTextBlock(first) || kindOf(first) !== "paragraph") {
    if (node.content.size > 0) return insertBelow(state, end, nodes);
    const own = asCopy(Fragment.fromArray(nodes.map((one) => under(one, indent))));
    return state.tr.replaceWith(pos, end, own);
  }
  // What stands below comes first: it moves nothing that is above it.
  const tr = insertBelow(state, end, rest) ?? state.tr;
  return tr.insert(end - 1, asCopy(goingOn(node, first.content)));
}
