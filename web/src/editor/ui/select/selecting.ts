import "./select.css";

import { Extension } from "@tiptap/core";
import type { Slice } from "@tiptap/pm/model";
import {
  type Command,
  type EditorState,
  NodeSelection,
  Plugin,
  PluginKey,
  Selection,
} from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";

import { type FlatBlock, readBlocks } from "../../flat/model";
import { readOutline } from "../../flat/outline";
import { closedToggles } from "../../flat/outlinePlugin";
import { duplicateBlocks } from "../../flat/moving";
import { runAsStep } from "../steps";
import { BlockSelection, blockSelection, holdsBlocks } from "./blockSelection";
import { cutChosen, deleteChosen } from "./deleting";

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

const lastChosen = (state: EditorState) => {
  const selection = chosen(state);
  return selection ? (readBlocks(state.doc)[selection.headIndex] ?? null) : null;
};

/**
 * Back to writing: the caret goes to the end of the block that was chosen last. A block without
 * text, such as a picture, has no place for a caret and is selected as the arrow keys select it.
 */
function leaving(state: EditorState): Selection | null {
  const block = lastChosen(state);
  if (!block) return null;
  if (block.node.isLeaf) return NodeSelection.create(state.doc, block.pos);
  return Selection.near(state.doc.resolve(block.end - 1), -1);
}

export const leaveBlocks: Command = (state, dispatch) => {
  const next = leaving(state);
  if (!next) return false;
  dispatch?.(state.tr.setSelection(next).scrollIntoView());
  return true;
};

/**
 * Enter leaves the blocks. From a block without text the key goes on to whoever knows what Enter
 * means on it, as if the arrow keys had led there: a picture takes the keyboard, a page opens.
 */
function enter(view: EditorView, event: KeyboardEvent): boolean {
  const next = leaving(view.state);
  if (!next) return false;
  view.dispatch(view.state.tr.setSelection(next).scrollIntoView());
  if (next instanceof NodeSelection) {
    view.someProp("handleKeyDown", (handle) => handle(view, event));
  }
  return true;
}

/**
 * The block that whole blocks are held by: the one chosen last, or the one that is selected by
 * itself. `null` while the selection is in text.
 */
function lastHeld(state: EditorState): FlatBlock | null {
  if (!holdsBlocks(state)) return null;
  const { selection } = state;
  const index =
    selection instanceof BlockSelection ? selection.headIndex : selection.$from.index(0);
  return readBlocks(state.doc)[index] ?? null;
}

/**
 * Text that cannot be stopped is written over whatever is selected. So the blocks are left before
 * it arrives: the caret goes to the end of the text of the block held last, or to the nearest text
 * when that block has none. Tells whether the selection is in text now.
 */
function leaveToWrite(view: EditorView): boolean {
  const block = lastHeld(view.state);
  if (!block) return true;
  const $end = view.state.doc.resolve(block.node.isLeaf ? block.end : block.end - 1);
  const caret = Selection.findFrom($end, -1, true) ?? Selection.findFrom($end, 1, true);
  if (caret) view.dispatch(view.state.tr.setSelection(caret));
  return caret !== null;
}

/** Blocks that are pasted or dropped over chosen blocks replace them, as they replace marked text. */
const REPLACES = new Set(["insertFromPaste", "insertFromDrop"]);

/**
 * Text that arrives without a key: a word of an input method, a dictated or a corrected one. What
 * can be stopped is stopped, as a typed letter is. Tells whether it was.
 */
function refuseInput(view: EditorView, event: InputEvent): boolean {
  const { inputType } = event;
  const isText = inputType.startsWith("insert") && !REPLACES.has(inputType);
  if (!holdsBlocks(view.state) || !isText) return false;
  if (!event.cancelable || inputType.includes("Composition")) {
    leaveToWrite(view);
    return false;
  }
  event.preventDefault();
  return true;
}

