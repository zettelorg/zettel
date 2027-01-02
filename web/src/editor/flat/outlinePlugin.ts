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
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";

import { indentStyle } from "../schema/attributes";
import { causedByYjs } from "../schema/origin";
import { idOf, indexAt, readBlocks, storedIndent } from "./model";
import { foldEnd, isFoldable, isToggle, type OutlineItem, readOutline } from "./outline";

interface OutlineState {
  /** Ids of the toggles and headings this person closed. Never stored in the document. */
  closed: ReadonlySet<string>;
  decorations: DecorationSet;
  /** What each block is decorated with. */
  looks: readonly (Look | null)[];
  hiddenBy: readonly (string | null)[];
}

type Look = Record<string, string>;

const outlineKey = new PluginKey<OutlineState>("outline");

/** A text that is hidden this way is found by the browser's own search, which asks for it to be shown. */
const HIDDEN = "onbeforematch" in globalThis ? "until-found" : "";

/**
 * Only what a block does not draw itself, or nothing: ProseMirror looks up decorations block by
 * block and scans them all each time.
 */
function lookOf({ block, number, isClosed, canFold, hiddenBy }: OutlineItem): Look | null {
  const look: Look = {
    ...(block.indent !== storedIndent(block.node) && { style: indentStyle(block.indent) }),
    ...(number !== null && { "data-number": String(number) }),
    ...(isClosed && { "data-closed": "" }),
    ...(canFold && { "data-folds": "" }),
    ...(hiddenBy !== null && { hidden: HIDDEN }),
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

/** The caret never sits in a hidden block: what is closed above it opens. */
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
  if (sameOutline(tr.before, tr.doc)) return reveal(follow(value, tr), tr);
  const closed = causedByYjs([tr]) ? value.closed : stillClosed(value.closed, tr);
  return reveal(build(tr.doc, closed), tr);
}

/** What a closed heading hides: how large it is, and the block right below it. */
function foldedBelow(doc: Node, closed: ReadonlySet<string>): Map<string, string> {
  const found = new Map<string, string>();
  if (closed.size === 0) return found;
  doc.forEach((node, _pos, index) => {
    const id = idOf(node);
    if (id === null || !closed.has(id) || isToggle(node)) return;
    const next = index + 1 < doc.childCount ? idOf(doc.child(index + 1)) : null;
    found.set(id, `${String(node.attrs["kind"])} ${String(node.attrs["level"])} ${next ?? ""}`);
  });
  return found;
}

/**
 * A heading has no blocks of its own, only what stands below it at the moment. So one that this person moves, copies to
 * or makes larger opens: closed, it would hide other blocks than before, and nobody would see where they went. A
 * toggle takes its blocks along.
 */
function stillClosed(closed: ReadonlySet<string>, { before, doc }: Transaction) {
  const [was, is] = [foldedBelow(before, closed), foldedBelow(doc, closed)];
  const isOther = (id: string) => is.has(id) && is.get(id) !== was.get(id);
  const still = [...closed].filter((id) => !isOther(id));
  // The same set while nothing opens: whoever keeps it looks at it only when it is another one.
  return still.length === closed.size ? closed : new Set(still);
}

export const closedToggles = (state: EditorState): ReadonlySet<string> =>
  outlineKey.getState(state)?.closed ?? new Set();

/** Opens or closes the toggle or the heading at `index`, for this person only: nothing is written. */
export function flipToggle(index: number): Command {
  return (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const toggle = blocks[index];
    const id = toggle && isFoldable(toggle.node) ? idOf(toggle.node) : null;
    if (!toggle || id === null) return false;
    const { tr, selection } = state;
    const last = foldEnd(blocks, index) - 1;
    // A toggle can be closed before anything is in it. A heading with nothing below it has nothing to close.
    if (last === index && !isToggle(toggle.node) && !closedToggles(state).has(id)) return false;
    const below = blocks[last]?.end ?? toggle.end;
    // A caret in what is about to be hidden would open it again. Closed, it cannot be there.
    if (selection.head > toggle.end && selection.head < below) {
      tr.setSelection(TextSelection.create(tr.doc, toggle.end - 1));
    }
    dispatch?.(tr.setMeta(outlineKey, id));
    return true;
  };
}

/** Opens or closes the toggle or the heading with the caret. */
export const flipToggleHere: Command = (state, dispatch) =>
  flipToggle(indexAt(state.doc, state.selection.from))(state, dispatch);

/** Where it is kept which toggles and headings of one page this person has closed. */
export interface KeptFolds {
  read: () => readonly string[];
  /** What was closed and opened here. Another tab can have closed something else meanwhile, which stays. */
  change: (closed: readonly string[], opened: readonly string[]) => void;
}

const foldingIn = (doc: Node): ReadonlySet<string | null> =>
  new Set(doc.children.filter(isFoldable).map(idOf));

/** Keeps what this person closes, until they open it or the page no longer has it. */
function keepFolds({ state }: EditorView, { change }: KeptFolds) {
  /** What is closed and was on the page. What another tab has closed can be a block that has not come here yet. */
  const among = (closed: Iterable<string>, doc: Node) => {
    const folding = foldingIn(doc);
    return new Set([...closed].filter((id) => folding.has(id)));
  };
  let kept = among(closedToggles(state), state.doc);
  return {
    update: ({ state: { doc }, state: now }: EditorView, before: EditorState) => {
      if (closedToggles(now) === closedToggles(before)) return;
      const closed = among(closedToggles(now), doc);
      const isNew = (id: string) => !kept.has(id);
      change(
        [...closed].filter(isNew),
        [...kept].filter((id) => !closed.has(id)),
      );
      kept = closed;
    },
  };
}

/** The element of a hidden block is asked to be shown: the browser has found something in it. */
function showFound(view: EditorView, { target }: Event): void {
  const index = [...view.dom.children].findIndex(
    (one) => target instanceof Element && one.contains(target),
  );
  // One thing can be closed inside of another.
  for (;;) {
    const hiddenBy = outlineKey.getState(view.state)?.hiddenBy[index] ?? null;
    if (hiddenBy === null) return;
    view.dispatch(view.state.tr.setMeta(outlineKey, hiddenBy));
  }
}

export const Outline = Extension.create<{ folds: KeptFolds | null }>({
  name: "outline",
  addOptions: () => ({ folds: null }),
  addProseMirrorPlugins() {
    const { folds } = this.options;
    return [
      new Plugin<OutlineState>({
        key: outlineKey,
        state: { init: (_, { doc }) => build(doc, new Set(folds?.read())), apply },
        ...(folds && { view: (view: EditorView) => keepFolds(view, folds) }),
        props: {
          decorations: (state) => outlineKey.getState(state)?.decorations,
          handleDOMEvents: { beforematch: showFound },
        },
      }),
    ];
  },
});
