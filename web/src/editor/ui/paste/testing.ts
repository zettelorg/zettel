import { act } from "@testing-library/react";

import { pasteHtml, pasteText } from "../../fuzz/client";
import { sharedFiles } from "../files/lazy";
import type { FileStore } from "../files/store";
import { caretAt, openPage, type OpenPage } from "../testing";
import { pastePlugin } from "./paste";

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
  act(() => {
    page.editor.registerPlugin(pastePlugin(page.editor, files, lazy));
  });
  caretAt(page, [0, 0]);
  return page;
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
