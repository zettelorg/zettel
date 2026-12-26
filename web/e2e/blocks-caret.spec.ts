import { expect, test, type Page } from "@playwright/test";

import type { StepName } from "../src/editor/ui/stepNames.ts";
import {
  addPicture,
  blocks,
  dragBlock,
  fromBlockMenu,
  lines,
  markBack,
  menu,
  openPage,
  paste,
  refuseUploads,
  shown,
} from "./blocks-page.ts";

/**
 * After everything a person does to a page, the caret is where they would go on typing, and a letter
 * never writes over anything but marked text. One row for every step of `STEPS`: the page as it is
 * typed, what is done, and the page after an "X" typed right after it. A step without a row does not
 * compile.
 */
interface Row {
  page: readonly string[];
  act: (page: Page) => Promise<void>;
  /** What the page shows afterwards, or a look at it where the kinds and texts do not say enough. */
  then: readonly string[] | ((page: Page) => Promise<void>);
}

const picture = (page: Page) => page.locator('[data-block="image"]');
const bar = (page: Page) => page.getByRole("toolbar", { name: "Formatting" });
const firstLink = (page: Page) => blocks(page).first().locator("a");

/** A line, a picture below it that has arrived, and the caret in the empty line below both. */
async function withPicture(page: Page): Promise<void> {
  await page.keyboard.press("Enter");
  await expect((await addPicture(page)).getByRole("img")).toBeVisible();
}

