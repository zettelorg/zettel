import { Extension } from "@tiptap/core";
import { type EditorState, Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

interface CaretBlock {
  /** Where the block with the caret begins, or -1. */
  pos: number;
  decorations: DecorationSet;
}

const key = new PluginKey<CaretBlock>("caretBlock");

const caretPos = ({ selection: { $head, empty } }: EditorState): number =>
  empty && $head.depth > 0 ? $head.before(1) : -1;

function find(state: EditorState): CaretBlock {
  const pos = caretPos(state);
  if (pos === -1) return { pos, decorations: DecorationSet.empty };
  const mark = Decoration.node(pos, state.selection.$head.after(1), { class: "has-caret" });
  return { pos, decorations: DecorationSet.create(state.doc, [mark]) };
}

const moved = (value: CaretBlock, state: EditorState): CaretBlock =>
  caretPos(state) === value.pos ? value : find(state);

/**
 * Marks the one block with the caret, for what only that block shows: the hint in an empty
 * paragraph. One decoration, whatever the length of the page.
 */
export const CaretBlockMark = Extension.create({
  name: "caretBlock",
  addProseMirrorPlugins: () => [
    new Plugin<CaretBlock>({
      key,
      state: {
        init: (_, state) => find(state),
        apply: (tr, value, _before, state) => {
          if (!tr.docChanged) return tr.selectionSet ? moved(value, state) : value;
          // Typing in the block keeps its mark; a block that was replaced has lost it.
          const decorations = value.decorations.map(tr.mapping, tr.doc);
          const pos = caretPos(state);
          const kept = pos !== -1 && decorations.find(pos, pos + 1).length > 0;
          return kept ? { pos, decorations } : find(state);
        },
      },
      props: { decorations: (state) => key.getState(state)?.decorations },
    }),
  ],
});
