import { expect, test, type Page } from "@playwright/test";

import { seeded, signIn } from "./support/app.ts";
import { found, titleField, tree } from "./support/pages.ts";
import { expectWithin, RUNS, timeOf } from "./support/timing.ts";

// Ana's workspace has 10,000 pages in it, or as many as ZETTEL_E2E_PAGES says (scripts/ci/e2e.sh).
const ana = seeded();

/** The most rows of the tree that are ever drawn, however many pages there are. */
const DRAWN = 60;

test.use({ viewport: { width: 1280, height: 1400 } });

const drawnRows = `document.querySelectorAll('[role="tree"][aria-label="Pages"] [role="treeitem"]')`;
const option = `[role="option"]:not([data-disabled])`;
const switcherIsOpen = `document.activeElement?.getAttribute("role") === "combobox" && document.querySelector('${option}') !== null`;

/** True in the page once this title stands at its top, ready to be changed. */
const shows = (title: string) =>
  `[...document.querySelectorAll('main [aria-label="Title"]')].some(({ value }) => value === ${JSON.stringify(title)})`;

/** True once a page is listed that was found by `word`, which is marked in it. */
const finds = (word: string) =>
  `document.querySelector('${option} mark')?.textContent?.toLowerCase().startsWith(${JSON.stringify(word)}) === true`;

const closedRows = (page: Page) =>
  tree(page).locator('[role="treeitem"][aria-level="2"][aria-expanded="false"]');

/** The titles of the first pages in the tree that have pages in them, one for each run. */
async function firstTitles(page: Page): Promise<string[]> {
  await expect(closedRows(page).nth(RUNS - 1)).toBeVisible();
  const labels = await closedRows(page).all();
  const titles = await Promise.all(labels.map((label) => label.getAttribute("aria-label")));
  const chosen = titles.filter((title) => title !== null).slice(0, RUNS);
  expect(new Set(chosen).size, "different titles").toBe(RUNS);
  return chosen;
}

/** Does `run` once for each of `inputs`, one after the other, and gives how long each took. */
async function each<T>(
  inputs: readonly T[],
  run: (input: T) => Promise<number>,
): Promise<number[]> {
  const times: number[] = [];
  for (const input of inputs) times.push(await run(input));
  return times;
}

async function openTheApp(page: Page): Promise<void> {
  await signIn(page, ana);
  await expect(closedRows(page).first()).toBeVisible();
  await page.waitForLoadState("networkidle");
}

/** Closes the switcher, which has nothing typed in it, and waits until it is gone. */
async function closeSwitcher(page: Page): Promise<void> {
  const box = page.getByRole("combobox", { name: "Find a page" });
  await expect(box).toHaveValue("");
  await page.keyboard.press("Escape");
  await expect(box).toHaveCount(0);
}

const pageLink = (page: Page, title: string) =>
  tree(page).getByRole("treeitem", { name: title, exact: true }).getByRole("link");

test("the tree draws no more rows than fit the window, wherever it is scrolled to", async ({
  page,
}) => {
  await openTheApp(page);
  // Some of them open, so that there are far more rows than are drawn.
  for (let opened = 0; opened < 3; opened += 1) {
    await closedRows(page).first().focus();
    await page.keyboard.press("ArrowRight");
    await expect(tree(page).locator('[role="treeitem"]:focus')).toHaveAttribute(
      "aria-expanded",
      "true",
    );
  }
  const size = Number(await page.evaluate(`${drawnRows}[0].getAttribute("aria-setsize")`));
  expect(size).toBeGreaterThan(5);
  for (const key of ["Home", "PageDown", "PageDown", "PageDown", "End"]) {
    await page.keyboard.press(key);
    const count = Number(await page.evaluate(`${drawnRows}.length`));
    expect(count).toBeGreaterThan(10);
    expect(count, `rows drawn after ${key}`).toBeLessThanOrEqual(DRAWN);
  }
});

test("a page opens in time, for the first time and again", async ({ page }) => {
  await openTheApp(page);
  const titles = await firstTitles(page);
  const open = (title: string) =>
    timeOf(page, {
      event: "click",
      act: () => pageLink(page, title).click(),
      holds: shows(title),
    });
  const cold = await each(titles, open);
  await page.waitForLoadState("networkidle");
  const again = await each(titles, open);
  expectWithin("a page for the first time", 300, cold);
  expectWithin("a page that was open before", 100, again);
});

