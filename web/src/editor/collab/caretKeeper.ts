import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import * as Y from "yjs";

import { readCaret } from "../flat/nativeCaret";
import { charactersOf, sizeOf } from "./characters";
import { type Context, contextAt, findPlace } from "./context";
import { placeIn, units } from "./inlineContent";
import type { MergeGuard } from "./mergeGuard";
import { originalId } from "../schema/ids";
import { type Beside, besideAt, leastOf, nowhere, type Torn } from "./beside";
import { blockId } from "./blocks";
import { isAlive } from "./changes";
import { BESIDE } from "./lostContent";
import { holdersOf } from "./textSlots";
import { UndoCaret } from "./undoCaret";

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
  /** The letters around it, wherever they go. */
  beside: Beside;
}

function endAt(holders: readonly Holder[], pos: number): End | null {
  const index = holders.findLastIndex(({ start }) => start <= pos);
  const holder = holders[index];
  if (!holder || pos > holder.start + holder.node.content.size) return null;
  const { element, start } = holder;
  const context = contextAt(units(element), pos - start);
  const beside = besideAt(element, pos - start, BESIDE);
  return { holder, index, original: originalOf(element), context, beside };
}

/** Whether the end is still next to a letter that it was next to. */
function isInPlace({ beside }: End, now: End | null): boolean {
  const [sides, others] = [beside, now?.beside ?? nowhere];
  const isSame = (one: Y.ID | undefined, other: Y.ID | undefined) =>
    one !== undefined && other !== undefined && Y.compareIDs(one, other);
  const isAlone = sides.before.length === 0 && sides.after.length === 0;
  if (isAlone) return now?.context.offset === 0;
  return isSame(sides.before[0], others.before[0]) || isSame(sides.after[0], others.after[0]);
}

/** The place, or the end of the character that it is in the middle of now, as when somebody has added an accent. */
function wholeEnd(holders: readonly Holder[], pos: number): number {
  const holder = holders.findLast(({ start }) => start <= pos);
  if (!holder) return pos;
  let end = holder.start;
  for (const character of charactersOf(units(holder.element))) {
    if (end >= pos) return end;
    end += sizeOf([character]);
  }
  return Math.max(end, pos);
}

/** So much more has to agree in a block that has nothing to do with the end. */
const ENOUGH = 3;

/** More than can agree around a place: whoever types stays with their last words. */
const OWN = 100;

interface Candidate {
  pos: number;
  agreement: number;
  score: number;
  /** Whether it is the block of the end itself, or the live copy of it. */
  isOwn: boolean;
}

/** How much speaks for a block being the one that the end belongs in. `null` when nothing does. */
function candidateIn(
  end: End,
  { element, start }: Holder,
  isCopy: boolean,
  least: number,
): Candidate | null {
  const content = units(element);
  // Only in its own block can a page link have become the text that stands for it in code.
  const { at, agreement } = isCopy
    ? placeIn(element, end.context)
    : findPlace(content, end.context);
  const pos = start + at;
  if (isCopy)
    return { pos, agreement, score: agreement + (agreement > 0 ? ENOUGH : 0), isOwn: true };
  // A new block with nothing else in it was split off, or was made for what was typed last.
  const isAll = agreement > 0 && agreement === content.length;
  // A full stop is at the end of every line.
  return isAll || agreement >= least
    ? { pos, agreement, score: agreement + (isAll ? OWN : 0), isOwn: false }
    : null;
}

/** How much of what was around the end is gone from there. */
function tornFrom({ beside, holder }: End): Torn {
  const { doc } = holder.element;
  const isThere = (id: Y.ID) => doc !== null && isAlive(Y.getItem(doc.store, id));
  const [before, after] = [beside.before, beside.after].map((ids) => {
    const left = ids.findIndex(isThere);
    return { gone: left === -1 ? ids.length : left, isAll: left === -1 };
  });
  return {
    letters: (before?.gone ?? 0) + (after?.gone ?? 0),
    isAll: before?.isAll === true && after?.isAll === true,
  };
}

/** The places by what the text says: in the block of the end, or the live copy of it, or in others. Best first. */
function matching(
  end: End,
  before: readonly Holder[],
  after: readonly Holder[],
  least: number,
): Candidate[] {
  const known = new Set(before.map(({ node }) => node));
  const candidates = after.flatMap((holder) => {
    const isCopy = end.original !== null && originalOf(holder.element) === end.original;
    const candidate =
      isCopy || !known.has(holder.node) ? candidateIn(end, holder, isCopy, least) : null;
    return candidate ? [candidate] : [];
  });
  return candidates.toSorted((a, b) => b.score - a.score || b.agreement - a.agreement);
}

/**
 * Where the end belongs after a change: beside the letters that it was beside, which can be in another block now, as
 * after a split or a join. If those next to it are gone, then where the text says, as whoever has moved it can have
 * written it in another way. Else beside what is left near it, or at the end of the block above.
 */
function follow(
  end: End,
  before: readonly Holder[],
  after: readonly Holder[],
  find: MergeGuard["find"],
): number | null {
  const found = find(end.beside, end.original);
  const holder = after.find(({ element }) => element === found?.home);
  const left = found && holder ? holder.start + found.at : null;
  if (left !== null && found?.distance === 0) return left;
  const torn = tornFrom(end);
  // With nothing left of its line, any place that says something of it is better than another line.
  const least = torn.isAll ? 1 : leastOf(torn, end.context);
  const isSure = ({ agreement, isOwn }: Candidate) => agreement >= (isOwn ? 1 : least);
  const best = matching(end, before, after, least).find((one) => left === null || isSure(one));
  if (best) return best.pos;
  if (holder && left !== null) {
    // At the end of a line whose last word is another one now.
    return end.beside.after.length === 0 ? holder.start + holder.node.content.size : left;
  }
  const above = after[Math.min(end.index, after.length) - 1] ?? after[0];
  return above ? above.start + above.node.content.size : null;
}

/** Remembers the selection, and gives back what puts it where its text went. */
function keep(view: EditorView, body: Y.XmlFragment, find: MergeGuard["find"]): () => void {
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
        if (!end) return pos;
        const place = isInPlace(end, endAt(after, pos)) ? pos : follow(end, before, after, find);
        return place && wholeEnd(after, place);
      },
    );
    if (anchor === null || head === null) return;
    const range = TextSelection.between(state.doc.resolve(anchor), state.doc.resolve(head));
    if (!range.eq(state.selection)) view.dispatch(state.tr.setSelection(range));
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
              return keep(view, body, guard.find);
            }),
            new UndoCaret(view, () => keep(view, body, guard.find)).start(),
          ];
          return { destroy: () => stops.forEach((stop) => stop()) };
        },
      }),
    ];
  },
});
