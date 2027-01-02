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
import { idOf, indexAt, readBlocks, storedIndent } from "./model";
import { changedStretch } from "./stretch";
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
 * Local typing changes the inside of a block, and mapping keeps its decoration. A change from Yjs replaces blocks as a
 * whole, also some that stay the same, which drops theirs. So whatever is missing where something was written is put back.
 */
function follow(value: OutlineState, tr: Transaction): OutlineState {
  const stretch = changedStretch(tr);
  let decorations = value.decorations.map(tr.mapping, tr.doc);
  if (stretch === null) return { ...value, decorations };
  const [start, stop] = stretch;
  tr.doc.forEach((node, from, index) => {
    const look = value.looks[index];
    const to = from + node.nodeSize;
    if (!look || to < start || from > stop) return;
    // Those of the blocks on both sides touch this one, and are found as well.
    const own = decorations.find(from, to).filter((one) => one.from < to && one.to > from);
    if (own.some((one) => one.from === from && one.to === to)) return;
    decorations = decorations.remove(own).add(tr.doc, [Decoration.node(from, to, look)]);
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
  return reveal(keepShown(value, tr), tr);
}

const byId = (doc: Node): ReadonlyMap<string | null, Node> =>
  new Map(doc.children.map((node) => [idOf(node), node]));

/**
 * Says of each block that is hidden after a change whether something in it was to be seen before: the block itself, or
 * words that may have come into it out of one that was to be seen, as when two blocks are joined or one is divided.
 */
function shownBefore({ hiddenBy }: OutlineState, { before, doc }: Transaction) {
  const [was, is] = [byId(before), byId(doc)];
  const shown = before.children.filter((_node, index) => hiddenBy[index] === null);
  const ids = new Set(shown.map(idOf));
  const hasLess = (old: Node) => {
    const now = is.get(idOf(old));
    return now !== old && !(now?.textContent ?? "").includes(old.textContent);
  };
  const isLost = shown.some(hasLess);
  return (node: Node): boolean => {
    const old = was.get(idOf(node));
    if (old !== undefined && ids.has(idOf(node))) return true;
    return isLost && old !== node && !(old?.textContent ?? "").includes(node.textContent);
  };
}

/**
 * **No change hides what was to be seen: only somebody who folds something does.** What a closed heading hides is
 * whatever stands below it at the moment, and a toggle takes in what is moved into it. So the one that would hide
 * something that was shown until now opens, whoever has moved, deleted or joined something, or made a heading larger. What is
 * new and comes into a closed part with somebody else's change is hidden there.
 */
function keepShown(value: OutlineState, tr: Transaction): OutlineState {
  const { doc } = tr;
  const now = build(doc, withBelow(doc, value.closed));
  return now.closed.size === 0 ? now : opened(now, doc, shownBefore(value, tr));
}

/** Opens whatever hides one of these blocks: one thing can be closed inside of another. */
function opened(state: OutlineState, doc: Node, isShown: (node: Node) => boolean): OutlineState {
  const hides = state.hiddenBy.filter((id, index) => id !== null && isShown(doc.child(index)));
  if (hides.length === 0) return state;
  const closed = new Set([...state.closed].filter((id) => !hides.includes(id)));
  return opened(build(doc, closed), doc, isShown);
}

/** Without the headings that have nothing below them any more: closed, one of them would hide whatever comes there next. */
function withBelow(doc: Node, closed: ReadonlySet<string>): ReadonlySet<string> {
  if (closed.size === 0) return closed;
  const empty = new Set<string | null>(
    readOutline(doc, closed).flatMap(({ block: { node }, canFold }) =>
      canFold || isToggle(node) || !isFoldable(node) ? [] : [idOf(node)],
    ),
  );
  const still = [...closed].filter((id) => !empty.has(id));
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
      // What came here closed, after the page was opened, is known from then on.
      kept = new Set([...kept, ...among(closedToggles(before), before.doc)]);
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
