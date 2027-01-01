import { expect, type Locator, type Page, test } from "@playwright/test";

import { panel } from "./support/comments.ts";
import { cellOf, makeDatabase, rowOf, table } from "./support/databases.ts";
import { pageAddress, teamSpace } from "./support/pages.ts";
import { type Deed, DEEDS } from "./view-stays-deeds.ts";
import {
  arrive,
  block,
  caretAtTop,
  COMMENTED,
  goTo,
  joinAsReader,
  kindOf,
  longPage,
  movesDuring,
  onPhone,
  press,
  quote,
  read,
  text,
  TWO_FRAMES,
} from "./view-stays-page.ts";

/**
 * **The view moves only when somebody asked for that.** Each engine gives the focus and keeps its caret in its own way,
 * so these run in each: `view-stays.spec.ts`, `…-firefox` and `…-webkit`.
 *
 * A new thing that can be pressed, closed or left is one line in one of the lists.
 */

interface Press {
  on: string;
  at: (page: Page) => Locator;
  /** What the pointer has to be on first: some buttons are there only then. */
  over?: (page: Page) => Locator;
  /** It leads to another page once it is let go of: what is asked for, and nothing to look at here. */
  leads?: true;
  /** Whoever may only read does not have it, or it does nothing for them. */
  forWriters?: true;
  /** As in a `Deed`. */
  reflows?: true;
  /** Whoever may only read sees it as well. */
  forReaders?: true;
  /** What is so once the press has done what it does. */
  then: (page: Page) => Promise<void>;
}

/** The block that is selected is this one. */
const selects = (kind: string) => async (page: Page) =>
  expect(block(page, kind).first()).toHaveClass(/ProseMirror-selectednode/);
const picture = (page: Page) => block(page, "image").locator("img");
/** It is shown, and pressing it changes nothing that is seen. */
const onlyThat = () => Promise.resolve();
const hasFocus = async (page: Page) => expect(text(page)).toBeFocused();

/** Everything on a page that can be pressed without being text, and some that is. */
export const PRESSES: Press[] = [
  { on: "a picture", at: picture, then: selects("image") },
  { on: "a file", at: (page) => block(page, "file"), then: selects("file") },
  { on: "a divider", at: (page) => block(page, "divider"), then: selects("divider") },
  {
    on: "the code",
    at: (page) => block(page, "codeBlock").first().locator("code"),
    then: hasFocus,
  },
  { on: "a cell", at: (page) => block(page, "table").getByText("Milk"), then: hasFocus },
  {
    on: "the box of a task",
    forWriters: true,
    at: (page) => kindOf(page, "todo").getByRole("checkbox"),
    then: async (page) => expect(kindOf(page, "todo").getByRole("checkbox")).toBeChecked(),
  },
  {
    on: "how a picture is aligned",
    forWriters: true,
    over: picture,
    at: (page) => block(page, "image").getByRole("button", { name: "Centre" }),
    then: async (page) =>
      expect(block(page, "image").getByRole("button", { name: "Centre" })).toHaveAttribute(
        "aria-pressed",
        "true",
      ),
  },
  {
    on: "the width of a picture",
    forWriters: true,
    over: picture,
    at: (page) => block(page, "image").getByRole("slider"),
    then: hasFocus,
  },
  {
    on: "the language of code",
    forWriters: true,
    at: (page) => block(page, "codeBlock").first().getByRole("combobox"),
    then: async (page) => expect(page.getByRole("listbox")).toBeVisible(),
  },
  { on: "a diagram", at: (page) => block(page, "codeBlock").nth(1).locator("img"), then: onlyThat },
  {
    on: "the head of a diagram",
    at: (page) => block(page, "codeBlock").nth(1).getByText("Diagram"),
    then: onlyThat,
  },
  {
    on: "the head of a page of HTML",
    at: (page) => block(page, "codeBlock").nth(2).getByText("HTML", { exact: true }),
    then: onlyThat,
  },
  { on: "a page", at: (page) => block(page, "pageBlock"), leads: true, then: onlyThat },
  {
    on: "a film",
    at: (page) => kindOf(page, "embed"),
    then: onlyThat,
  },
  {
    on: "words with a comment",
    at: (page) => text(page).getByText(COMMENTED, { exact: true }),
    forReaders: true,
    reflows: true,
    then: async (page) => expect(panel(page)).toBeVisible(),
  },
  { on: "a quote", at: quote, then: hasFocus },
];

/** What counts of the moves: every part of a pixel, but where a browser has to scroll along with its lines. */
const seenOf = (moves: number[], reflows: true | undefined): number[] =>
  reflows ? moves.filter((by) => Math.abs(by) >= 1) : moves;

const stayed = (deeds: readonly Deed[]) => Object.fromEntries(deeds.map(({ what }) => [what, []]));

const stayedAt = (presses: readonly Press[]) =>
  Object.fromEntries(presses.map(({ on }) => [on, []]));

/** What moved, or what went wrong, which says nothing of the other things. */
const step = (what: string, act: () => Promise<number[]>): Promise<number[] | string> =>
  test.step(what, () => act().catch((wrong: unknown) => String(wrong)));

/** Presses one after the other, each on a page that was only read, and answers with what moved. */
async function pressAll(page: Page, address: string, presses: readonly Press[]) {
  const moved: Record<string, unknown> = {};
  for (const { on, over, at, leads, reflows, then } of presses) {
    moved[on] = await step(on, async () => {
      await read(page, address);
      await goTo((over ?? at)(page));
      if (over) await over(page).hover();
      const moves = await movesDuring(page, async () => {
        await press(at(page), leads ? "beside" : "there");
        await then(page);
      });
      return seenOf(moves, reflows);
    });
  }
  return moved;
}

