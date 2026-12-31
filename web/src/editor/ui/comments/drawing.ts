import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { parseId } from "@/api/boundary";
import type { ThreadId } from "@/api/types";

import { placeOfLetters } from "../../collab/followed";
import { guardOf } from "../../collab/guardOf";
import { causedByYjs } from "../../schema/origin";
import type { Drawing } from "../drawnLater";
import type { Range } from "../kept";
import { putBeside } from "./beside";
import type { Doing, MarkedWords, TextComments, WordsLook } from "./talk";
import { commentedText, nextThread, threadsAtCaret, threadsOn, writeOnWords } from "./words";

/** Says of a decoration that it is a highlight. */
const HIGHLIGHT = { is: "highlight" };
/** The same of the words that a comment is being written about. */
const ABOUT = { is: "about" };

/** What a highlight is drawn with, by how the words of its thread look. */
const looks: Record<WordsLook, Record<string, string> | null> = {
  quiet: null,
  open: { class: "commented", role: "mark" },
  read: { class: "commented", role: "mark", "data-read": "" },
};

/** A stretch of the text of one block that has the mark of a thread, counted from its beginning. */
interface Marked extends Range {
  thread: ThreadId;
}

const NONE: readonly Marked[] = [];

/** What was read of each block. One that nobody has changed is the same node, and is not read again. */
const read = new WeakMap<Node, readonly Marked[]>();

function markedIn(block: Node): readonly Marked[] {
  const known = read.get(block);
  if (known !== undefined) return known;
  const found: Marked[] = [];
  block.descendants((node, pos) => {
    if (!node.isText) return;
    for (const thread of threadsOn(node)) {
      found.push({ thread, from: pos + 1, to: pos + 1 + node.nodeSize });
    }
  });
  const marked = found.length === 0 ? NONE : found;
  read.set(block, marked);
  return marked;
}

/**
 * The highlights on the text of a block. **Each belongs to one thread, which this person can read
 * and which is open or being read**: where threads lie over each other there is one for each of them.
 * Whoever may only read the page has no caret in it: the words can take the focus themselves then.
 */
function highlightsOn(block: Node, pos: number, comments: TextComments, isEditable: boolean) {
  const { lookOf } = comments.shown();
  return markedIn(block).flatMap(({ thread, from, to }) => {
    const look = looks[lookOf(thread)];
    if (look === null) return [];
    // An element of its own: without a name for it, ProseMirror makes one of all that lie here.
    const attrs = {
      ...look,
      nodeName: "span",
      "data-of": thread,
      ...(!isEditable && { tabindex: "-1" }),
    };
    return [Decoration.inline(pos + from, pos + to, attrs, HIGHLIGHT)];
  });
}

/** The words that a comment is being written about, if there are any. */
function wordsOf(doing: Doing): MarkedWords | null {
  switch (doing.is) {
    case "nothing":
    case "reading":
      return null;
    case "writing":
      return doing.words;
  }
}

function drawAll(state: EditorState, comments: TextComments, isEditable: boolean): DecorationSet {
  const { doc } = state;
  const found: Decoration[] = [];
  doc.forEach((block, pos) => {
    if (markedIn(block) !== NONE) found.push(...highlightsOn(block, pos, comments, isEditable));
  });
  const about = aboutNow(state, comments);
  if (about) found.push(Decoration.inline(about.from, about.to, { class: "commented-now" }, ABOUT));
  return DecorationSet.create(doc, found);
}

/** Where the words are now that a comment is being written about. */
function aboutNow(state: EditorState, comments: TextComments): Range | null {
  const words = wordsOf(comments.shown().doing);
  return words && placeOfLetters(state, words.letters);
}

/** Whether those words, and no others, are drawn as such. */
function isAboutRight(state: EditorState, comments: TextComments, now: DecorationSet): boolean {
  const about = aboutNow(state, comments);
  const [drawn] = now.find(undefined, undefined, (spec) => spec === ABOUT);
  return drawn?.from === about?.from && drawn?.to === about?.to;
}

/** Calls back for the blocks between the first and the last that are other ones than before. */
function forEachChanged(before: Node, doc: Node, act: (block: Node, pos: number) => void): void {
  const [old, now] = [before.children, doc.children];
  const shared = Math.min(old.length, now.length);
  let first = 0;
  while (first < shared && old[first] === now[first]) first += 1;
  let kept = 0;
  while (kept < shared - first && old[old.length - 1 - kept] === now[now.length - 1 - kept])
    kept += 1;
  let pos = 0;
  now.forEach((block, index) => {
    if (index >= first && index < now.length - kept) act(block, pos);
    pos += block.nodeSize;
  });
}

