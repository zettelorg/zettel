import { type Editor, Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import type { BlockId } from "@/api/types";

import { idOf } from "../../../flat/model";

/**
 * Whose frame of another site each page shows now, for what has to know of it before the code of the players is there.
 * `Players` says it here whenever that changes, and nothing else does.
 */
const playing = new WeakMap<Editor, BlockId>();

export function setPlaying(editor: Editor, block: BlockId | null): void {
  if (block === null) playing.delete(editor);
  else playing.set(editor, block);
}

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

interface Moves {
  decorations: DecorationSet;
  /** How many changes have moved something across a player. */
  count: number;
}

const key = new PluginKey<Moves>("playing");

/**
 * Keeps a player that is shown playing while another block is moved across it. A frame that leaves the document starts over,
 * wherever it is put again. To make one order of two blocks out of the other, ProseMirror keeps the one that it
 * comes to first and takes the other out: for a block that goes up across a player, that was the player.
 *
 * So each block that did that is decorated with a number that it did not have before. It is not the one that
 * ProseMirror has an element for, by that, so it is drawn anew in front of the player, whose element stays where it is
 * (`TextBlockView.update` never makes another block of it). The number says nothing to anybody else.
 */
export const KeepPlaying = Extension.create({
  name: "keepPlaying",
  addProseMirrorPlugins() {
    const { editor } = this;
    return [
      new Plugin<Moves>({
        key,
        state: {
          init: () => ({ decorations: DecorationSet.empty, count: 0 }),
          apply: (tr, was) => {
            if (!tr.docChanged) return was;
            const player = playing.get(editor);
            const moved = player === undefined ? [] : movedAcross(tr, player);
            const mapped = was.decorations.map(tr.mapping, tr.doc);
            if (moved.length === 0) return { ...was, decorations: mapped };
            const count = was.count + 1;
            const old = moved.flatMap(({ node, pos }) => mapped.find(pos, pos + node.nodeSize));
            const now = moved.map(({ node, pos }) =>
              Decoration.node(pos, pos + node.nodeSize, { "data-moved": String(count) }),
            );
            return { count, decorations: mapped.remove(old).add(tr.doc, now) };
          },
        },
        props: { decorations: (state) => key.getState(state)?.decorations },
      }),
    ];
  },
});