/**
 * Text that is pasted is written where Enter would put the caret, as if it were typed there. Only
 * whole blocks take the place of whole blocks. Tells whether the paste is refused: on a page
 * without any text there is nowhere to write it.
 */
function refusePaste(view: EditorView, pasted: Slice): boolean {
  const isText = pasted.openStart > 0;
  return holdsBlocks(view.state) && isText && !leaveToWrite(view);
}

const isPlain = (event: KeyboardEvent): boolean =>
  !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;

/**
 * A key while whole blocks are held. Enter leaves chosen blocks, and a letter writes over nothing.
 * Tells whether the key ends here.
 */
function heldKey(view: EditorView, event: KeyboardEvent): boolean {
  if (!holdsBlocks(view.state)) return false;
  if (event.key === "Enter") return isPlain(event) && enter(view, event);
  return event.key.length === 1 && !event.ctrlKey && !event.metaKey;
}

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

const KEYS: Record<string, Command> = {
  Escape: (state, dispatch) => leaveBlocks(state, dispatch) || selectBlocks(state, dispatch),
  ArrowUp: step(-1, false),
  ArrowDown: step(1, false),
  "Shift-ArrowUp": step(-1, true),
  "Shift-ArrowDown": step(1, true),
  "Mod-a": selectAll,
};

/** The keys that delete what is selected, with whatever is held down beside them. */
const DELETING = ["Backspace", "Delete", "Mod-Backspace", "Mod-Delete", "Shift-Backspace"];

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
 * Enter with a key held beside it means something for whole blocks or nothing: it ticks a to-do and
 * opens a toggle, and it never breaks a line in their place. So it ends here, below the keys that
 * say what a block is and above those that write.
 */
const HeldBlocksStay = Extension.create({
  name: "heldBlocksStay",
  priority: 940,
  addProseMirrorPlugins: () => [
    new Plugin({
      props: {
        handleKeyDown: (view, event) =>
          event.key === "Enter" && !isPlain(event) && holdsBlocks(view.state),
      },
    }),
  ],
});

/**
 * Blocks chosen as a whole, by the keyboard: Escape chooses the block with the caret, the arrows go
 * on from there, Shift reaches further, and Delete, duplicate and move work on what is chosen.
 *
 * Whole blocks that are held, chosen here or selected one at a time like a picture, are never
 * written over: not by a letter, a word of an input method, pasted text or a line break. Text is
 * written in text, and what takes blocks away says so: Delete, a cut, blocks pasted in their place.
 */
export const BlockSelecting = Extension.create({
  name: "blockSelecting",
  priority: 960,
  addExtensions: () => [HeldBlocksStay],
  addKeyboardShortcuts() {
    const { editor } = this;
    const plainly = (command: Command) => () =>
      command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);
    // Only while whole blocks are held: in the text the key deletes a letter, which is typing and
    // no step of its own.
    const deleting = () => holdsBlocks(editor.state) && runAsStep(editor, "delete", deleteChosen);
    // What changes the page is a step of its own for undo, however fast it follows the last key.
    return {
      ...Object.fromEntries(
        Object.entries(KEYS).map(([name, command]) => [name, plainly(command)]),
      ),
      ...Object.fromEntries(DELETING.map((name) => [name, deleting])),
      "Mod-d": () => runAsStep(editor, "duplicate", duplicateBlocks),
    };
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    return [
      new Plugin<DecorationSet>({
        key,
        state: {
          init: (_, state) => marks(state),
          apply: (tr, value, _before, state) =>
            tr.docChanged || tr.selectionSet ? marks(state) : value,
        },
        props: {
          decorations: (state) => key.getState(state),
          handleTextInput: (view) => holdsBlocks(view.state),
          handleKeyDown: heldKey,
          handlePaste: (view, _event, pasted) => refusePaste(view, pasted),
          handleDOMEvents: {
            compositionstart: (view) => {
              leaveToWrite(view);
              return false;
            },
            beforeinput: refuseInput,
            cut: (_view, event) => cutChosen(editor, event),
          },
        },
      }),
    ];
  },
});
