import { expect, test, type Page } from "@playwright/test";

import { paste } from "./blocks-clipboard.ts";
import { blocks, lines, openPage, openSame, shown } from "./blocks-page.ts";

/** Where a letter lands that is typed at once after a key or a click that moves the caret. */

const LINE = "one two three";

/** Milliseconds between the key and the letter: a script, and people from the fastest on. */
const PAUSES = [0, 20, 50, 100, 200];

/** Where each key, or none, leads from behind "one t". `null` is another line, of which only that is asked. */
const KEYS: readonly (readonly [key: string, line: string | null])[] = [
  ["", "one tZwo three"],
  ["Home", `Z${LINE}`],
  ["End", `${LINE}Z`],
  ["ArrowLeft", "one Ztwo three"],
  ["ArrowRight", "one twZo three"],
  ["ControlOrMeta+ArrowLeft", "one Ztwo three"],
  ["ControlOrMeta+ArrowRight", "one twoZ three"],
  ["ArrowDown", null],
  ["PageDown", null],
];

const text = (page: Page, line: number) => blocks(page).nth(line).locator(".blk-text");

/** Clicks behind "one t", in a page that has not got the focus yet. */
async function clickInto(page: Page, line: number): Promise<void> {
  await page.evaluate("document.activeElement?.blur()");
  const x: unknown = await page.evaluate(`(() => {
    const line = document.querySelectorAll(".ProseMirror > .blk")[${line}];
    const text = document.createTreeWalker(line.querySelector(".blk-text"), 4).nextNode();
    const range = document.createRange();
    range.setStart(text, 0);
    range.setEnd(text, 5);
    return range.getBoundingClientRect().right - line.querySelector(".blk-text").getBoundingClientRect().x;
  })()`);
  await text(page, line).click({ position: { x: Number(x), y: 10 } });
}

/** Presses each key, types after each pause, and takes that back. Returns what landed elsewhere. */
async function misplaced(page: Page, line: number): Promise<string[]> {
  const wrong: string[] = [];
  for (const pause of PAUSES) {
    for (const [key, expected] of KEYS) {
      await clickInto(page, line);
      if (key !== "") await page.keyboard.press(key);
      if (pause > 0) await page.waitForTimeout(pause);
      await page.keyboard.type("Z");
      const now = await text(page, line).textContent();
      if (now !== (expected ?? LINE)) wrong.push(`${key}, ${pause} ms: ${now ?? ""}`);
      await page.keyboard.press("Backspace");
      await expect(text(page, line)).toHaveText(LINE);
    }
  }
  return wrong;
}

test.describe("a letter lands where a key has just put the caret", () => {
  test.slow();

  test("in the first line of a short page and in the next one", async ({ page }) => {
    await openPage(page);
    await lines(page, LINE, LINE, "end");
    expect(await misplaced(page, 0)).toEqual([]);
    expect(await misplaced(page, 1)).toEqual([]);
  });

  test("after a letter that was typed right behind a click", async ({ page }) => {
    await openPage(page);
    await lines(page, LINE, "end");
    for (const pause of PAUSES) {
      for (const [key, expected] of [
        ["Home", "Zone tYwo three"],
        ["End", "one tYwo threeZ"],
      ] as const) {
        await clickInto(page, 0);
        await page.keyboard.type("Y");
        await page.keyboard.press(key);
        if (pause > 0) await page.waitForTimeout(pause);
        await page.keyboard.type("Z");
        await expect(text(page, 0), `${key}, ${pause} ms`).toHaveText(expected);
        await page.keyboard.press("Backspace");
        await clickInto(page, 0);
        await page.keyboard.press("Delete");
        await expect(text(page, 0)).toHaveText(LINE);
      }
    }
  });

  test("in a long page", async ({ page }) => {
    await openPage(page);
    const all = Array.from({ length: 1500 }, () => LINE);
    await paste(page, all.map((line) => `<p>${line}</p>`).join(""), all.join("\n"));
    await expect(blocks(page).nth(1400)).toBeAttached();
    expect(await misplaced(page, 0)).toEqual([]);
  });

  test("although something is drawn between the key and the letter", async ({ page }) => {
    await openPage(page);
    await lines(page, LINE, "end");
    await clickInto(page, 0);
    // The browser moves the caret as for the key, and tells the page a moment later. Before that the page is
    // drawn, as when the caret of somebody else moves.
    const isDrawn = await page.evaluate(`(() => {
      const { view, state } = document.querySelector('[aria-label="Page text"]').editor;
      let draws = 0;
      view.setProps({ attributes: () => ({ "data-draws": String(draws) }) });
      getSelection().modify("move", "backward", "word");
      draws += 1;
      view.dispatch(view.state.tr.setMeta("drawn", true));
      return view.dom.dataset.draws === "1" && state.doc === view.state.doc;
    })()`);
    expect(isDrawn).toBe(true);
    await page.keyboard.type("Z");
    await expect(text(page, 0)).toHaveText("one Ztwo three");
  });

  test("while somebody else is typing", async ({ page }) => {
    await openPage(page, "typing");
    await lines(page, LINE, LINE, "end");
    const other = await openSame(page, "typing");
    await expect(text(other, 2)).toHaveText("end");
    await text(other, 2).click();
    await page.bringToFront();
    const typing = { isOver: false };
    const typed = (async () => {
      while (!typing.isOver) await other.keyboard.type("words and more words ");
    })();
    const wrong = await misplaced(page, 1);
    typing.isOver = true;
    await typed;
    expect(wrong).toEqual([]);
  });
});

test("everything that was undone can be redone by its key, also after a click", async ({
  page,
}) => {
  await openPage(page);
  const words = async () => (await shown(page)).join("");
  for (const back of ["at once", "after a click"]) {
    await page.keyboard.type("milk");
    await expect.poll(() => shown(page)).toEqual(["milk"]);
    for (let step = 0; step < 3; step++) await page.keyboard.press("ControlOrMeta+z");
    await expect.poll(words).toBe("");
    if (back !== "at once") await page.getByRole("textbox", { name: "Page text" }).click();
    await page.keyboard.press("ControlOrMeta+Shift+z");
    await expect.poll(() => shown(page), back).toEqual(["milk"]);
    await page.keyboard.press("ControlOrMeta+z");
    await expect.poll(words).toBe("");
  }
});
