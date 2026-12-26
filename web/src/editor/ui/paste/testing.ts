import { act } from "@testing-library/react";
import { vi } from "vitest";

import { pasteHtml, pasteText } from "../../fuzz/client";
import { sharedFiles } from "../files/lazy";
import type { FileStore } from "../files/store";
import { caretAt, openPage, type OpenPage } from "../testing";
import * as cleanParts from "./clean";
import { type CleanParts, lazyCleaning, sharedCleaning } from "./lazy";
import { pastePlugin } from "./paste";

/** Gives an open page a way of its own to paste, in place of the one it was opened with. */
export function withPaste(
  page: OpenPage,
  files: FileStore | null = null,
  lazy = sharedFiles,
  cleaning = sharedCleaning,
): void {
  act(() => {
    page.editor.unregisterPlugin("pasteCleaning");
    page.editor.registerPlugin(pastePlugin(page.editor, files, lazy, cleaning));
  });
}

/**
 * A page that pastes as a page of the app does, with the caret at the start of its first block.
 * `lazy`: how it fetches what copies files, and `cleaning`: how it fetches what reads the HTML of
 * other programs, when the test is about that.
 */
export function openForPaste(
  lines: readonly string[] = [""],
  files: FileStore | null = null,
  lazy = sharedFiles,
  cleaning = sharedCleaning,
) {
  const page = openPage(lines);
  withPaste(page, files, lazy, cleaning);
  caretAt(page, [0, 0]);
  return page;
}

/** What a browser hands over with a paste or a drop. */
export interface Given {
  html?: string;
  text?: string;
  files?: File[];
}

const transfer = ({ html = "", text = "", files = [] }: Given) => {
  const kinds: Record<string, string> = { "text/html": html, "text/plain": text };
  return { files, getData: (type: string) => kinds[type] ?? "" };
};

/**
 * A paste as the browser sends it, which can be read while it happens and never after. jsdom has
 * no such event. Tells whether the page took it.
 */
export function pasteEvent({ editor }: OpenPage, given: Given): boolean {
  // ProseMirror makes one of its own for what is pasted without an event.
  vi.stubGlobal("ClipboardEvent", Event);
  const event = new Event("paste", { cancelable: true });
  Object.assign(event, { clipboardData: transfer(given) });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

/** A way to fetch what reads the HTML of other programs that the test ends when it wants to. */
export function slowCleaning() {
  const ends: { arrive: (parts: CleanParts) => void; fail: (error: unknown) => void }[] = [];
  const load = vi.fn(
    () =>
      new Promise<CleanParts>((arrive, fail) => {
        ends.push({ arrive, fail });
      }),
  );
  const end = (how: (last: (typeof ends)[number]) => void) =>
    act(async () => {
      const last = ends.pop();
      if (last) how(last);
      await Promise.resolve();
    });
  return {
    load,
    lazy: lazyCleaning(load),
    /** It has come. */
    arrive: () => end(({ arrive }) => arrive(cleanParts)),
    /** It could not be fetched, as without a connection. */
    fail: () => end(({ fail }) => fail(new TypeError("Failed to fetch"))),
  };
}

export function paste(page: OpenPage, html: string): void {
  act(() => {
    pasteHtml(page, html);
  });
}

export function pastePlain(page: OpenPage, text: string): void {
  act(() => {
    pasteText(page, text);
  });
}

/** The blocks of the page, each with the attributes that are asked for. */
export const attributes = ({ editor }: OpenPage, ...names: string[]): unknown[][] =>
  editor.state.doc.children.map((node) => names.map((name): unknown => node.attrs[name]));

/** The marks on each run of text of the block at `index`, as `"word:bold+italic"`. */
export function runs({ editor }: OpenPage, index: number): string[] {
  return editor.state.doc.child(index).children.map((node) => {
    const marks = node.marks.map((mark) => mark.type.name).toSorted();
    return marks.length === 0 ? (node.text ?? "") : `${node.text ?? ""}:${marks.join("+")}`;
  });
}

/** The address of the link on the text that reads `words`, anywhere on the page. */
export function linkOn({ editor }: OpenPage, words: string): unknown {
  let href: unknown = null;
  editor.state.doc.descendants((node) => {
    const link = node.text === words ? node.marks.find((mark) => mark.type.name === "link") : null;
    if (link) href = link.attrs["href"];
  });
  return href;
}