/** Does one after the other with the caret in the first line, and answers with what moved, by what was done. */
async function doAll(page: Page, address: string, deeds: readonly Deed[]) {
  const moved: Record<string, unknown> = {};
  for (const { what, at, first, act, after, reflows } of deeds) {
    const moves = await step(what, async () => {
      await caretAtTop(page);
      await first?.(page);
      await goTo(at(page));
      const moves = await movesDuring(page, () => act(page));
      await after?.(page);
      return seenOf(moves, reflows);
    });
    moved[what] = moves;
    if (typeof moves === "string") await read(page, address);
  }
  return moved;
}

/** How many things the random test does. */
const MANY = 20;

/** Numbers from 0 to 1 which are the same for the same seed (mulberry32). */
function randomFrom(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4_294_967_296;
  };
}

export function viewStays(): void {
  let made = "";
  /** The page is made once. A test that fails ends the process of this, and the next one makes another. */
  const pageOf = async (page: Page) => (made ||= await longPage(page));

  test("the first press on a page that was only read", async ({ page }) => {
    test.setTimeout(PRESSES.length * 15_000);
    await arrive(page);
    const address = await pageOf(page);
    expect(await pressAll(page, address, PRESSES)).toEqual(stayedAt(PRESSES));
  });

  test("what is done while the caret is out of sight", async ({ page }) => {
    test.setTimeout(DEEDS.length * 15_000);
    await arrive(page);
    const address = await pageOf(page);
    await read(page, address);
    expect(await doAll(page, address, DEEDS)).toEqual(stayed(DEEDS));
  });

  test("somebody who may only read presses them", async ({ page, browser }) => {
    test.setTimeout(PRESSES.length * 15_000);
    await arrive(page);
    const address = await pageOf(page);
    const reader = await joinAsReader(page, browser, address);
    const presses = PRESSES.filter(({ forWriters }) => !forWriters).map(
      // Most of it is selected or has the keyboard only for whoever may write: then the view alone counts.
      (one): Press => (one.forReaders ? one : { ...one, then: onlyThat }),
    );
    expect(await pressAll(reader, address, presses)).toEqual(stayedAt(presses));
    await reader.context().close();
  });

  test("on a phone, by touch", async ({ page, browser }) => {
    const deeds = DEEDS.filter(({ phone }) => phone);
    test.setTimeout(deeds.length * 15_000);
    await arrive(page);
    const address = await pageOf(page);
    const phone = await onPhone(page, browser);
    await read(phone, address);
    expect(await doAll(phone, address, deeds)).toEqual(stayed(deeds));
    await phone.context().close();
  });

  test("the rows of a database", async ({ page }) => {
    await arrive(page);
    const space_id = await teamSpace(page, "General");
    const rows = Array.from({ length: 60 }, (_, n) => ({ title: `Row ${n}.` }));
    const id = await makeDatabase(page, { title: "Rows", space_id }, rows);
    await page.goto(pageAddress(id));
    const row = rowOf(page, "Row 40.");
    const name = cellOf(page, "Row 40.", 0);
    await cellOf(page, "Row 0.", 0).click();
    await table(page).hover();
    await expect(async () => {
      await page.mouse.wheel(0, 400);
      await expect(name).toBeInViewport({ ratio: 1, timeout: 500 });
    }).toPass();
    // In its table: what stands over that can need one line more beside a panel, and pushes all of it down.
    const at = async () => {
      const [place, around] = [
        await row.boundingBox(),
        await table(page).locator("..").boundingBox(),
      ];
      return place && around && place.y - around.y;
    };
    await page.evaluate(TWO_FRAMES);
    let before = await at();
    const stays = async (what: string) => {
      await page.evaluate(TWO_FRAMES);
      expect(await at(), what).toBe(before);
    };
    await row.hover();
    await page.getByRole("button", { name: "Open Row 40.", exact: true }).click();
    const close = page.getByRole("button", { name: "Close the row" });
    await expect(close).toBeVisible();
    await stays("a row is opened beside its table");
    await close.click();
    await expect(close).toHaveCount(0);
    await stays("that row is closed");
    await name.click();
    before = await at();
    await expect(page.locator(":focus")).toHaveValue("Row 40.");
    await page.keyboard.press("Escape");
    await expect(name).toBeFocused();
    await stays("a cell is left with Escape");
    await row.getByRole("button", { name: "Actions for Row 40." }).click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);
    await stays("the menu of a row is closed");
  });

  test("any of it, in any order", async ({ page }) => {
    const seed = Number(process.env["ZETTEL_SEED"] ?? Date.now() % 1_000_000);
    console.log(`ZETTEL_SEED=${seed}`);
    test.setTimeout(MANY * 15_000);
    await arrive(page);
    const address = await pageOf(page);
    await read(page, address);
    const next = randomFrom(seed);
    const deeds = Array.from({ length: MANY }, (_, n) => {
      const deed = DEEDS[Math.floor(next() * DEEDS.length)] ?? DEEDS[0];
      if (deed === undefined) throw new Error("There is nothing to do");
      return { ...deed, what: `${n + 1}. ${deed.what}` };
    });
    expect(await doAll(page, address, deeds), `ZETTEL_SEED=${seed}`).toEqual(stayed(deeds));
  });
}
