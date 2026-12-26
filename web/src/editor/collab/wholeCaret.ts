import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import {
  AllSelection,
  type EditorState,
  Plugin,
  Selection,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { ySyncPluginKey } from "@tiptap/y-tiptap";

import { edgesAround, isPlain } from "./characters";
import { OBJECT } from "./inlinePieces";

/** The nearest places on both sides that are not inside a character. Both are the same if it is none. */
function edgesAt(doc: Node, pos: number, isWhole: boolean): readonly [number, number] {
  const { parent, parentOffset } = doc.resolve(pos);
  const { size } = parent.content;
  if (!parent.isTextblock || parentOffset === 0 || parentOffset === size) return [pos, pos];
  const read = (from: number, to: number) => parent.textBetween(from, to, undefined, OBJECT);
  const next = read(parentOffset - 1, parentOffset + 1);
  if (isPlain(next)) return [pos, pos];
  // An emoji of two units, whatever is around it.
  if (!isWhole)
    return /^[\ud800-\udbff][\udc00-\udfff]$/.test(next) ? [pos - 1, pos + 1] : [pos, pos];
  const [before, after] = edgesAround(read(0, size), parentOffset);
  return [pos - parentOffset + before, pos - parentOffset + after];
}

/** Puts an end of a selection out of a character: to its front for whoever comes from behind it. */
function placeOf(doc: Node, pos: number, former: number, isWhole: boolean): number {
  const [before, after] = edgesAt(doc, pos, isWhole);
  return pos < former ? before : after;
}

/** Letters that the change of somebody else can put together, or an undo. */
const isFromOutside = (tr: Transaction): boolean => {
  const meta: unknown = tr.getMeta(ySyncPluginKey);
  return typeof meta === "object" && meta !== null && Reflect.get(meta, "isChangeOrigin") === true;
};

/**
 * Takes the ends of the selection out of the characters they are in. Where somebody types, only an emoji
 * counts: in Hindi the sign they have just typed can join the letter in front of the caret to the one
 * behind it, and the next one belongs in between.
 */
function straighten(
  transactions: readonly Transaction[],
  { selection: former }: EditorState,
  { doc, selection, tr }: EditorState,
): Transaction | null {
  if (!(selection instanceof TextSelection)) return null;
  const isTyping = transactions.some((one) => one.docChanged && !isFromOutside(one));
  const isMoved = !transactions.some(({ docChanged }) => docChanged);
  const place = (pos: number, was: number) => placeOf(doc, pos, isMoved ? was : pos, !isTyping);
  const { anchor, head } = selection;
  const to = place(head, former.head);
  // A caret has one place, wherever each end of what was selected before has been.
  const from = selection.empty ? to : place(anchor, former.anchor);
  if (from === anchor && to === head) return null;
  return tr.setSelection(TextSelection.create(doc, from, to));
}

/**
 * On a page without anything on it ProseMirror selects all there is, as there is no place for a caret. When
 * something comes, that is all of it, and the next letter would take its place.
 */
function leaveAll({ doc: before }: EditorState, now: EditorState): Transaction | null {
  const isAll = now.selection instanceof AllSelection && now.doc.childCount > 0;
  if (!isAll || before.childCount > 0) return null;
  return now.tr.setSelection(Selection.atEnd(now.doc));
}

/** Halves of an emoji without the other one. It can be in the next text, with other marks. */
const HALF = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g;

function halvesIn(doc: Node, from: number, to: number): number {
  let halves = 0;
  // Those that begin or end there too: what is changed can be beside the half that stays.
  doc.nodesBetween(Math.max(from - 1, 0), Math.min(to + 1, doc.content.size), ({ text }) => {
    halves += text?.match(HALF)?.length ?? 0;
  });
  return halves;
}

/**
 * Whether an edit would leave half of an emoji, or give the halves different marks. Yjs writes something
 * else in its place for everybody but its author, so the pages would differ for good. No caret of ours
 * stands there, but a command can be given any place.
 */
function tearsEmoji({ before, doc, docChanged }: Transaction): boolean {
  const from = docChanged ? before.content.findDiffStart(doc.content) : null;
  const end = from === null ? null : before.content.findDiffEnd(doc.content);
  if (from === null || !end) return false;
  const halves = halvesIn(doc, from, Math.max(from, end.b));
  // What is broken already must not keep anybody from writing there.
  return halves > 0 && halves > halvesIn(before, from, Math.max(from, end.a));
}

/**
 * Keeps the caret out of the middle of a character, and every edit too: Enter there would cut an emoji
 * in two.
 */
export const WholeCaret = Extension.create({
  name: "wholeCaret",
  addProseMirrorPlugins() {
    let view: EditorView | null = null;
    return [
      new Plugin({
        view: (own) => {
          view = own;
          return { destroy: () => (view = null) };
        },
        filterTransaction: (tr) => isFromOutside(tr) || !tearsEmoji(tr),
        // While a word is composed, the caret belongs to the input method.
        appendTransaction: (transactions, before, now) =>
          leaveAll(before, now) ??
          (view?.composing === true ? null : straighten(transactions, before, now)),
      }),
    ];
  },
});