const ROWS: Record<StepName, Row> = {
  block: {
    page: ["one", "/quote"],
    act: (page) => page.keyboard.press("Enter"),
    then: ["one", "quote:X"],
  },
  markdown: {
    page: ["one", "##"],
    act: (page) => page.keyboard.type(" "),
    then: ["one", "heading:X"],
  },
  addBelow: {
    page: ["one", "two"],
    act: async (page) => {
      await blocks(page).first().hover();
      await page.getByRole("button", { name: "Add a block below" }).click();
      await expect(menu(page)).toBeVisible();
      await page.keyboard.type("quote");
      await page.keyboard.press("Enter");
    },
    then: ["one", "quote:X", "two"],
  },
  turnInto: {
    page: ["one", "two words"],
    act: (page) => fromBlockMenu(page, "Turn into", "Quote"),
    then: ["one", "quote:two wordsX"],
  },
  blockColour: {
    page: ["/callout"],
    act: async (page) => {
      await page.keyboard.press("Enter");
      await page.keyboard.type("note");
      await fromBlockMenu(page, "Colour", "Rose");
    },
    then: ["callout:noteX"],
  },
  // Whole blocks are chosen afterwards, and a letter writes over none of them.
  duplicate: {
    page: ["one", "two"],
    act: async (page) => {
      await page.keyboard.press("Escape");
      await page.keyboard.press("ControlOrMeta+d");
    },
    then: ["one", "two", "two"],
  },
  moveUp: {
    page: ["one", "two"],
    act: (page) => page.keyboard.press("ControlOrMeta+Shift+ArrowUp"),
    then: ["twoX", "one"],
  },
  moveDown: {
    page: ["one", "two"],
    act: async (page) => {
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("ControlOrMeta+Shift+ArrowDown");
    },
    then: ["two", "oneX"],
  },
  indent: {
    page: ["one", "two"],
    act: (page) => page.keyboard.press("Tab"),
    then: ["one", "twoX"],
  },
  outdent: {
    page: ["one", "two"],
    act: async (page) => {
      await page.keyboard.press("Tab");
      await page.keyboard.press("Shift+Tab");
    },
    then: ["one", "twoX"],
  },
  // The caret goes to the end of the text above what is gone.
  delete: {
    page: ["one", "two", "three"],
    act: async (page) => {
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Delete");
    },
    then: ["oneX", "three"],
  },
  dragBlocks: {
    page: ["one", "two", "three"],
    act: (page) => dragBlock(page, 2, 0),
    then: ["three", "one", "two"],
  },
  tick: {
    page: ["[] milk"],
    act: (page) => page.getByRole("checkbox", { name: "Done" }).click(),
    then: async (page) => {
      expect(await shown(page)).toEqual(["todo:milkX"]);
      await expect(page.getByRole("checkbox", { name: "Done" })).toBeChecked();
    },
  },
  language: {
    page: ["```let a"],
    act: async (page) => {
      await page.getByRole("combobox", { name: "Language" }).click();
      await page.getByRole("option", { name: "Go", exact: true }).click();
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["codeBlock:let aX"]);
      await expect(page.getByRole("combobox", { name: "Language" })).toHaveText(/Go/);
    },
  },
  table: {
    page: ["/table"],
    act: async (page) => {
      await page.keyboard.press("Enter");
      await page.keyboard.type("a");
      await fromBlockMenu(page, "Table", "Add row below");
    },
    then: async (page) => {
      const cells = page.locator(".ProseMirror table").locator("th, td");
      await expect(cells).toHaveCount(12);
      await expect(cells.first()).toHaveText("aX");
    },
  },
  files: {
    page: ["one"],
    act: withPicture,
    then: async (page) => {
      expect(await shown(page)).toEqual(["one", "image:", "X"]);
      await expect(picture(page).getByRole("img")).toBeVisible();
    },
  },
  removeFile: {
    page: ["one"],
    act: async (page) => {
      await refuseUploads(page);
      await page.keyboard.press("Enter");
      await addPicture(page);
      await page.getByRole("button", { name: "Remove" }).click();
      await expect(picture(page)).toHaveCount(0);
    },
    then: ["one", "X"],
  },
  width: {
    page: ["one"],
    act: async (page) => {
      await withPicture(page);
      await picture(page).getByRole("img").hover();
      const handle = await picture(page).getByRole("slider", { name: "Width" }).boundingBox();
      if (!handle) throw new Error("The handle is not drawn");
      const [x, y] = [handle.x + handle.width / 2, handle.y + handle.height / 2];
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + 60, y, { steps: 4 });
      await page.mouse.up();
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["one", "image:", "X"]);
      await expect(picture(page)).toHaveAttribute("data-width", /\d+/);
    },
  },
  // The picture is chosen while it is described, and a letter does not write over a picture.
  description: {
    page: ["one"],
    act: async (page) => {
      await withPicture(page);
      await picture(page).getByRole("img").click();
      const field = picture(page).getByRole("textbox", { name: "Description" });
      await field.fill("A red dot");
      await field.press("Enter");
    },
    then: async (page) => {
      await expect(picture(page).getByRole("img", { name: "A red dot" })).toBeVisible();
      expect((await shown(page)).slice(0, 2)).toEqual(["one", "image:"]);
    },
  },
  pageLink: {
    page: ["see [["],
    act: async (page) => {
      await expect(page.getByRole("listbox", { name: "Pages" })).toBeVisible();
      await page.keyboard.press("Enter");
    },
    then: async (page) => {
      await expect(page.locator(".ProseMirror a.page-link")).toHaveCount(1);
      await expect(blocks(page).first()).toHaveText(/^see .+ X$/);
    },
  },
  // The page is made first: the letter is typed before its block arrives, and stays where it was.
  subpage: {
    page: ["one", "/sub"],
    act: (page) => page.keyboard.press("Enter"),
    then: async (page) => {
      await expect(page.locator('[data-block="pageBlock"]')).toHaveCount(1);
      // The block stands above the line or below it, as the line was empty or not when the page
      // was there. The letter is in a line of text either way, and nothing else has changed.
      const texts = await shown(page);
      expect(texts[0]).toBe("one");
      expect(texts.filter((line) => line !== "")).toHaveLength(3);
      expect(texts.filter((line) => line === "X")).toHaveLength(1);
    },
  },
  // Marked text stays marked, and is the one thing a letter writes over.
  mark: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await bar(page).getByRole("button", { name: "Bold" }).click();
    },
    then: ["some X"],
  },
  markKey: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await page.keyboard.press("ControlOrMeta+b");
    },
    then: ["some X"],
  },
  textColour: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await bar(page).getByRole("button", { name: "Colour" }).click();
      await page
        .getByRole("group", { name: "Text colour" })
        .getByRole("menuitem", { name: /Rose/ })
        .click();
    },
    then: ["some X"],
  },
  // Writing goes on behind a link, and is no part of it.
  link: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await page.keyboard.press("ControlOrMeta+k");
      await page.getByRole("textbox", { name: "Address" }).fill("example.org/docs");
      await page.keyboard.press("Enter");
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["some wordsX"]);
      await expect(firstLink(page)).toHaveText("words");
    },
  },
  typedLink: {
    page: ["see https://example.org/docs"],
    act: (page) => page.keyboard.type(" "),
    then: async (page) => {
      expect(await shown(page)).toEqual(["see https://example.org/docs X"]);
      await expect(firstLink(page)).toHaveText("https://example.org/docs");
    },
  },
  paste: {
    page: ["one", ""],
    act: async (page) => {
      await paste(page, "<h2>Head</h2><p>para</p>", "Head\npara");
    },
    then: ["one", "heading:Head", "paraX"],
  },
  pasteLink: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await paste(page, "", "https://example.org/docs");
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["some wordsX"]);
      await expect(firstLink(page)).toHaveText("words");
    },
  },
  cut: {
    page: ["some words"],
    act: async (page) => {
      await markBack(page, 5);
      await page.keyboard.press("ControlOrMeta+x");
    },
    then: ["some X"],
  },
  // What was dropped is marked, as after any drop, and the letter takes its place.
  dropText: {
    page: ["some words", "target"],
    act: async (page) => {
      // "words" is marked with the keyboard: a press right after a double click would be a third click.
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("End");
      await markBack(page, 5);
      const word = blocks(page).first().locator(".blk-text");
      const [from, to] = await Promise.all([word.boundingBox(), blocks(page).nth(1).boundingBox()]);
      if (!from || !to) throw new Error("The lines are not drawn");
      await page.mouse.move(from.x + 60, from.y + 13);
      await page.mouse.down();
      await page.mouse.move(from.x + 64, from.y + 20, { steps: 3 });
      // Into the middle of the other line, behind its fourth letter.
      await page.mouse.move(to.x + 30, to.y + 13, { steps: 6 });
      await page.mouse.up();
    },
    then: ["some ", "targXet"],
  },
};

