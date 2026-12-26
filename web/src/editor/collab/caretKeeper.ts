import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, type Selection, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import {
  relativePositionToAbsolutePosition,
  ySyncPluginKey,
  yUndoPluginKey,
} from "@tiptap/y-tiptap";
import * as Y from "yjs";

import { readCaret } from "../flat/nativeCaret";
import { charactersOf } from "./characters";
import { type Context, contextAt, findPlace } from "./context";
import { placeIn, units } from "./inlineContent";
import type { MergeGuard } from "./mergeGuard";
import { blockId, originalId } from "./blocks";
import { holdersOf } from "./textSlots";

/** A block or a cell with text: its element, and the position where its content begins. */
interface Holder {
  element: Y.XmlElement;
  node: Node;
  start: number;
}

/** Both sides list them in the order of the page. */
function holdersIn(doc: Node, body: Y.XmlFragment): Holder[] {
  const elements = holdersOf(body);
  const holders: Holder[] = [];
  doc.descendants((node, pos) => {
    const element = node.isTextblock ? elements[holders.length] : undefined;
    if (element) holders.push({ element, node, start: pos + 1 });
    return !node.isTextblock;
  });
  return holders;
}

const originalOf = (element: Y.XmlElement): string | null => {
  const id = blockId(element);
  return id === null ? null : originalId(id);
};

/** Where one end of a selection was. */
interface End {
  holder: Holder;
  /** Counts the holders of the page. */
  index: number;
  original: string | null;
  context: Context;
}

function endAt(holders: readonly Holder[], pos: number): End | null {
  const index = holders.findLastIndex(({ start }) => start <= pos);
  const holder = holders[index];
  if (!holder || pos > holder.start + holder.node.content.size) return null;
  const context = contextAt(units(holder.element), pos - holder.start);
  return { holder, index, original: originalOf(holder.element), context };
}

/** The units next to a place that make up a character, or are a whole inline node. */
function neighbours({ before, after }: Context): [string | undefined, string | undefined] {
  return [charactersOf(before).at(-1), charactersOf(after)[0]];
}

/**
 * Whether the end is in the same text as before, next to a character it was next to. A space or a line
 * break alone tells nothing, as there are many.
 */
function isInPlace(end: End, now: End | null): boolean {
  if (now?.holder.element !== end.holder.element) return false;
  const [left, right] = neighbours(end.context);
  const [nowLeft, nowRight] = neighbours(now.context);
  if (left === undefined && right === undefined) return now.context.offset === 0;
  if (left === nowLeft && right === nowRight) return true;
  const tells = (unit: string | undefined, now: string | undefined) =>
    unit !== undefined && unit === now && !/^\s$/.test(unit);
  return tells(left, nowLeft) || tells(right, nowRight);
}

/** So much more has to agree in a block that has nothing to do with the end. */
const ENOUGH = 3;

/** More than can agree around a place: whoever types stays with their last words. */
const OWN = 100;

interface Candidate {
  pos: number;
  agreement: number;
  score: number;
}

/** How much speaks for a block being the one that the end belongs in. `null` when nothing does. */
function candidateIn(end: End, { element, start }: Holder, isCopy: boolean): Candidate | null {
  const content = units(element);
  // Only in its own block can a page link have become the text that stands for it in code.
  const { at, agreement } = isCopy
    ? placeIn(element, end.context)
    : findPlace(content, end.context);
  const pos = start + at;
  if (isCopy) return { pos, agreement, score: agreement + (agreement > 0 ? ENOUGH : 0) };
  if (agreement === 0) return null;
  // A new block with nothing else in it was split off, or was made for what was typed last.
  return { pos, agreement, score: agreement + (agreement === content.length ? OWN : 0) };
}

/**
 * Where the end belongs after a change: in its block or the live copy of it, or in another block that
 * has the text around it now, as after a split or a join. Else at the end of the block above.
 */
function follow(end: End, before: readonly Holder[], after: readonly Holder[]): number | null {
  const known = new Set(before.map(({ node }) => node));
  const candidates = after.flatMap((holder) => {
    const isCopy = end.original !== null && originalOf(holder.element) === end.original;
    const candidate = isCopy || !known.has(holder.node) ? candidateIn(end, holder, isCopy) : null;
    return candidate ? [candidate] : [];
  });
  const [best] = candidates.toSorted((a, b) => b.score - a.score || b.agreement - a.agreement);
  if (best) return best.pos;
  const above = after[Math.min(end.index, after.length) - 1] ?? after[0];
  return above ? above.start + above.node.content.size : null;
}

