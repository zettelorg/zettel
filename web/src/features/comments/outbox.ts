import { keptCommentWords, type WrittenWords } from "@/api/comment-drafts";
import type { DocAnchor, Inline, PageId } from "@/api/types";
import {
  type CommentedText,
  holdWork,
  type MarkedWords,
  onUnsavedWork,
  saveStateOf,
} from "@/editor";
import { onErase } from "@/lib/erasers";
import { showToast } from "@/ui";

/**
 * Every comment that somebody has sent and the server has not taken yet, from the press on until it has, whatever the
 * screen shows meanwhile. It lives as long as the tab: a panel that is closed, another thread and another page take
 * nothing from it. One that is about marked words waits here until the server has everything that was typed on
 * the page, because it has to know the letters.
 *
 * Its words are a kept draft all the while, and what is here says how that stands: it is on its way, or was
 * refused, and why. While one is here that is not refused the tab has unsaved work: the browser and the
 * sign-out ask before it is gone.
 */

/** The two ends of the words that a comment is about. */
export interface Between {
  start: DocAnchor;
  end: DocAnchor;
}

type Standing =
  /** For the page to be saved. */
  { is: "waiting" } | { is: "sending" } | { is: "refused"; why: string };

/** A comment that was sent, by the name under which its words are kept. */
export interface Posted {
  page: PageId;
  draft: string;
  said: Inline[];
  /** What was in the field then: its draft can say something else by now. */
  words: WrittenWords;
  /** The marked words that it is about, or `null` for one that is about none. */
  about: MarkedWords | null;
  standing: Standing;
}

interface Post extends Omit<Posted, "standing"> {
  /** What it says, for copying when somebody is about to lose it. */
  text: string;
  /**
   * Sends it. Resolves with why it was not taken, in words, or with `null` if there is nothing to say: the server
   * has it, or the person is asked to sign in.
   */
  go: (between: Between | null) => Promise<string | null>;
}

interface Entry {
  readonly post: Post;
  shown: Posted;
  /** Where its words were when their text was last on the screen. */
  last: Between | null;
}

const GONE =
  "These words are no longer in the text. Copy your comment, or mark other words for it.";
const NEVER_SAVED =
  "Your comment was not sent: the page has to be saved first, and it could not be. Copy your comment, or mark the words again.";
const LATER = "Your comment is sent as soon as the page is saved.";

const entries = new Map<string, Entry>();
const listeners = new Set<() => void>();
/** The texts that are on the screen. */
const texts = new Map<PageId, CommentedText>();
/** How many places show what becomes of a draft. */
const watched = new Map<string, number>();
let all: readonly Posted[] = [];
let stop: (() => void) | null = null;

function changed(): void {
  all = Array.from(entries.values(), ({ shown }) => shown);
  for (const listener of [...listeners]) listener();
}

function stand(entry: Entry, standing: Standing): void {
  const { page, draft, text } = entry.post;
  entry.shown = { ...entry.shown, standing };
  holdWork(draft, standing.is === "refused" ? null : { page, text });
  changed();
}

function drop(draft: string): void {
  if (!entries.delete(draft)) return;
  holdWork(draft, null);
  if (entries.size === 0) {
    stop?.();
    stop = null;
  }
  changed();
}

function refuse(entry: Entry, why: string): void {
  stand(entry, { is: "refused", why });
  // Nobody sees the field that it was sent from: it is said wherever they are.
  if (!watched.has(entry.post.draft)) showToast({ title: why, tone: "danger", timeout: 0 });
}

async function send(entry: Entry, between: Between | null): Promise<void> {
  stand(entry, { is: "sending" });
  const why = await entry.post.go(between);
  // Somebody else may be at this browser by now, or the same words were sent once more.
  if (entries.get(entry.post.draft) !== entry) return;
  if (why === null) drop(entry.post.draft);
  else refuse(entry, why);
}

/** Whether the server has all of a page, will have it, or never will. */
function savingOf(page: PageId): "done" | "going_on" | "over" {
  const save = saveStateOf(page);
  switch (save.is) {
    case "saved":
    case "cut_off":
      return "done";
    case "opening":
    case "saving":
    case "unsaved":
    case "signed_out":
      return "going_on";
    case "stopped":
      return save.unsent === null ? "done" : "over";
  }
}

const placesNow = ({ post, last }: Entry): Between | null => {
  const text = texts.get(post.page);
  return text && post.about ? text.placesOf(post.about) : last;
};

/** Sends what has waited long enough. */
function look(): void {
  for (const entry of [...entries.values()]) {
    if (entry.shown.standing.is !== "waiting") continue;
    const saving = savingOf(entry.post.page);
    if (saving === "going_on") continue;
    const between = saving === "done" ? placesNow(entry) : null;
    if (between !== null) void send(entry, between);
    else refuse(entry, saving === "done" ? GONE : NEVER_SAVED);
  }
}

function start(): void {
  if (stop !== null) return;
  // Not at once: whoever says that a page is saved is in the middle of what it does.
  const unsubscribe = onUnsavedWork(() => queueMicrotask(look));
  const forget = onErase(outbox.erase);
  stop = () => {
    unsubscribe();
    forget();
  };
}

export const outbox = {
  subscribe: (listener: () => void): (() => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },

  /** The same list until something of it changes. */
  all: (): readonly Posted[] => all,

  /** Sends a comment: at once, or as soon as the page is saved for one about words of it. */
  post: (post: Post): void => {
    start();
    const { text: _text, go: _go, ...shown } = post;
    const entry: Entry = { post, shown: { ...shown, standing: { is: "waiting" } }, last: null };
    entry.last = placesNow(entry);
    entries.set(post.draft, entry);
    if (post.about === null) void send(entry, null);
    else {
      stand(entry, { is: "waiting" });
      look();
    }
  },

  /** The person goes on writing in it. One that is on its way cannot be taken back. */
  takeBack: (draft: string): void => {
    if (entries.get(draft)?.shown.standing.is !== "sending") drop(draft);
  },

  /** The text of a page is on the screen, until the result is called. */
  textIs: (page: PageId, text: CommentedText): (() => void) => {
    texts.set(page, text);
    return () => {
      if (texts.get(page) !== text) return;
      for (const entry of entries.values()) {
        // The letters keep their places without an editor, and nobody writes here any more. If they are gone
        // by now they stay so.
        if (entry.post.page === page && entry.post.about !== null) entry.last = placesNow(entry);
      }
      texts.delete(page);
    };
  },

  /** What becomes of the draft is shown to the person, until the result is called. */
  watch: (draft: string): (() => void) => {
    watched.set(draft, (watched.get(draft) ?? 0) + 1);
    return () => {
      const left = (watched.get(draft) ?? 1) - 1;
      if (left > 0) watched.set(draft, left);
      else {
        watched.delete(draft);
        const isWaiting = entries.get(draft)?.shown.standing.is === "waiting";
        if (isWaiting) showToast({ title: LATER });
      }
    };
  },

  /** Somebody else is at this browser now. */
  erase: (): void => {
    for (const draft of [...entries.keys()]) drop(draft);
  },
};

/** Whether what is kept under the name of a comment is still what was sent, and not something that was typed since. */
export const isAsSent = ({ draft, words }: Posted): boolean =>
  JSON.stringify(keptCommentWords(draft)) === JSON.stringify(words);
