import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { parseId } from "@/api/boundary";
import type { ThreadId } from "@/api/types";

import { causedByYjs } from "../../schema/origin";
import type { Drawing } from "../drawnLater";
import { rangeOf } from "../kept";
import { putBeside } from "./beside";
import type { Doing, MarkedWords, TextComments, WordsLook } from "./talk";
import { commentedText, nextThread, threadsAtCaret, threadsOn, writeOnWords } from "./words";

/** Says of a decoration that it is a highlight. */
const HIGHLIGHT = { is: "highlight" };

/** What a highlight is drawn with, by how the words of its thread look. */
const looks: Record<WordsLook, Record<string, string> | null> = {
  quiet: null,
  open: { class: "commented", role: "mark" },
  read: { class: "commented", role: "mark", "data-read": "" },
};

/**
 * The highlights on a piece of a line. **Each belongs to one thread, which this person can read and
 * which is open or being read**: where threads lie over each other there is one for each of them.
 * Whoever may only read the page has no caret in it: the words can take the focus themselves then.
 */
function highlightsOn(node: Node, pos: number, comments: TextComments, isEditable: boolean) {
  const { lookOf } = comments.shown();
  return threadsOn(node).flatMap((thread) => {
    const look = looks[lookOf(thread)];
    if (look === null) return [];
    // An element of its own: without a name for it, ProseMirror makes one of all that lie here.
    const attrs = {
      ...look,
      nodeName: "span",
      "data-of": thread,
      ...(!isEditable && { tabindex: "-1" }),
    };
    return [Decoration.inline(pos, pos + node.nodeSize, attrs, HIGHLIGHT)];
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

function drawAll(state: EditorState, comments: TextComments, editor: Editor): DecorationSet {
  const { doc } = state;
  const found: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (node.isText) found.push(...highlightsOn(node, pos, comments, editor.isEditable));
  });
  const about = rangeOf(state, wordsOf(comments.shown().doing)?.kept ?? null);
  if (about) found.push(Decoration.inline(about.from, about.to, { class: "commented-now" }));
  return DecorationSet.create(doc, found);
}

/**
 * After a change that was made here: what is drawn moves with its text, and the highlights are read
 * again where something was written, such as a block that was moved with its comments.
 */
function followed(
  { mapping, doc }: Transaction,
  was: DecorationSet,
  comments: TextComments,
  isEditable: boolean,
): DecorationSet {
  let now = was.map(mapping, doc);
  mapping.maps.forEach((map, index) => {
    const later = mapping.slice(index + 1);
    map.forEach((_oldStart, _oldEnd, start, end) => {
      const [from, to] = [later.map(start, -1), later.map(end, 1)];
      doc.nodesBetween(from, to, (node, pos) => {
        if (!node.isText) return;
        const end = pos + node.nodeSize;
        // It also finds those that only touch the piece, which are of its neighbours.
        const old = now
          .find(pos, end, (spec) => spec === HIGHLIGHT)
          .filter((one) => one.from < end && one.to > pos);
        now = now.remove(old).add(doc, highlightsOn(node, pos, comments, isEditable));
      });
    });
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
      if (!was || causedByYjs([was.tr])) return drawAll(state, comments, editor);
      return followed(was.tr, was.now, comments, editor.isEditable);
    },
    begin: (again) => {
      putBeside(editor, comments);
      const { dom } = editor.view;
      const pressed = (event: KeyboardEvent) => onKey(event, editor, comments);
      const clicked = (event: MouseEvent) => onClick(event, editor, comments);
      document.addEventListener("keydown", pressed);
      dom.addEventListener("click", clicked);
      const ends = [
        comments.attach(commentedText(editor, again)),
        comments.subscribe(again),
        () => document.removeEventListener("keydown", pressed),
        () => dom.removeEventListener("click", clicked),
      ];
      return () => ends.forEach((end) => end());
    },
  };
}
