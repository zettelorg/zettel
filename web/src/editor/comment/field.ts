import { type AnyExtension, Editor, Extension, type JSONContent } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, Plugin } from "@tiptap/pm/state";

import { limits } from "@/api/limits";
import type { Inline, PageId, ThreadId, UserId } from "@/api/types";
import { keepCommentDraft, keptCommentWords, type WrittenWords } from "@/api/comment-drafts";
import { plainLine } from "@/api/comment-words";

import { BaseKeys } from "../schema/baseKeys";
import { setLink } from "../ui/format/marks";
import type { PageDirectory } from "../ui/pages/directory";
import { PageLinks } from "../ui/pages/pageViews";
import { addressBefore, NOT_TEXT, TypedLinks } from "../ui/text/typedLinks";
import { ViewStays } from "../ui/viewStays";
import { contentOf, lettersIn, lineOf, saysSomething } from "./line";
import { suggestions } from "./menu";
import { commentSchema } from "./schema";
import { Undo } from "./undo";

/**
 * Takes a comment that is to be sent: as the server takes it, and as the field had it at that
 * moment, by which the draft of it is known later.
 */
export type Send = (said: Inline[], words: WrittenWords) => void;

/** What a field for a comment is opened with. */
export interface FieldOptions {
  /** Where its words are kept until they are sent (`api/comment-drafts.ts`). */
  place: string;
  /** The page that the comment is on, and the thread that it is in, if there is one already. */
  page: PageId;
  thread: ThreadId | null;
  /** Its name for a screen reader, and what it says while it is empty. */
  label: string;
  /** What it begins with, if nothing is kept for the place: the comment that is being changed. */
  initial: readonly Inline[];
  /** The pages that "[[" and "@" offer. Without them the field offers none. */
  pages: PageDirectory | null;
  /** What a person is called for this reader, or `null` if they may not know. */
  people: (id: UserId) => string | null;
  /** Enter, with the comment. Only for one that says something and fits. */
  send: Send;
  /** Escape. The words stay kept. */
  close: () => void;
}

/** What is known of a comment while it is written. */
export interface Measure {
  /** The comment as the server takes it. */
  said: Inline[];
  letters: number;
  /** How many different people it mentions. */
  people: number;
  /** Whether it may be sent: it says something, and is no more than a comment may be. */
  fits: boolean;
}

const END_OF_LINE: Inline = { type: "line_break" };

/** The lines of the field as one line of the server, without the empty ones at its two ends. */
function saidIn(doc: Node): Inline[] {
  const said: Inline[] = [];
  doc.forEach((line, _offset, index) => {
    if (index > 0) said.push(END_OF_LINE);
    said.push(...lineOf(line));
  });
  const isEnd = (piece: Inline | undefined) => piece?.type === "line_break";
  while (isEnd(said[0])) said.shift();
  while (isEnd(said.at(-1))) said.pop();
  return said;
}

const peopleIn = (said: readonly Inline[]): number =>
  new Set(said.flatMap((piece) => (piece.type === "mention" ? [piece.user_id] : []))).size;

const measures = new WeakMap<Node, Measure>();

/** The same for the same text, so that whoever draws it draws only when the text has changed. */
export function measureOf({ doc }: EditorState): Measure {
  const known = measures.get(doc);
  if (known !== undefined) return known;
  const said = saidIn(doc);
  const letters = lettersIn(said);
  const people = peopleIn(said);
  const isWithin = letters <= limits.comment_chars && people <= limits.comment_people;
  const measure = { said, letters, people, fits: saysSomething(said) && isWithin };
  measures.set(doc, measure);
  return measure;
}

const isEmpty = (doc: Node): boolean => doc.childCount === 1 && doc.firstChild?.childCount === 0;

const FOREIGN: readonly string[] = ["color", "comment", "math"];

/** A comment has neither a colour, nor a comment on it, nor a formula, whoever wrote it and with what. */
function withoutForeign(piece: Inline): Inline {
  if (piece.type !== "text") return piece;
  const marks = piece.marks.filter(({ type }) => !FOREIGN.includes(type));
  return { ...piece, marks };
}

/** The words that are kept for a place, if they are what this editor writes. */
function keptIn({ schema }: Editor, place: string): Node | null {
  const kept = keptCommentWords(place);
  if (kept === null) return null;
  try {
    const doc = schema.nodeFromJSON(kept);
    doc.check();
    return doc;
  } catch {
    // Another version of the app wrote them: they are written over with the next letter.
    return null;
  }
}

