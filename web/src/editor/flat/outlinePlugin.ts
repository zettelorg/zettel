import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import {
  type Command,
  type EditorState,
  Plugin,
  PluginKey,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { indentStyle } from "../schema/attributes";
import { idOf, indexAt, readBlocks, storedIndent, subtreeEnd } from "./model";
import { isToggle, type OutlineItem, readOutline } from "./outline";

interface OutlineState {
  /** Ids of the toggles this person closed. Never stored in the document. */
  closed: ReadonlySet<string>;
  decorations: DecorationSet;
  /** What each block is decorated with. */
  looks: readonly (Look | null)[];
  hiddenBy: readonly (string | null)[];
}

type Look = Record<string, string>;

const outlineKey = new PluginKey<OutlineState>("outline");

/**
 * Only what a block does not draw itself, or nothing: ProseMirror looks up decorations block by
 * block and scans them all each time.
 */
function lookOf({ block, number, isClosed, hiddenBy }: OutlineItem): Look | null {
  const look: Look = {
    ...(block.indent !== storedIndent(block.node) && { style: indentStyle(block.indent) }),
    ...(number !== null && { "data-number": String(number) }),
    ...(isClosed && { "data-closed": "" }),
    ...(hiddenBy !== null && { hidden: "" }),
  };
  return Object.keys(look).length === 0 ? null : look;
}

function build(doc: Node, closed: ReadonlySet<string>): OutlineState {
  const outline = readOutline(doc, closed);
  const looks = outline.map(lookOf);
  const decorations = outline.flatMap(({ block }, index) => {
    const look = looks[index];
    return look ? [Decoration.node(block.pos, block.end, look)] : [];
  });
  return {
    closed,
    decorations: DecorationSet.create(doc, decorations),
    looks,
    hiddenBy: outline.map((item) => item.hiddenBy),
  };
}

/**
 * Local typing changes the inside of a block, and mapping keeps its decoration. A change from Yjs
 * replaces the whole block, which drops it, so it is put back.
 */
function follow(value: OutlineState, tr: Transaction): OutlineState {
  let decorations = value.decorations.map(tr.mapping, tr.doc);
  tr.doc.forEach((node, pos, index) => {
    const look = value.looks[index];
    if (!look || node === tr.before.child(index)) return;
    if (decorations.find(pos, pos + 1).length > 0) return;
    decorations = decorations.add(tr.doc, [Decoration.node(pos, pos + node.nodeSize, look)]);
  });
  return { ...value, decorations };
}

/** Typing replaces one block with an equal-looking one, which cannot change the outline. */
export const sameOutline = (before: Node, after: Node): boolean =>
  before.childCount === after.childCount &&
  after.children.every((next, index) => {
    const old = before.child(index);
    return old === next || old.hasMarkup(next.type, next.attrs, next.marks);
  });

/** The caret never sits in a hidden block: the toggles above it open. */
function reveal(value: OutlineState, { doc, selection }: Transaction): OutlineState {
  let shown = value;
  for (;;) {
    const id = shown.hiddenBy[indexAt(doc, selection.head)] ?? null;
    if (id === null) return shown;
    shown = build(doc, new Set([...shown.closed].filter((other) => other !== id)));
  }
}

function flip(closed: ReadonlySet<string>, id: string): ReadonlySet<string> {
  const flipped = new Set(closed);
  if (!flipped.delete(id)) flipped.add(id);
  return flipped;
}

function apply(tr: Transaction, value: OutlineState): OutlineState {
  const flipped: unknown = tr.getMeta(outlineKey);
  if (typeof flipped === "string") return reveal(build(tr.doc, flip(value.closed, flipped)), tr);
  if (!tr.docChanged) return tr.selectionSet ? reveal(value, tr) : value;
  const isSame = sameOutline(tr.before, tr.doc);
  return reveal(isSame ? follow(value, tr) : build(tr.doc, value.closed), tr);
}

export const closedToggles = (state: EditorState): ReadonlySet<string> =>
  outlineKey.getState(state)?.closed ?? new Set();

/** Opens or closes the toggle at `index`, for this person only: nothing is written. */
export function flipToggle(index: number): Command {
  return (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const toggle = blocks[index];
    const id = toggle && isToggle(toggle.node) ? idOf(toggle.node) : null;
    if (!toggle || id === null) return false;
    const { tr, selection } = state;
    const below = blocks[subtreeEnd(blocks, index) - 1]?.end ?? toggle.end;
    // A caret in what is about to be hidden would open it again. Closed, it cannot be there.
    if (selection.head > toggle.end && selection.head < below) {
      tr.setSelection(TextSelection.create(tr.doc, toggle.end - 1));
    }
    dispatch?.(tr.setMeta(outlineKey, id));
    return true;
  };
}

/** Opens or closes the toggle with the caret. */
export const flipToggleHere: Command = (state, dispatch) =>
  flipToggle(indexAt(state.doc, state.selection.from))(state, dispatch);

export const Outline = Extension.create({
  name: "outline",
  addProseMirrorPlugins: () => [
    new Plugin<OutlineState>({
      key: outlineKey,
      state: { init: (_, { doc }) => build(doc, new Set()), apply },
      props: { decorations: (state) => outlineKey.getState(state)?.decorations },
    }),
  ],
});
