import { Extension } from "@tiptap/core";
import {
  type Command,
  type EditorState,
  Plugin,
  PluginKey,
  Selection,
  TextSelection,
} from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { idOf, readBlocks } from "../../flat/model";
import { readOutline } from "../../flat/outline";
import { closedToggles } from "../../flat/outlinePlugin";
import { deleteBlocks, duplicateBlocks } from "../../flat/moving";
import { causedByYjs } from "../../schema/origin";
import { runAsStep } from "../steps";
import { BlockSelection, blockSelection } from "./blockSelection";

const chosen = ({ selection }: EditorState): BlockSelection | null =>
  selection instanceof BlockSelection ? selection : null;

/** Escape in the text: the block with the caret, or the blocks the marked text reaches into. */
export const selectBlocks: Command = (state, dispatch) => {
  const { doc, selection } = state;
  if (selection instanceof BlockSelection || doc.childCount === 0) return false;
  const first = selection.$from.index(0);
  const last = Math.min(
    doc.resolve(Math.max(selection.from, selection.to - 1)).index(0),
    doc.childCount - 1,
  );
  dispatch?.(state.tr.setSelection(blockSelection(doc, first, last)).scrollIntoView());
  return true;
};

/** Back to writing: the caret goes to the end of the block that was chosen last. */
export const leaveBlocks: Command = (state, dispatch) => {
  const selection = chosen(state);
  if (!selection) return false;
  const block = readBlocks(state.doc)[selection.headIndex];
  if (!block) return false;
  const caret = Selection.near(state.doc.resolve(block.end - 1), -1);
  dispatch?.(state.tr.setSelection(caret).scrollIntoView());
  return true;
};

/** The index of the next block in that direction that is shown. A closed toggle hides its own. */
function neighbour(state: EditorState, from: number, by: 1 | -1): number | null {
  const outline = readOutline(state.doc, closedToggles(state));
  for (let index = from + by; index >= 0 && index < outline.length; index += by) {
    if (outline[index]?.hiddenBy === null) return index;
  }
  return null;
}

/** Arrow keys choose the block above or below; with Shift, the choice reaches up to it. */
function step(by: 1 | -1, extend: boolean): Command {
  return (state, dispatch) => {
    const selection = chosen(state);
    if (!selection) return false;
    const next = neighbour(state, selection.headIndex, by);
    if (next === null) return true;
    const anchor = extend ? selection.anchorIndex : next;
    dispatch?.(state.tr.setSelection(blockSelection(state.doc, anchor, next)).scrollIntoView());
    return true;
  };
}

const selectAll: Command = (state, dispatch) => {
  if (!chosen(state)) return false;
  dispatch?.(state.tr.setSelection(blockSelection(state.doc, 0, state.doc.childCount - 1)));
  return true;
};

/** Only while blocks are chosen: in the text, the key means what it always means. */
const whileChosen =
  (command: Command): Command =>
  (state, dispatch, view) =>
    chosen(state) !== null && command(state, dispatch, view);

const KEYS: Record<string, Command> = {
  Escape: (state, dispatch) => leaveBlocks(state, dispatch) || selectBlocks(state, dispatch),
  Enter: leaveBlocks,
  ArrowUp: step(-1, false),
  ArrowDown: step(1, false),
  "Shift-ArrowUp": step(-1, true),
  "Shift-ArrowDown": step(1, true),
  "Mod-a": selectAll,
};

/** What changes the page. Each is a step of its own for undo, however fast it follows the last key. */
const CHANGES: Record<string, Command> = {
  Backspace: whileChosen(deleteBlocks),
  Delete: whileChosen(deleteBlocks),
  "Mod-d": duplicateBlocks,
};

const key = new PluginKey<DecorationSet>("blockSelecting");

function marks(state: EditorState): DecorationSet {
  const selection = chosen(state);
  if (!selection) return DecorationSet.empty;
  const decorations: Decoration[] = [];
  state.doc.nodesBetween(selection.from, selection.to, (node, pos) => {
    decorations.push(Decoration.node(pos, pos + node.nodeSize, { class: "is-selected" }));
    return false;
  });
  return DecorationSet.create(state.doc, decorations);
}

/**
 * What others write arrives with a selection of text between the same two places. The blocks that
 * were chosen are known by their ids, and are chosen again.
 */
function chosenAgain(before: EditorState, after: EditorState): Selection | null {
  const was = chosen(before);
  if (!was || chosen(after)) return null;
  const idAt = (index: number) => {
    const node = before.doc.maybeChild(index);
    return node ? idOf(node) : null;
  };
  const blocks = readBlocks(after.doc);
  const indexOf = (id: string | null) =>
    blocks.findIndex(({ node }) => id !== null && idOf(node) === id);
  const [anchor, head] = [indexOf(idAt(was.anchorIndex)), indexOf(idAt(was.headIndex))];
  return anchor === -1 || head === -1 ? null : blockSelection(after.doc, anchor, head);
}

/**
 * Blocks chosen as a whole, by the keyboard: Escape chooses the block with the caret, the arrows go
 * on from there, Shift reaches further, and Delete, duplicate and move work on what is chosen.
 */
export const BlockSelecting = Extension.create({
  name: "blockSelecting",
  priority: 960,
  addKeyboardShortcuts() {
    const { editor } = this;
    const plainly = (command: Command) => () =>
      command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);
    const asStep = (command: Command) => () => runAsStep(editor, command);
    return {
      ...Object.fromEntries(
        Object.entries(KEYS).map(([name, command]) => [name, plainly(command)]),
      ),
      ...Object.fromEntries(
        Object.entries(CHANGES).map(([name, command]) => [name, asStep(command)]),
      ),
    };
  },
  addProseMirrorPlugins: () => [
    new Plugin<DecorationSet>({
      key,
      state: {
        init: (_, state) => marks(state),
        apply: (tr, value, _before, state) =>
          tr.docChanged || tr.selectionSet ? marks(state) : value,
      },
      appendTransaction: (transactions, before, after) => {
        if (!causedByYjs(transactions)) return null;
        const again = chosenAgain(before, after);
        return again && after.tr.setSelection(again);
      },
      props: {
        decorations: (state) => key.getState(state),
        // A key that is a letter would otherwise write over everything that is chosen.
        handleTextInput: (view) => chosen(view.state) !== null,
        handleKeyDown: (view, event) => {
          const isLetter = event.key.length === 1 && !event.ctrlKey && !event.metaKey;
          return chosen(view.state) !== null && isLetter;
        },
      },
    }),
  ],
});

export const isChoosingBlocks = (state: EditorState): boolean => chosen(state) !== null;

/** The caret at the start of the text of the block at `index`, if it has text. */
export function caretInto(state: EditorState, index: number): Selection | null {
  const block = readBlocks(state.doc)[index];
  return block?.node.isTextblock ? TextSelection.create(state.doc, block.pos + 1) : null;
}