/** What the field begins with: the words that are kept for its place, or else the comment itself. */
function startOf(editor: Editor, { place, initial }: FieldOptions): Node {
  const line = contentOf(initial.map(withoutForeign));
  const begun: JSONContent = { type: "doc", content: [{ type: "line", content: line }] };
  return keptIn(editor, place) ?? editor.schema.nodeFromJSON(begun);
}

/** A phone has no Shift to hold: Enter ends a line there, and the button sends. */
const entersALine = (): boolean =>
  typeof window.matchMedia === "function" && window.matchMedia("(pointer: coarse)").matches;

/**
 * An address that was typed last is a link, as the space behind it would have made it one. The
 * caret may stand inside it: it is read up to the end of its word.
 */
function linkLastAddress(editor: Editor): void {
  const { state, view } = editor;
  const { empty, $from } = state.selection;
  if (!empty) return;
  const { parent, parentOffset, pos } = $from;
  const after = parent.textBetween(parentOffset, parent.content.size, NOT_TEXT, NOT_TEXT);
  const rest = /^[^\s\ufffc]*/u.exec(after)?.[0] ?? "";
  const typed = addressBefore(state, pos + rest.length);
  if (typed !== null) setLink(typed.range, typed.href)(state, (tr) => view.dispatch(tr));
}

/** Sends what the field says, if that may be sent. Tells whether it was. */
export function send(editor: Editor, to: Send): boolean {
  linkLastAddress(editor);
  const { said, fits } = measureOf(editor.state);
  if (fits) to(said, editor.getJSON());
  return fits;
}

interface KeysOptions {
  label: string;
  send: Send;
  close: () => void;
}

/**
 * The keys of the field: Enter sends, Shift Enter ends a line (the key of the line break itself),
 * Escape closes. A menu that is open takes Enter and Escape first: it comes before this.
 */
const Keys = Extension.create<KeysOptions>({
  name: "commentKeys",
  priority: 900,
  addOptions: () => ({ label: "", send: () => undefined, close: () => undefined }),
  addKeyboardShortcuts() {
    const { editor, options } = this;
    const sent = () => {
      // A word that an input method still composes is not sent half.
      if (!editor.view.composing) send(editor, options.send);
      return true;
    };
    return {
      Enter: () => (entersALine() ? editor.commands.setHardBreak() : sent()),
      "Mod-Enter": sent,
      Escape: () => {
        options.close();
        return true;
      },
    };
  },
  addProseMirrorPlugins() {
    const { label } = this.options;
    return [
      new Plugin({
        props: {
          attributes: ({ doc }): Record<string, string> => ({
            "aria-label": label,
            "aria-multiline": "true",
            "aria-placeholder": label,
            ...(isEmpty(doc) && { "data-empty": "" }),
          }),
        },
      }),
    ];
  },
});

function extensions({ label, pages, people, send, close }: FieldOptions): AnyExtension[] {
  return [
    ...commentSchema,
    ViewStays,
    BaseKeys,
    Undo,
    TypedLinks,
    Keys.configure({ label, send, close }),
    PageLinks.configure({
      pages,
      people: {
        find: people,
        // Names can come after the field has opened, as for a kept draft right after a reload.
        subscribe: (draw) => pages?.people?.subscribe(draw) ?? (() => undefined),
      },
    }),
    ...suggestions(pages),
  ];
}

/**
 * Opens a field for a comment in `element`: a small editor that is in no shared document. It keeps
 * its words for its place with every change, and whoever opened it closes it with `destroy`.
 */
export function openField(element: HTMLElement, options: FieldOptions): Editor {
  const editor = new Editor({
    element,
    extensions: extensions(options),
    // As for the text of a page: its own keys, and pasted Markdown stays the text it is.
    enableCoreExtensions: { keymap: false },
    enablePasteRules: false,
  });
  // Not a step that undo takes back: it is what the field begins with.
  const start = startOf(editor, options);
  editor.chain().setMeta("addToHistory", false).setContent(start, { emitUpdate: false }).run();
  editor.on("update", () => {
    const { place, page, thread, pages, people } = options;
    const names = { person: people, page: (id: PageId) => pages?.find(id)?.title ?? null };
    const text = plainLine(measureOf(editor.state).said, names);
    const words = isEmpty(editor.state.doc) ? null : editor.getJSON();
    keepCommentDraft({ place, page, thread, text }, words);
  });
  return editor;
}