for (const [step, { page: typed, act, then }] of Object.entries(ROWS)) {
  test(`after "${step}" a letter goes where somebody would go on typing`, async ({ page }) => {
    await openPage(page);
    await lines(page, ...typed);
    await act(page);
    await page.keyboard.type("X");
    if (typeof then === "function") await then(page);
    else expect(await shown(page)).toEqual(then);
  });
}

test("a letter never takes the place of a picture, whatever was deleted or pasted beside it", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "one", "two");
  await withPicture(page);
  await page.keyboard.type("last");
  const there = async () => {
    await page.keyboard.type("X");
    await expect(picture(page)).toHaveCount(1);
  };
  // "two" is chosen and deleted, by the key and by its menu; then a block is pasted beside the picture.
  await blocks(page).nth(1).locator(".blk-text").click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Delete");
  await there();
  await blocks(page).last().locator(".blk-text").click();
  await fromBlockMenu(page, "Delete");
  await there();
  await blocks(page).first().locator(".blk-text").click();
  await paste(page, "<p>pasted</p><hr>", "pasted");
  await there();
  await expect(page.locator('[data-block="divider"]')).toHaveCount(1);
  // Whole blocks are chosen with Escape: Enter with Shift is no way to delete them.
  await blocks(page).first().locator(".blk-text").click();
  await page.keyboard.press("Escape");
  const before = await shown(page);
  await page.keyboard.press("Shift+Enter");
  expect(await shown(page)).toEqual(before);
  await page.keyboard.press("Escape");
  // A picture that a click chose is left alone by it as well.
  await page.keyboard.press("ControlOrMeta+End");
  await picture(page).getByRole("img").click();
  await page.keyboard.press("Shift+Enter");
  await there();
});