/**
 * After a change that was made here: what is drawn moves with its text, and the highlights of each
 * block that is another one now are drawn anew. A whole block and no less: what somebody types can
 * cut the pieces of its line in other places than before, so a highlight that is there may lie over
 * several of them.
 */
function followed(
  { mapping, doc, before }: Transaction,
  was: DecorationSet,
  comments: TextComments,
  isEditable: boolean,
): DecorationSet {
  let now = was.map(mapping, doc);
  forEachChanged(before, doc, (block, pos) => {
    const gone = now
      .find(pos, pos + block.nodeSize, (spec) => spec === HIGHLIGHT)
      .filter(({ from, to }) => from < pos + block.nodeSize && to > pos);
    now = now.remove(gone).add(doc, highlightsOn(block, pos, comments, isEditable));
  });
  return now;
}

/** The threads on what was pressed, the innermost first. */
function threadsAt(target: EventTarget | null, text: HTMLElement): ThreadId[] {
  const threads: ThreadId[] = [];
  for (
    let at = target instanceof Element ? target.closest<HTMLElement>("[data-thread-id]") : null;
    at !== null && text.contains(at);
    at = at.parentElement?.closest<HTMLElement>("[data-thread-id]") ?? null
  ) {
    const thread = parseId("ThreadId", at.dataset["threadId"]);
    if (thread !== null) threads.push(thread);
  }
  return threads;
}

/** A press that was meant for a link opens the link and no thread. */
function isForLink(event: MouseEvent, editor: Editor): boolean {
  if (event.ctrlKey || event.metaKey) return true;
  return (
    !editor.isEditable && event.target instanceof Element && event.target.closest("a") !== null
  );
}

/** Ctrl or ⌘, Alt and M. With Alt some keyboards make another letter, and AltGr is no Alt. */
const isCommentKey = (event: KeyboardEvent): boolean =>
  (event.key.toLowerCase() === "m" || event.code === "KeyM") &&
  event.altKey &&
  (event.ctrlKey || event.metaKey) &&
  !event.getModifierState("AltGraph");

/**
 * Whether what is pressed is for the text. One that may only be read never has the keyboard:
 * whoever moves through it with the caret of the browser marks words there all the same.
 */
function isInText({ view, isEditable }: Editor): boolean {
  if (isEditable) return view.hasFocus();
  return view.dom.contains(window.getSelection()?.anchorNode ?? null);
}

/** The key: a comment on what is marked, or else the thread at the caret. */
function onKey(event: KeyboardEvent, editor: Editor, comments: TextComments): void {
  if (!isCommentKey(event) || event.defaultPrevented || !isInText(editor)) return;
  if (!writeOnWords(editor, comments)) {
    const thread = nextThread(threadsAtCaret(editor.state), comments.shown());
    if (thread === null) return;
    comments.open(thread, "key");
  }
  event.preventDefault();
}

/** A press on commented words opens their thread, and the caret goes there too. A drag marks text. */
function onClick(event: MouseEvent, editor: Editor, comments: TextComments): void {
  if (isForLink(event, editor) || !editor.state.selection.empty) return;
  const thread = nextThread(threadsAt(event.target, editor.view.dom), comments.shown());
  if (thread !== null) comments.open(thread, "press");
}

/**
 * The comments on words of the page: the words stand out while their thread is open, a press on
 * them opens it, and the bar over marked text or a key begins one. Whether a thread is open the text
 * does not know: it follows what the comments say, and nothing is written into the page for it.
 */
export function commentDrawing(editor: Editor, comments: TextComments): Drawing {
  return {
    draw: (state, was) => {
      // What is typed here is in the shared document a moment later, so the places are counted. What
      // others write replaces whole blocks, and everything is looked up by its letters and marks.
      if (!was || causedByYjs([was.tr])) return drawAll(state, comments, editor.isEditable);
      if (!was.tr.docChanged) return was.now;
      return followed(was.tr, was.now, comments, editor.isEditable);
    },
    // An edit that writes the words again takes them away and puts them somewhere: where, the page
    // knows once it has been written into the document.
    isRight: (state, now) => isAboutRight(state, comments, now),
    begin: (again, check) => {
      putBeside(editor, comments);
      const { dom } = editor.view;
      const pressed = (event: KeyboardEvent) => onKey(event, editor, comments);
      const clicked = (event: MouseEvent) => onClick(event, editor, comments);
      document.addEventListener("keydown", pressed);
      dom.addEventListener("click", clicked);
      const ends = [
        comments.attach(commentedText(editor, again)),
        comments.subscribe(again),
        // A change of others is drawn before it is known which text of it is a copy of which.
        guardOf(editor.state)?.onSettled(check) ?? (() => undefined),
        () => document.removeEventListener("keydown", pressed),
        () => dom.removeEventListener("click", clicked),
      ];
      return () => ends.forEach((end) => end());
    },
  };
}
