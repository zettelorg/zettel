import { type Editor, Extension } from "@tiptap/core";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { DecorationSet } from "@tiptap/pm/view";

interface Moves {
  decorations: DecorationSet;
  /** How many changes have moved something across a player. */
  count: number;
}

export type Crossing = (tr: Transaction, was: Moves) => Moves;

/** What each page does with a change while it shows a player. The code of the players brings it (`across.ts`). */
const crossing = new WeakMap<Editor, Crossing>();

/** `Players` says it here whenever a player is shown, or none is any more, and nothing else does. */
export function setPlaying(editor: Editor, moves: Crossing | null): void {
  if (moves === null) crossing.delete(editor);
  else crossing.set(editor, moves);
}

/** What was moved before, where it is now. */
export const followed: Crossing = (tr, was) => ({
  ...was,
  decorations: was.decorations.map(tr.mapping, tr.doc),
});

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
          apply: (tr, was) => (tr.docChanged ? (crossing.get(editor) ?? followed)(tr, was) : was),
        },
        props: { decorations: (state) => key.getState(state)?.decorations },
      }),
    ];
  },
});
