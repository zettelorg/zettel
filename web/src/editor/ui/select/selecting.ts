import "./select.css";

import { Extension } from "@tiptap/core";
import {
  type Command,
  type EditorState,
  NodeSelection,
  Plugin,
  PluginKey,
  Selection,
  TextSelection,
} from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";

import { readBlocks } from "../../flat/model";
import { readOutline } from "../../flat/outline";
import { closedToggles } from "../../flat/outlinePlugin";
import { deleteBlocks, duplicateBlocks } from "../../flat/moving";
import { runAsStep, type StepName } from "../steps";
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
 * An input method writes its word over whatever is selected, and cannot be stopped. So the blocks are
 * left before the word begins: the caret goes to the end of the text of the block chosen last, or
 * to the nearest text when that block has none.
 */
function leaveToWrite(view: EditorView): void {
  const block = lastChosen(view.state);
  if (!block) return;
  const $end = view.state.doc.resolve(block.node.isLeaf ? block.end : block.end - 1);
  const caret = Selection.findFrom($end, -1, true) ?? Selection.findFrom($end, 1, true);
  if (caret) view.dispatch(view.state.tr.setSelection(caret));
}

/** A paste or a drop over chosen blocks replaces them, as it replaces marked text. */
const REPLACES = new Set(["insertFromPaste", "insertFromDrop"]);

/**
 * Text that arrives without a key: a word of an input method, a dictated or a corrected one. What
 * can be stopped is stopped, as a typed letter is. Tells whether it was.
 */
function refuseInput(view: EditorView, event: InputEvent): boolean {
  const { inputType } = event;
  const isText = inputType.startsWith("insert") && !REPLACES.has(inputType);
  if (chosen(view.state) === null || !isText) return false;
  if (!event.cancelable || inputType.includes("Composition")) {
    leaveToWrite(view);
    return false;
  }
  event.preventDefault();
  return true;
}

const isPlain = (event: KeyboardEvent): boolean =>
  !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;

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
  ArrowUp: step(-1, false),
  ArrowDown: step(1, false),
  "Shift-ArrowUp": step(-1, true),
  "Shift-ArrowDown": step(1, true),
  "Mod-a": selectAll,
};

/** What changes the page. Each is a step of its own for undo, however fast it follows the last key. */
const CHANGES: Record<string, readonly [StepName, Command]> = {
  Backspace: ["delete", whileChosen(deleteBlocks)],
  Delete: ["delete", whileChosen(deleteBlocks)],
  "Mod-d": ["duplicate", duplicateBlocks],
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
    const asStep =
      ([step, command]: readonly [StepName, Command]) =>
      () =>
        runAsStep(editor, step, command);
    return {
      ...Object.fromEntries(
        Object.entries(KEYS).map(([name, command]) => [name, plainly(command)]),
      ),
      ...Object.fromEntries(
        Object.entries(CHANGES).map(([name, change]) => [name, asStep(change)]),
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
      props: {
        decorations: (state) => key.getState(state),
        // A key that is a letter would otherwise write over everything that is chosen.
        handleTextInput: (view) => chosen(view.state) !== null,
        handleKeyDown: (view, event) => {
          if (chosen(view.state) === null) return false;
          if (event.key === "Enter" && isPlain(event)) return enter(view, event);
          return event.key.length === 1 && !event.ctrlKey && !event.metaKey;
        },
        handleDOMEvents: {
          compositionstart: (view) => {
            leaveToWrite(view);
            return false;
          },
          beforeinput: refuseInput,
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
