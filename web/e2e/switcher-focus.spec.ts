import { expect, test, type Locator, type Page } from "@playwright/test";

import { claim, newPerson, signIn } from "./support/app.ts";
import { heading, makePage, ownSpace, row, titleField, tree } from "./support/pages.ts";
import { answer, line } from "./support/search.ts";
import { comeToRest } from "./support/rest.ts";

/**
 * Where the focus is while the quick switcher is used and after it: nothing a test without a
 * layout and a real focus can say.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const box = (page: Page) => page.getByRole("combobox", { name: "Find a page" });
const offers = (page: Page) => page.getByRole("option", { name: /^New page “/ });

/** Every request that changes something, from now on, as `METHOD /path`. */
function writes(page: Page): string[] {
  const sent: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    // A search is asked with a POST, and changes nothing.
    const changes = request.method() !== "GET" && !pathname.endsWith("/search");
    if (pathname.startsWith("/api/") && changes) {
      sent.push(`${request.method()} ${pathname}`);
    }
  });
  return sent;
}

async function openSwitcher(page: Page): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(box(page)).toBeFocused();
}

/** Run in the page, as text: whether the selected row lies inside the list, all of it. */
const selectedRowIsInSight = `(() => {
  const active = document.getElementById(
    document.querySelector('[role="combobox"]')?.getAttribute("aria-activedescendant") ?? "",
  );
  const list = document.querySelector('[role="listbox"]')?.parentElement;
  if (!active || !list) return "no selected row";
  const [row, frame] = [active.getBoundingClientRect(), list.getBoundingClientRect()];
  return row.top >= frame.top && row.bottom <= frame.bottom ? "in sight" : "out of sight";
})()`;

/** The five ways to put the switcher away without choosing anything. */
const ways: [string, (page: Page) => Promise<void>][] = [
  ["Escape", (page) => page.keyboard.press("Escape")],
  [
    "Escape twice, after a text",
    async (page) => {
      await page.keyboard.type("zz");
      await page.keyboard.press("Escape");
      await expect(box(page)).toHaveValue("");
      await page.keyboard.press("Escape");
    },
  ],
  ["its own key", (page) => page.keyboard.press("Control+k")],
  ["a click beside it", (page) => page.mouse.click(6, 6)],
  ["its close button", (page) => page.getByRole("button", { name: "Esc to close" }).click()],
];

/** Opens the switcher from `origin`, which has the focus, and puts it away in each of the ways. */
async function expectFocusBack(page: Page, origin: Locator): Promise<void> {
  for (const [name, putAway] of ways) {
    await expect(origin, `before ${name}`).toBeFocused();
    await openSwitcher(page);
    await putAway(page);
    await expect(box(page), name).toBeHidden();
    await expect(origin, `after ${name}`).toBeFocused();
  }
}

test("the selected row is in sight wherever the arrow keys take it", async ({ page }) => {
  await claim(page, ana, "Family");
  const space_id = await ownSpace(page);
  for (const title of ["Apple pie", "Zebra crossing", "Yak shaving"]) {
    await makePage(page, title, { in: "space", space_id });
  }
  // More rows than the list shows at once, inside a page that the tree keeps folded.
  const page_id = await makePage(page, "Shelves", { in: "space", space_id });
  for (let number = 1; number <= 20; number += 1) {
    await makePage(page, `Shelf ${String(number).padStart(2, "0")}`, { in: "page", page_id });
  }
  await page.reload();
  await expect(tree(page)).toBeVisible();

  await openSwitcher(page);
  await page.keyboard.type("shelf");
  // The first five, and a row that asks for the rest: down to it, and Enter.
  const pages = page.getByRole("group", { name: "Pages" }).getByRole("option");
  await expect(pages).toHaveCount(6);
  for (let step = 1; step <= 5; step += 1) await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("option", { selected: true })).toHaveText(/^All \d+ pages/);
  await page.keyboard.press("Enter");
  await expect.poll(() => pages.count()).toBeGreaterThanOrEqual(20);
  // The first of those that were not shown is selected, where the row that asked for them was.
  await expect(page.getByRole("option", { selected: true })).toHaveText(/^Shel/);
  await expect(pages.nth(5)).toHaveAttribute("aria-selected", "true");
  expect(await page.evaluate(selectedRowIsInSight), "after asking for all").toBe("in sight");
  for (let step = 1; step <= 5; step += 1) await page.keyboard.press("ArrowUp");
  for (let step = 1; step <= 15; step += 1) {
    await page.keyboard.press("ArrowDown");
    expect(await page.evaluate(selectedRowIsInSight), `${step} down`).toBe("in sight");
  }
  for (let step = 1; step <= 15; step += 1) await page.keyboard.press("ArrowUp");
  expect(await page.evaluate(selectedRowIsInSight), "back at the first row").toBe("in sight");
  // Up from the first row is the last one.
  await page.keyboard.press("ArrowUp");
  expect(await page.evaluate(selectedRowIsInSight), "around the end").toBe("in sight");
  await page.keyboard.press("PageUp");
  expect(await page.evaluate(selectedRowIsInSight), "a page up").toBe("in sight");
});

