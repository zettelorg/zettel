import { expect, test, type Page } from "@playwright/test";

import {
  addPicture,
  blocks,
  copy,
  holdParts,
  lines,
  openAnother,
  openPage,
  paste,
  pasteCopied,
  pasteFile,
  shown,
} from "./blocks-page.ts";
import type { Row } from "./blocks-row.ts";

/**
 * After a paste the caret is where somebody would go on typing, whatever was pasted: an "X" typed
 * right after it goes behind the last pasted text, or into a line below what has none. Nothing of a
 * paste waits for a file of the editor that is fetched later, so every row is also run with those
 * held back.
 */
type Pasted =
  | "a block above text"
  | "a block above a picture"
  | "a block at the end"
  | "a picture of the page, as the last block"
  | "blocks of another page"
  | "text"
  | "lines of text"
  | "a file"
  | "a table"
  | "a picture alone";

/** Puts the caret at the end of the text of the block at `index`. */
async function endOf(page: Page, index: number): Promise<void> {
  await blocks(page).nth(index).locator(".blk-text").click();
  await page.keyboard.press("End");
}

/** Chooses the block with the caret, whole, and copies it. */
async function copyBlock(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await copy(page);
}

const TABLE = "<table><tr><th>a</th><th>b</th></tr><tr><td>c</td><td>d</td></tr></table>";

const PASTED: Record<Pasted, Omit<Row, "late">> = {
  "a block above text": {
    page: ["one", "two"],
    act: async (page) => {
      await copyBlock(page);
      await endOf(page, 0);
      await pasteCopied(page);
    },
    then: ["one", "twoX", "two"],
  },
  "a block above a picture": {
    page: ["one"],
    act: async (page) => {
      await page.keyboard.press("Enter");
      await addPicture(page);
      await endOf(page, 0);
      await copyBlock(page);
      await endOf(page, 0);
      await pasteCopied(page);
    },
    then: ["one", "oneX", "image:", ""],
  },
  "a block at the end": {
    page: ["one", "two"],
    act: async (page) => {
      await copyBlock(page);
      await endOf(page, 1);
      await pasteCopied(page);
    },
    then: ["one", "two", "twoX"],
  },
  // The picture is chosen from the line below it, and pasted into that line.
  "a picture of the page, as the last block": {
    page: ["one"],
    act: async (page) => {
      await page.keyboard.press("Enter");
      await addPicture(page);
      await page.keyboard.press("ArrowUp");
      await copy(page);
      await page.keyboard.press("ArrowDown");
      await pasteCopied(page);
    },
    then: ["one", "image:", "image:", "X"],
  },
  "blocks of another page": {
    page: ["# Head", "two"],
    act: async (page) => {
      // The first press marks the text of the block, the second all blocks.
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.press("ControlOrMeta+a");
      await copy(page);
      await openAnother(page);
      await pasteCopied(page);
    },
    then: ["heading:Head", "twoX"],
  },
  text: {
    page: ["one two"],
    act: async (page) => {
      for (let step = 0; step < 4; step++) await page.keyboard.press("ArrowLeft");
      await paste(page, "", " and");
    },
    then: ["one andX two"],
  },
  "lines of text": {
    page: ["one", ""],
    act: (page) => paste(page, "", "first\n\nsecond"),
    then: ["one", "first", "secondX"],
  },
  "a file": {
    page: ["one"],
    act: (page) => pasteFile(page, "notes.txt", "text/plain"),
    then: ["one", "file:", "X"],
  },
  "a table": {
    page: ["one", ""],
    act: (page) => paste(page, TABLE, "a\tb\nc\td"),
    then: async (page) => {
      const cells = page.locator(".ProseMirror table").locator("th, td");
      await expect(cells).toHaveText(["a", "b", "c", "dX"]);
      expect((await shown(page))[0]).toBe("one");
    },
  },
  // As a browser copies a picture: the file, and HTML that is that picture and nothing else.
  "a picture alone": {
    page: ["one"],
    act: (page) =>
      pasteFile(page, "dot.png", "image/png", '<img src="https://example.org/dot.png">'),
    then: ["one", "image:", "X"],
  },
};

async function run(page: Page, { page: typed, act, then }: Omit<Row, "late">): Promise<void> {
  await openPage(page);
  await lines(page, ...typed);
  await act(page);
  await page.keyboard.type("X");
  if (typeof then === "function") await then(page);
  else expect(await shown(page)).toEqual(then);
}

for (const [what, row] of Object.entries(PASTED)) {
  test(`after pasting ${what}, a letter goes where somebody would go on typing`, async ({
    page,
  }) => {
    await run(page, row);
  });

  test(`pasting ${what} is done at once, before the rest of the editor has come`, async ({
    page,
  }) => {
    const release = await holdParts(page);
    await run(page, row);
    const before = await shown(page);
    await release();
    expect(await shown(page)).toEqual(before);
  });
}
