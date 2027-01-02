import type { Node } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import { Decoration } from "@tiptap/pm/view";

import { idOf } from "../../../flat/model";
import { type Crossing, followed } from "./playing";

/** Moving more blocks than this across a player draws the player anew, as anything did before. */
const MOST_MOVED = 50;

interface Place {
  node: Node;
  pos: number;
}

/** The blocks that stood below the player and stand above it now. */
function movedAcross({ before, doc }: Transaction, player: string): Place[] {
  const from = before.children.findIndex((node) => idOf(node) === player);
  if (from < 0) return [];
  const below = new Set(before.children.slice(from + 1).map(idOf));
  const moved: Place[] = [];
  let pos = 0;
  for (const node of doc.children) {
    const id = idOf(node);
    if (id === player) return moved.length > MOST_MOVED ? [] : moved;
    if (id !== null && below.has(id)) moved.push({ node, pos });
    pos += node.nodeSize;
  }
  return [];
}

/** What `KeepPlaying` does with each change while this block shows a player. */
export const movesAcross =
  (player: string): Crossing =>
  (tr, was) => {
    const moves = followed(tr, was);
    const moved = movedAcross(tr, player);
    if (moved.length === 0) return moves;
    const count = was.count + 1;
    const old = moved.flatMap(({ node, pos }) => moves.decorations.find(pos, pos + node.nodeSize));
    const now = moved.map(({ node, pos }) =>
      Decoration.node(pos, pos + node.nodeSize, { "data-moved": String(count) }),
    );
    return { count, decorations: moves.decorations.remove(old).add(tr.doc, now) };
  };
