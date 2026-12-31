import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import * as Y from "yjs";

import { blocksOf } from "./blocks";
import { isAlive } from "./changes";
import { blocksWith, Layout } from "./layout";
import { guardOf } from "./guardOf";
import type { MergeGuard } from "./mergeGuard";
import { Rewritten } from "./rewritten";
import { itemsIn, partOf, type Span, type SpanSet } from "./spans";

/**
 * Letters and inline nodes of a page that something open is about, by where they were written. Yjs
 * cannot move text: an Enter, a join, a move and a program delete it and write it again. What is
 * written again is tied to what it was in the very change that does so (`Lineage`): here by the steps
 * of the editor, for others by what their update names. So **these letters are found by themselves and
 * never by what they say**. The same words somewhere else are other words, and what no change has
 * written again is gone, until an undo brings it back.
 *
 * Only a comment that is being written needs it, so it is fetched with what draws those. Whatever the editor itself
 * loads from here would be in its first file.
 */
export type Letters = readonly Span[];

/** A stretch of the page. */
interface Stretch {
  from: number;
  to: number;
}

const trackers = new WeakMap<MergeGuard, Rewritten>();

/** What learns where text goes. It begins with the first letters that are followed, and knows all that the guard does. */
function trackerOf(guard: MergeGuard): Rewritten {
  const known = trackers.get(guard);
  if (known) return known;
  const tracker = guard.track((body, lineage) => new Rewritten(body, lineage));
  trackers.set(guard, tracker);
  return tracker;
}

/** The blocks of the shared document. `null` without one, and while it says something else than the page. */
function blocksIn(state: EditorState): Y.XmlElement[] | null {
  const body = ySyncPluginKey.getState(state)?.binding.type;
  const blocks = body ? blocksOf(body) : [];
  return blocks.length > 0 && blocks.length === state.doc.childCount ? blocks : null;
}

/** The letters in a stretch of the page. */
export function lettersIn(state: EditorState, { from, to }: Stretch): Letters {
  const [guard, blocks] = [guardOf(state), blocksIn(state)];
  if (!guard || !blocks) return [];
  trackerOf(guard);
  const layout = new Layout(state.doc, blocks, isAlive);
  const letters: Span[] = [];
  state.doc.forEach((block, pos, index) => {
    if (pos + block.nodeSize <= from || pos >= to) return;
    for (const piece of layout.in(index)) {
      const start = Math.max(piece.pos, from);
      const len = Math.min(piece.pos + piece.span.len, to) - start;
      if (len > 0) letters.push(partOf(piece.span, start - piece.pos, len));
    }
  });
  return letters;
}

/** Whether another line lies between two stretches: one with text, and with neither of them in it. */
function areApart(doc: Node, before: Stretch, behind: Stretch): boolean {
  let isApart = false;
  doc.nodesBetween(before.to, behind.from, (node, pos) => {
    if (!node.isTextblock) return !isApart;
    const isOwn = pos < before.to || pos + node.nodeSize > behind.from;
    if (!isOwn && node.content.size > 0) isApart = true;
    return false;
  });
  return isApart;
}

/** Letters that are together, and how many of them there are. */
interface Together extends Stretch {
  count: number;
}

/** What of the shared document has these letters in it. */
function itemsOf(letters: SpanSet, doc: Y.Doc | null | undefined): Y.Item[] {
  if (!doc) return [];
  const structs = letters.spans().flatMap((span) => [...itemsIn(doc.store, span)]);
  return structs.flatMap(({ struct }) => (struct instanceof Y.Item ? [struct] : []));
}

/**
 * Where the letters are now, from the first to the last of them. `null` once none is left. What
 * somebody has typed among them, in their line, is inside. A line that has come between them is not: if they
 * are torn apart, by a move of one of their lines, it is where most of them are. **Letters that are there twice are
 * nowhere**, until one of the two goes: nobody can say which of them was meant.
 */
export function placeOfLetters(state: EditorState, letters: Letters): Stretch | null {
  const [guard, blocks] = [guardOf(state), blocksIn(state)];
  if (!guard || !blocks) return null;
  const { places: live, isTwice } = trackerOf(guard).lineage.liveOf(letters);
  if (isTwice) return null;
  const layout = new Layout(state.doc, blocks, isAlive);
  const parts: Together[] = [];
  const pieces = blocksWith(itemsOf(live, blocks[0]?.doc), blocks).flatMap((index) =>
    layout.in(index),
  );
  for (const { pos, span } of pieces) {
    for (const { clock, len } of live.within(span)) {
      const from = pos + clock - span.clock;
      const last = parts.at(-1);
      if (!last || areApart(state.doc, last, { from, to: from + len })) {
        parts.push({ from, to: from + len, count: len });
      } else Object.assign(last, { to: from + len, count: last.count + len });
    }
  }
  const [most] = parts.toSorted((a, b) => b.count - a.count);
  return most ? { from: most.from, to: most.to } : null;
}
