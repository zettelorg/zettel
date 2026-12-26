import type { Elsewhere, UnsavedWork } from "@/editor";

import { markWork, tabsWithWork } from "./work-mark";

/**
 * What the tabs of one browser tell each other: who is signed in from now on, that they are there,
 * and, when one of them is about to sign out, what the others have that is not saved.
 */

/** How long a tab has to say what it has. One that does not answer counts as having nothing. */
export const ANSWER_WITHIN_MS = 1000;
/** How long nothing has to be unsaved before the tab takes its mark away. */
export const UNMARK_AFTER_MS = 500;

const NOTHING: Elsewhere = { pages: 0, uploads: 0, silent: 0 };

type Message =
  /** Who the browser is signed in as from now on: an account's id, or `null` after a sign-out. */
  | { is: "person"; person: string | null }
  /** `hello`: a tab is there, and wants to know who else is. `here`: the answer. `bye`: it goes. */
  | { is: "roll"; tab: string; says: "hello" | "here" | "bye" }
  | { is: "ask"; tab: string; question: number }
  | { is: "answer"; tab: string; to: string; question: number; work: UnsavedWork };

/** This tab, among the others. */
const me = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;

let channel: BroadcastChannel | null = null;
/** The tabs that have said they are there, and have answered whenever they were asked. */
const others = new Set<string>();
let questions = 0;
/** Who takes the answers to each question that is still open. */
const open = new Map<number, (from: string, work: UnsavedWork) => void>();

const post = (message: Exclude<Message, { is: "person" }>): void => channel?.postMessage(message);

/**
 * Tells the app's other tabs. This one does not hear itself. It is said as every version of the app
 * has said it, since a tab may run an older one: by the person alone.
 */
export function announcePerson(person: string | null): void {
  channel?.postMessage({ person });
}

const text = (value: unknown): string | null => (typeof value === "string" ? value : null);
const count = (value: unknown): number =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0 ? value : 0;
const at = (value: unknown, key: string): unknown =>
  typeof value === "object" && value !== null
    ? Object.entries(value).find(([name]) => name === key)?.[1]
    : undefined;

const SAID = ["hello", "here", "bye"] as const;

function readRoll(data: unknown, tab: string): Message | null {
  const says = SAID.find((word) => word === at(data, "says"));
  return says === undefined ? null : { is: "roll", tab, says };
}

function readAnswer(data: unknown, tab: string): Message | null {
  const to = text(at(data, "to"));
  if (to === null) return null;
  const work = at(data, "work");
  return {
    is: "answer",
    tab,
    to,
    question: count(at(data, "question")),
    work: { pages: count(at(work, "pages")), uploads: count(at(work, "uploads")) },
  };
}

/** A tab may run another version of the app, so a message is read, not trusted. */
function readMessage(data: unknown): Message | null {
  const person = at(data, "person");
  if (person === null || typeof person === "string") return { is: "person", person };
  const tab = text(at(data, "tab"));
  if (tab === null) return null;
  switch (at(data, "is")) {
    case "roll":
      return readRoll(data, tab);
    case "ask":
      return { is: "ask", tab, question: count(at(data, "question")) };
    case "answer":
      return readAnswer(data, tab);
    default:
      return null;
  }
}

function rollCall({ tab, says }: Extract<Message, { is: "roll" }>): void {
  if (says === "bye") others.delete(tab);
  else others.add(tab);
  if (says === "hello") post({ is: "roll", tab: me, says: "here" });
}

export interface TabHandlers {
  /** Another tab says who the browser is signed in as from now on. */
  person: (person: string | null) => void;
  /** What this tab has that would be gone with a sign-out, for a tab that asks. */
  work: () => UnsavedWork;
  /** Calls back whenever that may have changed. Returns how to stop. */
  onWork: (listener: () => void) => () => void;
}

function hear(message: Message, on: TabHandlers): void {
  switch (message.is) {
    case "person":
      on.person(message.person);
      break;
    case "roll":
      rollCall(message);
      break;
    case "ask":
      others.add(message.tab);
      post({ is: "answer", tab: me, to: message.tab, question: message.question, work: on.work() });
      break;
    case "answer":
      others.add(message.tab);
      if (message.to === me) open.get(message.question)?.(message.tab, message.work);
      break;
  }
}

/**
 * Keeps the mark of this tab at what it has, for the tabs that ask while it cannot answer. The mark
 * is set with the first unsaved letter, and taken away only when nothing has been unsaved for half
 * a second: somebody who types has one mark for all of it, and not one for each letter, each of
 * which is told to all other tabs. A page that goes takes its mark with it, however it goes, and one
 * that comes back out of the browser's memory puts it back.
 */
function keepMarked(on: TabHandlers, signal: AbortSignal): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const has = () => {
    const { pages, uploads } = on.work();
    return pages + uploads > 0;
  };
  const rest = () => {
    clearTimeout(timer);
    timer = undefined;
  };
  const unmark = () => {
    rest();
    markWork(me, false);
  };
  const mark = () => {
    if (has()) {
      rest();
      markWork(me, true);
    } else timer ??= setTimeout(unmark, UNMARK_AFTER_MS);
  };
  window.addEventListener("pagehide", unmark, { signal });
  window.addEventListener("pageshow", mark, { signal });
  const stop = on.onWork(mark);
  mark();
  return () => {
    stop();
    unmark();
  };
}

/** Joins the other tabs until the result is called. */
export function joinTabs(on: TabHandlers): () => void {
  const joined = new BroadcastChannel("zettel");
  joined.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
    const message = readMessage(data);
    if (message !== null) hear(message, on);
  });
  channel = joined;
  const stop = new AbortController();
  const { signal } = stop;
  const hello = () => post({ is: "roll", tab: me, says: "hello" });
  // Also when it is shown again: a tab that slept may have been taken for gone meanwhile.
  window.addEventListener("pageshow", hello, { signal });
  document.addEventListener("visibilitychange", hello, { signal });
  window.addEventListener("pagehide", () => post({ is: "roll", tab: me, says: "bye" }), { signal });
  hello();
  const unmark = keepMarked(on, signal);
  return () => {
    unmark();
    stop.abort();
    joined.close();
    others.clear();
    if (channel === joined) channel = null;
  };
}

/**
 * Asks the other tabs what they have that is not saved, and answers with all of it together. Alone,
 * it answers at once. A tab that does not answer within a second is not waited for again until it
 * says that it is there. If such a tab has said, by its mark, that it has unsaved work, it counts
 * as `silent`: asleep or busy, with something that only the person can decide about.
 */
export async function askTabs(): Promise<Elsewhere> {
  const marked = await tabsWithWork(me);
  if (channel === null || (others.size === 0 && marked.size === 0)) return NOTHING;
  questions += 1;
  const question = questions;
  const awaited = new Set([...others, ...marked]);
  return new Promise((resolve) => {
    let all = NOTHING;
    const done = () => {
      clearTimeout(timer);
      open.delete(question);
      for (const tab of awaited) others.delete(tab);
      const silent = [...awaited].filter((tab) => marked.has(tab)).length;
      resolve({ ...all, silent });
    };
    const timer = setTimeout(done, ANSWER_WITHIN_MS);
    open.set(question, (from, work) => {
      if (!awaited.delete(from)) return;
      all = { ...all, pages: all.pages + work.pages, uploads: all.uploads + work.uploads };
      if (awaited.size === 0) done();
    });
    post({ is: "ask", tab: me, question });
  });
}