test("a page in the tree shows what is in it in time", async ({ page }) => {
  await openTheApp(page);
  const times = await each(await firstTitles(page), async (title) => {
    const row = tree(page).getByRole("treeitem", { name: title, exact: true });
    await row.focus();
    const time = await timeOf(page, {
      event: "keydown",
      act: () => page.keyboard.press("ArrowRight"),
      holds: `[...${drawnRows}].some((row) => row.getAttribute("aria-level") === "3")`,
    });
    await page.keyboard.press("ArrowLeft");
    await expect(row).toHaveAttribute("aria-expanded", "false");
    return time;
  });
  expectWithin("the pages in a page", 50, times);
});

test("the switcher opens and finds titles in time, without asking the server for them", async ({
  page,
}) => {
  await openTheApp(page);
  // Somewhere to go back to, and the titles are ready to be searched.
  const [first = "", second = ""] = await firstTitles(page);
  for (const title of [first, second]) {
    await pageLink(page, title).click();
    await expect(titleField(page)).toHaveValue(title);
  }
  await page.keyboard.press("Control+k");
  await page.keyboard.type("budget");
  await expect(found(page, "Pages").first()).toContainText("Budget");
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Delete");
  await closeSwitcher(page);
  await page.waitForLoadState("networkidle");

  const sent: string[] = [];
  page.on("request", (request) => sent.push(`${request.method()} ${request.url()}`));
  const opened = await each(Array.from({ length: RUNS }), async () => {
    // Down before the clock starts: the time counts from the K.
    await page.keyboard.down("Control");
    const time = await timeOf(page, {
      event: "keydown",
      act: () => page.keyboard.press("k"),
      holds: switcherIsOpen,
    });
    await page.keyboard.up("Control");
    await closeSwitcher(page);
    return time;
  });
  expectWithin("the switcher", 50, opened);
  expect(sent).toEqual([]);

  // One letter finds the most pages, a misspelt word takes the most work, and most texts are neither.
  const typed: [text: string, word: string][] = [
    ...["b", "g", "k", "m", "h", "r", "a", "s", "t", "p"].map((key): [string, string] => [
      key,
      key,
    ]),
    ["bugdet", "budget"],
    ["kithcen", "kitchen"],
    ["creme brulee", "crème"],
    ["ubersicht", "übersicht"],
    ["insurance costs", "insurance"],
    ["gardne", "garden"],
    ["holiday 2026", "holiday"],
    ["meeting notes 1", "meeting"],
    ["relase", "release"],
    ["tax history", "tax"],
  ];
  await page.keyboard.press("Control+k");
  const answered = await each(typed, async ([text, word]) => {
    await page.keyboard.press("Control+a");
    return timeOf(page, {
      event: "beforeinput",
      act: () => page.keyboard.insertText(text),
      holds: finds(word),
    });
  });
  expectWithin("what was typed is found", 50, answered);
  // Titles are found here. Only what is in the text of pages is asked for, and nothing waits for that.
  expect(sent.filter((request) => !request.endsWith("/search"))).toEqual([]);
});

test("the next visit has its sidebar in time", async ({ page }) => {
  await openTheApp(page);
  // From the copy that this browser keeps, which is written a moment after the last change.
  await expect
    .poll(() => page.evaluate("localStorage.getItem('zettel:cache')"), { timeout: 20_000 })
    .toBe("family");
  await page.addInitScript(`
    window.timed = new Promise((resolve) => {
      const look = () => {
        if (${drawnRows}.length > 20) setTimeout(() => resolve(performance.now()));
        else requestAnimationFrame(look);
      };
      requestAnimationFrame(look);
    });
  `);
  const times = await each(Array.from({ length: RUNS }), async () => {
    await page.reload({ waitUntil: "commit" });
    const time = Number(await page.evaluate("window.timed"));
    // It can be used: the rows are the real ones, and take the keyboard.
    await closedRows(page).first().focus();
    await page.keyboard.press("ArrowRight");
    await expect(tree(page).locator('[aria-level="3"]').first()).toBeVisible();
    await page.keyboard.press("ArrowLeft");
    return time;
  });
  expectWithin("the sidebar of the next visit", 500, times);
});