/** Remembers the selection, and gives back what puts it where its text went. */
function keep(view: EditorView, body: Y.XmlFragment): () => void {
  const { selection, doc } = view.state;
  if (!(selection instanceof TextSelection)) return () => undefined;
  const before = holdersIn(doc, body);
  const ends = [selection.anchor, selection.head].map((pos) => endAt(before, pos));
  return () => {
    const { state } = view;
    if (state.doc === doc) return;
    const after = holdersIn(state.doc, body);
    const [anchor = null, head = null] = [state.selection.anchor, state.selection.head].map(
      (pos, index) => {
        const end = ends[index];
        // The binding follows a place in text that is still there, and does that best.
        return !end || isInPlace(end, endAt(after, pos)) ? pos : follow(end, before, after);
      },
    );
    if (anchor === null || head === null) return;
    const range = TextSelection.between(state.doc.resolve(anchor), state.doc.resolve(head));
    if (!range.eq(state.selection)) view.dispatch(state.tr.setSelection(range));
  };
}

/** What an undo or a redo has taken from its stack. */
type Popped = Y.UndoManager["undoStack"][number];

/** Where the selection was before the edit that has been undone, if that place is there again. */
function placeBefore(view: EditorView, { meta }: Popped): Selection | null {
  const binding = ySyncPluginKey.getState(view.state)?.binding;
  const saved: unknown = meta.get(binding);
  if (!binding || typeof saved !== "object" || saved === null) return null;
  const { doc, type, mapping } = binding;
  const [anchor, head] = ["anchor", "head"].map((name) => {
    const end: unknown = Reflect.get(saved, name);
    return end instanceof Y.RelativePosition
      ? relativePositionToAbsolutePosition(doc, type, end, mapping)
      : null;
  });
  if (typeof anchor !== "number" || typeof head !== "number") return null;
  const page = view.state.doc;
  return TextSelection.between(page.resolve(anchor), page.resolve(head));
}

/**
 * An undo puts the caret where it was before the edit. The binding looks for that place before the guard
 * has put the page right. If it finds none, the caret keeps its number in a page that has changed around
 * it. So this looks once more, and if the place is gone the caret goes where its text went. Returns how
 * to stop.
 */
function followUndo(view: EditorView, body: Y.XmlFragment): () => void {
  const manager = yUndoPluginKey.getState(view.state)?.undoManager;
  if (!manager) throw new Error("CaretKeeper needs an undo manager");
  let follow: (() => void) | null = null;
  const begin = ({ origin }: Y.Transaction) => {
    if (origin === manager) follow = keep(view, body);
  };
  const end = ({ stackItem }: { stackItem: Popped }) => {
    const { state } = view;
    const place = state.selection instanceof TextSelection ? placeBefore(view, stackItem) : null;
    if (!place) follow?.();
    else if (!place.eq(state.selection)) view.dispatch(state.tr.setSelection(place));
    follow = null;
  };
  manager.doc.on("beforeTransaction", begin);
  manager.on("stack-item-popped", end);
  return () => {
    manager.doc.off("beforeTransaction", begin);
    manager.off("stack-item-popped", end);
  };
}

/**
 * The binding loses the caret when somebody moves the block it is in, splits or joins it, or turns it
 * into code, because the text with it is deleted. Whoever is typing there would go on in another block.
 */
export const CaretKeeper = Extension.create<{
  guard: MergeGuard | null;
  body: Y.XmlFragment | null;
}>({
  name: "caretKeeper",
  addOptions: () => ({ guard: null, body: null }),
  addProseMirrorPlugins() {
    const { guard, body } = this.options;
    return [
      new Plugin({
        view: (view) => {
          if (!guard || !body) throw new Error("CaretKeeper needs a guard and its body");
          const stops = [
            guard.aroundChanges(() => {
              readCaret(view);
              return keep(view, body);
            }),
            followUndo(view, body),
          ];
          return { destroy: () => stops.forEach((stop) => stop()) };
        },
      }),
    ];
  },
});
