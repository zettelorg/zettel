import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, Selection, TextSelection } from "@tiptap/pm/state";
import * as Y from "yjs";

import { parseId } from "@/api/boundary";
import type { DocAnchor, ThreadId } from "@/api/types";

import { formattingOf } from "../format/range";
import { isTouch } from "../floating";
import { keep, type Range } from "../kept";
import { canEdit } from "../steps";
import { lineWith, placeOf } from "./found";
import type { CommentedText, MarkedWords, ShownThreads, TextComments } from "./talk";

/** How much of the words is shown with the comment: as much as the server keeps of them. */
const QUOTED = 200;

function quoteOf({ doc }: EditorState, { from, to }: Range): string {
  const said = doc.textBetween(from, to, " ", " ").replaceAll(/\s+/gu, " ").trim();
  const letters = Array.from(said);
  return letters.length > QUOTED ? `${letters.slice(0, QUOTED - 1).join("")}…` : said;
}

/** The text that is marked and can get a comment, or `null`. */
export function markedWords(state: EditorState): MarkedWords | null {
  const { marked } = formattingOf(state);
  const kept = marked && keep(state, marked);
  if (!marked || !kept) return null;
  const quote = quoteOf(state, marked);
  return quote === "" ? null : { quote, kept, line: lineWith(state, marked, kept) };
}

/**
 * Begins a comment on the marked text. The words are no longer marked then, or the bar over them
 * would stay: they stand out in another way for as long as the comment is written.
 */
export function writeOnWords({ state, view }: Editor, comments: TextComments): boolean {
  const words = comments.shown().mayWrite ? markedWords(state) : null;
  if (words === null) return false;
  const caret = Selection.near(state.selection.$to, -1);
  view.dispatch(state.tr.setSelection(caret));
  comments.write(words);
  return true;
}

const threadOf = (attrs: Readonly<Record<string, unknown>>): ThreadId | null => {
  const id = attrs["threadId"];
  return typeof id === "string" ? parseId("ThreadId", id) : null;
};

/** The threads whose marks a piece of a line has. */
export const threadsOn = ({ marks }: Node): ThreadId[] =>
  marks.flatMap(({ type, attrs }) => (type.name === "comment" ? (threadOf(attrs) ?? []) : []));

/** The threads on the words that the caret stands in or beside. */
export function threadsAtCaret({ selection: { $head } }: EditorState): ThreadId[] {
  const beside = [$head.nodeBefore, $head.nodeAfter].flatMap((node) => (node ? [node] : []));
  return [...new Set(beside.flatMap(threadsOn))];
}

/** Of several threads on the same words, the one after the one that is read: each more press gives another. */
export function nextThread(
  threads: readonly ThreadId[],
  { lookOf }: Pick<ShownThreads, "lookOf">,
): ThreadId | null {
  const shown = threads.filter((thread) => lookOf(thread) !== "quiet");
  const at = shown.findIndex((thread) => lookOf(thread) === "read");
  return shown[(at + 1) % shown.length] ?? null;
}

/** Where the words of a thread are, from the first to the last piece of a line that has its mark first. */
function rangeOfThread({ doc }: EditorState, thread: ThreadId): Range | null {
  const found: { range: Range | null } = { range: null };
  doc.descendants((node, pos, parent) => {
    const { range } = found;
    if (range !== null && !(parent?.inlineContent === true && pos === range.to)) return false;
    if (threadsOn(node).includes(thread))
      found.range = { from: range?.from ?? pos, to: pos + node.nodeSize };
    return true;
  });
  return found.range;
}

const hex = (bytes: Uint8Array): DocAnchor =>
  Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

/** Marks the range, which also opens every toggle that hides it. */
function mark({ state, view }: Editor, { from, to }: Range): void {
  view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, from, to)));
}

/**
 * Brings the words of a thread into view. Who may write goes on with the caret behind them, but on
 * a phone, where the keyboard would come up over them. Who may only read has no caret: the words
 * themselves get the focus, so that a screen reader goes on there.
 */
function show(editor: Editor, thread: ThreadId, again: () => void): boolean {
  const range = rangeOfThread(editor.state, thread);
  if (range === null) return false;
  mark(editor, { from: range.to, to: range.to });
  // As this person may use them now: rights change while a page is open.
  again();
  const text = editor.view.dom;
  if (canEdit(editor)) {
    if (!isTouch()) editor.view.focus();
  } else {
    text.querySelector<HTMLElement>(`[data-of="${thread}"]`)?.focus({ preventScroll: true });
  }
  text.querySelector(`[data-thread-id="${thread}"]`)?.scrollIntoView({ block: "center" });
  return true;
}

/** The text of an editor, as the comments beside it use it. `again` draws what stands out in it anew. */
export const commentedText = (editor: Editor, again: () => void): CommentedText => ({
  show: (thread) => !editor.isDestroyed && show(editor, thread, again),
  placesOf: (words) => {
    const range = editor.isDestroyed ? null : placeOf(editor.state, words);
    // The letters as they are now: a block that was moved or split meanwhile was written anew.
    const now = range && keep(editor.state, range);
    if (!now) return null;
    return {
      start: hex(Y.encodeRelativePosition(now.from)),
      end: hex(Y.encodeRelativePosition(now.to)),
    };
  },
  backTo: (words) => {
    if (!canEdit(editor)) return;
    const range = placeOf(editor.state, words);
    if (range) mark(editor, range);
    editor.view.focus();
  },
});
