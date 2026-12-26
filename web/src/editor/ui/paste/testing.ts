import { act } from "@testing-library/react";
import { vi } from "vitest";

import { pasteHtml, pasteText } from "../../fuzz/client";
import { sharedFiles } from "../files/lazy";
import type { FileStore } from "../files/store";
import { caretAt, openPage, type OpenPage } from "../testing";
import { pastePlugin } from "./paste";

/** Gives an open page a way of its own to paste, in place of the one it was opened with. */
export function withPaste(
  page: OpenPage,
  files: FileStore | null = null,
  lazy = sharedFiles,
): void {
  act(() => {
    page.editor.unregisterPlugin("pasteCleaning");
    page.editor.registerPlugin(pastePlugin(page.editor, files, lazy));
  });
}

/**
 * A page that pastes as a page of the app does, with the caret at the start of its first block.
 * `lazy`: how it fetches what copies files, when the test is about that.
 */
export function openForPaste(
  lines: readonly string[] = [""],
  files: FileStore | null = null,
  lazy = sharedFiles,
) {
  const page = openPage(lines);
  withPaste(page, files, lazy);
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
