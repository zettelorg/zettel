import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import * as Y from "yjs";

import type { ThreadId } from "@/api/types";
import { testId } from "@/test/ids";

import { openPage, openStored, type OpenPage } from "../testing";
import type { CommentedText, MarkedWords, ShownThreads, TextComments, WordsLook } from "./talk";

export const first = testId("ThreadId", 1);
export const second = testId("ThreadId", 2);

/** The comments beside a text: what they were asked, and what they say of the threads. */
export function talk(begins: Partial<ShownThreads> = {}) {
  const listeners = new Set<() => void>();
  let shown: ShownThreads = {
    mayWrite: true,
    lookOf: () => "open",
    doing: { is: "nothing" },
    ...begins,
  };
  const texts: CommentedText[] = [];
  const tell = (changes: Partial<ShownThreads>) => {
    shown = { ...shown, ...changes };
    act(() => listeners.forEach((listener) => listener()));
  };
  const written: MarkedWords[] = [];
  const comments: TextComments = {
    shown: () => shown,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    write: (words) => written.push(words),
    open: vi.fn(),
    attach: (text) => {
      texts.push(text);
      return () => texts.splice(texts.indexOf(text), 1);
    },
  };
  const text = () => {
    const [found] = texts;
    if (found === undefined) throw new Error("The text is not there");
    return found;
  };
  const words = () => {
    const last = written.at(-1);
    if (last === undefined) throw new Error("Nobody wants to comment");
    return last;
  };
  return { comments, tell, text, words, written, listeners };
}

/** A page with comments beside it, once what draws them has come, as it does a moment after the page. */
export async function open(lines: readonly string[], begins?: Partial<ShownThreads>) {
  const beside = talk(begins);
  const page = openPage(lines, { ui: [{ comments: beside.comments }] });
  await arrived();
  return { page, ...beside };
}

export const arrived = () =>
  act(async () => {
    await Promise.resolve();
  });

/** How the words of the threads look: those that are not named are like any others. */
export const looking =
  (looks: Readonly<Partial<Record<ThreadId, WordsLook>>>): ShownThreads["lookOf"] =>
  (thread) =>
    looks[thread] ?? "quiet";

/**
 * Puts the mark of a thread on letters of a line, as the server does: with a change of the shared
 * document that comes from there. What is drawn follows by itself.
 */
let servers = 500;
/** The page as a server has it, which nobody looks at. */
export const openPageOn = (page: Uint8Array) => openStored(page, { clientId: (servers += 1) });

export function mark({ editor, doc }: OpenPage, thread: ThreadId, from: number, to: number): void {
  const type = editor.schema.marks["comment"];
  if (type === undefined) throw new Error("There is no mark for comments");
  const server = openPageOn(Y.encodeStateAsUpdate(doc));
  act(() => {
    server.editor.view.dispatch(
      server.editor.state.tr.addMark(from, to, type.create({ threadId: thread })),
    );
    Y.applyUpdate(doc, Y.encodeStateAsUpdate(server.doc, Y.encodeStateVector(doc)), "server");
  });
}

/** Every highlight of a thread, as its letters. */
export const highlights = (thread: ThreadId) =>
  [...document.querySelectorAll(`[data-of="${thread}"]`)].map((one) => one.textContent);
export const words = (thread: ThreadId) =>
  document.querySelector<HTMLElement>(`[data-of="${thread}"]`);
export const bar = () => within(screen.getByRole("toolbar"));
export const comment = () => userEvent.click(bar().getByRole("button", { name: "Comment" }));

function lettersIn(text: Y.XmlText): string {
  const letters: string[] = [];
  for (let item = text._start; item !== null; item = item.right) {
    if (!item.deleted && item.content instanceof Y.ContentString) letters.push(item.content.str);
  }
  return letters.join("");
}

/** The letters between two places that were made for the server, as anybody else's document has them. */
export function lettersBetween({ doc }: OpenPage, start: string, end: string): string {
  const at = (hex: string) => {
    const bytes = Uint8Array.from(hex.match(/../g) ?? [], (two) => Number.parseInt(two, 16));
    return Y.createAbsolutePositionFromRelativePosition(Y.decodeRelativePosition(bytes), doc);
  };
  const [from, to] = [at(start), at(end)];
  if (!(from?.type instanceof Y.XmlText) || to?.type !== from.type) return "not one text";
  const letters = lettersIn(from.type);
  return letters.slice(from.index, to.index);
}

/** The line that a place is in, and how far into it. */
export function placeIn({ doc }: OpenPage, hex: string): [string, number] {
  const bytes = Uint8Array.from(hex.match(/../g) ?? [], (two) => Number.parseInt(two, 16));
  const at = Y.createAbsolutePositionFromRelativePosition(Y.decodeRelativePosition(bytes), doc);
  return at?.type instanceof Y.XmlText ? [lettersIn(at.type), at.index] : ["", -1];
}
