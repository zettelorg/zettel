import { expect, type Page } from "@playwright/test";

import type { StepName } from "../src/editor/ui/stepNames.ts";
import {
  addPicture,
  blocks,
  dragBlock,
  fromBlockMenu,
  markBack,
  menu,
  paste,
  pull,
  refuseUploads,
  shown,
} from "./blocks-page.ts";
import {
  beside,
  blockMenu,
  loading,
  marked,
  picture,
  type Row,
  withPicture,
} from "./blocks-row.ts";
import { HTML_ROWS } from "./blocks-rows-html.ts";

const bar = (page: Page) => page.getByRole("toolbar", { name: "Formatting" });
const firstLink = (page: Page) => blocks(page).first().locator("a");

export const ROWS: Record<StepName, Row> = {
  block: {
    page: ["one", "/quote"],
    late: "at once",
    act: (page) => page.keyboard.press("Enter"),
    then: ["one", "quote:X"],
  },
  markdown: {
    page: ["one", "##"],
    late: "at once",
    act: (page) => page.keyboard.type(" "),
    then: ["one", "heading:X"],
  },
  addBelow: {
    page: ["one", "two"],
    late: beside("Add a block below"),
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
    late: blockMenu(),
    act: (page) => fromBlockMenu(page, "Turn into", "Quote"),
    then: ["one", "quote:two wordsX"],
  },
  blockColour: {
    page: ["/callout"],
    late: blockMenu(async (page) => {
      await page.keyboard.press("Enter");
      await page.keyboard.type("note");
    }),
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
    late: "at once",
    act: async (page) => {
      await page.keyboard.press("Escape");
      await page.keyboard.press("ControlOrMeta+d");
    },
    then: ["one", "two", "two"],
  },
  moveUp: {
    page: ["one", "two"],
    late: "at once",
    act: (page) => page.keyboard.press("ControlOrMeta+Shift+ArrowUp"),
    then: ["twoX", "one"],
  },
  moveDown: {
    page: ["one", "two"],
    late: "at once",
    act: async (page) => {
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("ControlOrMeta+Shift+ArrowDown");
    },
    then: ["two", "oneX"],
  },
  indent: {
    page: ["one", "two"],
    late: "at once",
    act: (page) => page.keyboard.press("Tab"),
    then: ["one", "twoX"],
  },
  outdent: {
    page: ["one", "two"],
    late: "at once",
    act: async (page) => {
      await page.keyboard.press("Tab");
      await page.keyboard.press("Shift+Tab");
    },
    then: ["one", "twoX"],
  },
  // The caret goes to the end of the text above what is gone.
  delete: {
    page: ["one", "two", "three"],
    late: "at once",
    act: async (page) => {
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Delete");
    },
    then: ["oneX", "three"],
  },
  dragBlocks: {
    page: ["one", "two", "three"],
    late: beside("Block actions"),
    act: (page) => dragBlock(page, 2, 0),
    then: ["three", "one", "two"],
  },
  tick: {
    page: ["[] milk"],
    late: "at once",
    act: (page) => page.getByRole("checkbox", { name: "Done" }).click(),
    then: async (page) => {
      expect(await shown(page)).toEqual(["todo:milkX"]);
      await expect(page.getByRole("checkbox", { name: "Done" })).toBeChecked();
    },
  },
  longLines: {
    page: ["```let a"],
    late: {
      begin: (page) => expect(page.getByRole("button", { name: "Wrap lines" })).toHaveCount(0),
      meanwhile: (page) => page.locator('[data-block="codeBlock"] code'),
      arrived: (page) => expect(page.getByRole("button", { name: "Wrap lines" })).toBeVisible(),
    },
    act: (page) => page.getByRole("button", { name: "Wrap lines" }).click(),
    then: async (page) => {
      expect(await shown(page)).toEqual(["codeBlock:let aX"]);
      await expect(page.getByRole("button", { name: "Wrap lines", pressed: true })).toBeVisible();
    },
  },
  language: {
    page: ["```let a"],
    // Code is typed at once. What stands above it, which no key waits for, is drawn when it has come.
    late: {
      begin: (page) => expect(page.getByRole("combobox", { name: "Language" })).toHaveCount(0),
      meanwhile: (page) => page.locator('[data-block="codeBlock"] code'),
      arrived: (page) => expect(page.getByRole("combobox", { name: "Language" })).toBeVisible(),
    },
    act: async (page) => {
      await page.getByRole("combobox", { name: "Language" }).click();
      await page.getByRole("option", { name: "Go", exact: true }).click();
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["codeBlock:let aX"]);
      await expect(page.getByRole("combobox", { name: "Language" })).toHaveText(/Go/);
    },
  },
  ...HTML_ROWS,
  table: {
    page: ["/table"],
    late: blockMenu(async (page) => {
      await page.keyboard.press("Enter");
      await page.keyboard.type("a");
    }),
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
    late: {
      begin: async (page) => {
        await page.keyboard.press("Enter");
        await addPicture(page);
      },
      meanwhile: picture,
      arrived: (page) => expect(picture(page).getByRole("img")).toBeVisible(),
    },
    act: withPicture,
    then: async (page) => {
      expect(await shown(page)).toEqual(["one", "image:", "X"]);
      await expect(picture(page).getByRole("img")).toBeVisible();
    },
  },
  removeFile: {
    page: ["one"],
    late: "drawn later",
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
    late: "drawn later",
    act: async (page) => {
      await withPicture(page);
      await picture(page).getByRole("img").hover();
      await pull(page, picture(page).getByRole("slider", { name: "Width" }), { x: 60 });
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["one", "image:", "X"]);
      await expect(picture(page)).toHaveAttribute("data-width", /\d+/);
    },
  },
  align: {
    page: ["one"],
    late: "drawn later",
    act: async (page) => {
      await withPicture(page);
      await picture(page).getByRole("img").hover();
      await picture(page).getByRole("button", { name: "Centre" }).click();
    },
    then: async (page) => {
      expect(await shown(page)).toEqual(["one", "image:", "X"]);
      await expect(picture(page)).toHaveAttribute("data-align", "center");
    },
  },
  // The picture is chosen while it is described, and a letter does not write over a picture.
  description: {
    page: ["one"],
    late: "drawn later",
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
    late: "at once",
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
    late: "at once",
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
    late: marked,
    act: async (page) => {
      await markBack(page, 5);
      await bar(page).getByRole("button", { name: "Bold" }).click();
    },
    then: ["some X"],
  },
  markKey: {
    page: ["some words"],
    late: "at once",
    act: async (page) => {
      await markBack(page, 5);
      await page.keyboard.press("ControlOrMeta+b");
    },
    then: ["some X"],
  },
  textColour: {
    page: ["some words"],
    late: marked,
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
    late: {
      begin: async (page) => {
        await markBack(page, 5);
        await page.keyboard.press("ControlOrMeta+k");
      },
      meanwhile: loading,
      leave: (page) => page.keyboard.press("Escape"),
    },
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
    late: "at once",
    act: (page) => page.keyboard.type(" "),
    then: async (page) => {
      expect(await shown(page)).toEqual(["see https://example.org/docs X"]);
      await expect(firstLink(page)).toHaveText("https://example.org/docs");
    },
  },
  paste: {
    page: ["one", ""],
    late: "at once",
    act: async (page) => {
      await paste(page, "<h2>Head</h2><p>para</p>", "Head\npara");
    },
    then: ["one", "heading:Head", "paraX"],
  },
  pasteLink: {
    page: ["some words"],
    late: "at once",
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
    late: "at once",
    act: async (page) => {
      await markBack(page, 5);
      await page.keyboard.press("ControlOrMeta+x");
    },
    then: ["some X"],
  },
  // What was dropped is marked, as after any drop, and the letter takes its place.
  dropText: {
    page: ["some words", "target"],
    late: "at once",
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