test("the focus stays in its box, and Tab goes around its box, its close button and its filters", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await openSwitcher(page);
  await page.keyboard.type("shelf");
  // A press on a heading of the list, or on the footer, is on nothing to press.
  await page.getByText("Pages", { exact: true }).last().click();
  await expect(box(page)).toBeFocused();
  await page.getByRole("dialog", { name: "Find a page" }).locator("footer").click();
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("x");
  await expect(box(page)).toHaveValue("shelfx");

  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Esc to close" })).toBeFocused();
  // Then the filters, one by one, and from the last of them back to the box.
  const filters = page.getByRole("group", { name: "Filters" }).getByRole("button");
  const count = await filters.count();
  expect(count).toBeGreaterThan(0);
  for (let at = 0; at < count; at += 1) {
    await page.keyboard.press("Tab");
    await expect(filters.nth(at)).toBeFocused();
  }
  await page.keyboard.press("Tab");
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(filters.nth(count - 1)).toBeFocused();
});

test("put away, it gives the focus back: to a title, a heading, and the tree", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();

  // A row of the tree, reached by the keyboard.
  await row(page, "Apple pie").focus();
  await expectFocusBack(page, row(page, "Apple pie"));

  // The heading of a page, which has the focus after a navigation.
  await row(page, "Zebra crossing").click();
  await expectFocusBack(page, heading(page, "Zebra crossing"));

  // Its title, in the middle of typing: what is typed next goes on where it was.
  await titleField(page).click();
  await expectFocusBack(page, titleField(page));
  await page.keyboard.press("End");
  await page.keyboard.type("s");
  await expect(titleField(page)).toHaveValue("Zebra crossings");
  await page.keyboard.press("Backspace");
  await expect(titleField(page)).toHaveValue("Zebra crossing");
});

test("after a choice the focus is on the heading of the new screen, never on the body", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const notOnTheBody = () =>
    expect(page.evaluate("document.activeElement === document.body")).resolves.toBe(false);

  // From the tree, by Enter.
  await row(page, "Apple pie").focus();
  await openSwitcher(page);
  await page.keyboard.type("yak");
  await page.keyboard.press("Enter");
  await expect(heading(page, "Yak shaving")).toBeFocused();
  await notOnTheBody();

  // From a heading, by a click on the row.
  await openSwitcher(page);
  await page.keyboard.type("zebra");
  await page.getByRole("option", { name: /^Zebra crossing/ }).click();
  await expect(heading(page, "Zebra crossing")).toBeFocused();

  // From a title that is being typed in.
  await titleField(page).click();
  await openSwitcher(page);
  await page.keyboard.type("apple");
  await page.keyboard.press("Enter");
  await expect(heading(page, "Apple pie")).toBeFocused();
  await notOnTheBody();
});

test("on the account's page it opens over the page, and only a choice leaves it", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await page.goto("/account/profile");
  const name = page.getByLabel("Name");
  await name.fill("Ana Lima");

  await openSwitcher(page);
  await expect(page).toHaveURL(/\/account\/profile$/);
  await page.keyboard.type("apple");
  await expect(page.getByRole("option", { name: /^Apple pie/ })).toBeVisible();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Escape");
  await expect(box(page)).toBeHidden();
  // Nothing was chosen: she is where she was, with what she typed.
  await expect(page).toHaveURL(/\/account\/profile$/);
  await expect(name).toBeFocused();
  await expect(name).toHaveValue("Ana Lima");

  await openSwitcher(page);
  await page.keyboard.type("apple");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/w\/family\/p\//);
  await expect(heading(page, "Apple pie")).toBeFocused();
});

test("a new page is offered where she is, and made by an arrow key and Enter, not by Enter alone", async ({
  page,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  await row(page, "Apple pie").click();
  await expect(heading(page, "Apple pie")).toBeFocused();
  // The server finds nothing in the text of pages either.
  await answer(page, () => []);
  const sent = writes(page);
  await page.waitForLoadState("networkidle");
  sent.length = 0;

  await openSwitcher(page);
  // The name of a place finds no action that makes a page there, and Enter makes none.
  await page.keyboard.type("private");
  await expect(offers(page)).toHaveCount(2);
  await expect(page.getByRole("option", { selected: true })).toHaveCount(0);
  await page.keyboard.press("Enter");
  // After a > alone every action is listed, and none was asked for.
  await page.keyboard.press("Control+a");
  await page.keyboard.type(">");
  await expect(page.getByRole("option").first()).toHaveText("New page in “Apple pie”");
  await expect(page.getByRole("option", { selected: true })).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  expect(sent).toEqual([]);

  await page.keyboard.press("Control+a");
  await page.keyboard.type("tile samplez");
  await expect(line(page, "Nothing found for “tile samplez”.")).toBeVisible();
  // The row says where: inside the page she is on first, then where she keeps her own.
  await expect(offers(page)).toHaveText([
    "New page “tile samplez” in “Apple pie”",
    "New page “tile samplez” in Private",
  ]);
  await expect(page.getByRole("option", { selected: true })).toHaveCount(0);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  expect(sent).toEqual([]);

  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("option", { selected: true })).toHaveText(/in “Apple pie”$/);
  await page.keyboard.press("Enter");
  await expect(heading(page, "tile samplez")).toBeVisible();
  // It is inside the page she was on.
  await expect(page.getByRole("navigation", { name: "Breadcrumb" })).toContainText("Apple pie");
});

test("on a phone, Close is large enough for a finger", async ({ browser }) => {
  const phone = await newPerson(browser, {
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
    // As every other test here: nothing is measured half way through a transition.
    reducedMotion: "reduce",
  });
  await signIn(phone, ana);
  await phone.getByRole("button", { name: "Search" }).tap();
  await expect(box(phone)).toBeVisible();
  await comeToRest(phone);
  const size = await phone.getByRole("button", { name: "Close", exact: true }).boundingBox();
  expect(size?.width).toBeGreaterThanOrEqual(44);
  expect(size?.height).toBeGreaterThanOrEqual(44);
  await phone.context().close();
});
