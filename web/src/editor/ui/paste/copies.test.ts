import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readBlocks } from "../../flat/model";
import { notedBlocks, notedPieces, piecesOf } from "../../fuzz/page";
import { storedPage } from "../../fuzz/seed";
import { caretAt, closePagesAfterEach, openStored, type OpenPage } from "../testing";
import { paste, pastePlain, withPaste } from "./testing";

closePagesAfterEach();

/** A page with a comment on some words and a mention, and those words and the mention selected. */
function openNoted(): OpenPage {
  const page = openStored(storedPage(notedBlocks));
  withPaste(page);
  caretAt(page, [0, 4], [0, 15]);
  return page;
}

const lines = ({ editor }: OpenPage): string[][] =>
  editor.state.doc.children.map((line) => piecesOf(line));

/** What the clipboard gets of the selection. */
function copied({ editor }: OpenPage) {
  const { dom, text } = editor.view.serializeForClipboard(editor.state.selection.content());
  return { html: dom.innerHTML, text };
}

/**
 * Drops the selection at an offset of a block, as the browser does at the end of a drag. jsdom lays
 * nothing out, so the place under the pointer is given.
 */
function drop(page: OpenPage, [block, offset]: [number, number], keys: { ctrlKey?: boolean } = {}) {
  const { view } = page.editor;
  const pos = (readBlocks(view.state.doc)[block]?.pos ?? 0) + 1 + offset;
  Object.assign(view, { posAtCoords: () => ({ pos, inside: -1 }) });
  view.dragging = { slice: view.state.selection.content(), move: true };
  const event = new Event("drop", { bubbles: true, cancelable: true });
  const dataTransfer = { files: [], types: [], getData: () => "" };
  Object.assign(event, { dataTransfer, clientX: 0, clientY: 0, ...keys });
  act(() => {
    view.dom.dispatchEvent(event);
  });
}

describe("what is copied on a page and pasted", () => {
  it("has no comment, and a mention of its own, as the app writes it to the clipboard", () => {
    const page = openNoted();
    const { html } = copied(page);
    expect(html).toContain("data-user-id");
    caretAt(page, [1, 5]);
    paste(page, html);
    const [original, below] = lines(page);
    expect(original).toEqual(notedPieces);
    expect(below?.slice(0, 3)).toEqual(["later", "eggs:bold", " with "]);
    expect(below?.[3]).toMatch(/^@[0-9a-z]{12}$/);
  });

  it("is only its words as plain text", () => {
    const page = openNoted();
    const { text } = copied(page);
    caretAt(page, [1, 5]);
    pastePlain(page, text);
    expect(lines(page)[0]).toEqual(notedPieces);
    expect(lines(page)[1]?.[0]).toBe("latereggs with ");
    expect(
      lines(page)
        .flat()
        .filter((piece) => piece.includes("comment")),
    ).toHaveLength(2);
  });
});

describe("words that are dragged to another place", () => {
  it("leave a copy there without the comment, when the key for a copy is held", () => {
    const page = openNoted();
    drop(page, [1, 5], { ctrlKey: true });
    const [original, below] = lines(page);
    expect(original).toEqual(notedPieces);
    expect(below?.slice(0, 3)).toEqual(["later", "eggs:bold", " with "]);
    expect(below?.[3]).toMatch(/^@[0-9a-z]{12}$/);
  });

  it("are the same words there, with their comment and the same mention", () => {
    const page = openNoted();
    drop(page, [1, 5]);
    expect(lines(page)).toEqual([
      ["buy "],
      ["later", "eggs:bold+comment", " with :comment", "@m1"],
    ]);
  });

  it("are a copy again in the paste after a drop that moved them", () => {
    const page = openNoted();
    const { html } = copied(page);
    drop(page, [1, 5]);
    caretAt(page, [0, 4]);
    paste(page, html);
    expect(lines(page)[0]?.slice(0, 2)).toEqual(["buy ", "eggs:bold"]);
    expect(lines(page)[0]?.[2]).toBe(" with ");
    expect(lines(page)[0]?.[3]).not.toBe("@m1");
  });
});
