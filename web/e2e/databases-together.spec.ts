import { expect, type Page, test } from "@playwright/test";

import { call, claim, signIn, whoAmI, workspaceId } from "./support/app.ts";
import { cellOf, makeDatabase, rowNames, table } from "./support/databases.ts";
import { join, pageAddress, teamSpace, withoutReload } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const gus = { name: "Gus", email: "gus@example.org", password: "only here to look at it" };

test.describe.configure({ mode: "serial" });

const known = { tasks: "" };

/** Types a number over what is in the cell. */
async function typeOver(page: Page, name: string, text: string): Promise<void> {
  await cellOf(page, name, 1).click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type(text);
}

test("two people in one table see each other's rows and values", async ({ page, browser }) => {
  await claim(page, ana, "Family");
  known.tasks = await makeDatabase(
    page,
    {
      title: "Costs",
      space_id: await teamSpace(page, "General"),
      columns: [{ name: "Cost", kind: "number" }],
    },
    [
      { title: "Paint", values: { Cost: 10 } },
      { title: "Sand", values: { Cost: 20 } },
      { title: "Tape", values: { Cost: 30 } },
    ],
  );
  const bobs = await join(page, browser, bob, "member");
  for (const one of [page, bobs]) await one.goto(pageAddress(known.tasks));
  await expect.poll(() => rowNames(bobs)).toEqual(["Paint", "Sand", "Tape"]);
  const stays = await withoutReload(bobs);

  await typeOver(page, "Sand", "25");
  await page.keyboard.press("Enter");
  await expect(cellOf(bobs, "Sand", 1)).toHaveText("25");
  await page.getByRole("gridcell", { name: "New row: type its name" }).click();
  await page.keyboard.type("Glue");
  await page.keyboard.press("Enter");
  await expect.poll(() => rowNames(bobs)).toEqual(["Paint", "Sand", "Tape", "Glue"]);
  await stays();
});

test("the later one of two in a cell is told what is there, and nothing is lost", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  const bobs = await browser.newContext().then((context) => context.newPage());
  await signIn(bobs, bob);
  await bobs.goto(pageAddress(known.tasks));

  await typeOver(bobs, "Paint", "11");
  await typeOver(page, "Paint", "12");
  await page.keyboard.press("Enter");
  await expect(cellOf(page, "Paint", 1)).toHaveText("12");
  await bobs.keyboard.press("Enter");
  const told = bobs.getByRole("list", { name: "Values that are not saved" });
  await expect(told).toContainText("somebody else put “12” there. Yours is “11”.");
  await expect(cellOf(bobs, "Paint", 1)).toHaveText("12");
  await told.getByRole("button", { name: "Use mine" }).click();
  await expect(cellOf(page, "Paint", 1)).toHaveText("11");
  await expect(told).toHaveCount(0);
  await bobs.context().close();
});

test("what a tab was closed over comes to the other tab of the same person", async ({ page }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await expect.poll(() => rowNames(page)).toContain("Tape");
  const second = await page.context().newPage();
  await second.goto(pageAddress(known.tasks));
  await typeOver(second, "Tape", "77");
  const told = page.getByRole("list", { name: "Values that are not saved" });
  // As long as somebody is typing there it is nobody else's.
  await expect(second.getByRole("textbox", { name: "Cost of Tape" })).toHaveValue("77");
  await expect(told).toHaveCount(0);
  await second.close();
  await expect(told).toContainText("“77” was typed in Cost of Tape and not saved");
  await page.reload();
  await expect(told).toContainText("“77” was typed in Cost of Tape and not saved");
  await told.getByRole("button", { name: "Save it" }).click();
  await expect(cellOf(page, "Tape", 1)).toHaveText("77");
  await expect(told).toHaveCount(0);
  await typeOver(page, "Tape", "30");
  await page.keyboard.press("Enter");
  await expect(cellOf(page, "Tape", 1)).toHaveText("30");
});

test("a row is not moved under the hands of who is in it", async ({ page, browser }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await page.getByRole("columnheader", { name: "Cost" }).getByRole("button").click();
  await page.getByRole("menuitem", { name: "Smallest first" }).click();
  await expect.poll(() => rowNames(page)).toEqual(["Paint", "Sand", "Tape", "Glue"]);
  await typeOver(page, "Sand", "99");
  await page.keyboard.press("Tab");
  await expect(cellOf(page, "Sand", 1)).toHaveText("99");
  // Somebody else makes the first one the largest. It goes, and the row with the caret stays put.
  const before = await cellOf(page, "Sand", 1).boundingBox();
  const bobs = await browser.newContext().then((context) => context.newPage());
  await signIn(bobs, bob);
  await bobs.goto(pageAddress(known.tasks));
  await typeOver(bobs, "Tape", "98");
  await bobs.keyboard.press("Enter");
  await expect(cellOf(page, "Tape", 1)).toHaveText("98");
  expect(await rowNames(page)).toEqual(["Paint", "Sand", "Tape", "Glue"]);
  expect((await cellOf(page, "Sand", 1).boundingBox())?.y).toBe(before?.y);
  await page.keyboard.press("ArrowUp");
  await expect.poll(() => rowNames(page)).toEqual(["Paint", "Tape", "Sand", "Glue"]);
  await bobs.context().close();
});

test("what others add above does not push away what somebody looks at", async ({ page }) => {
  await signIn(page, ana);
  const rows = Array.from({ length: 60 }, (_, n) => ({
    title: `Book ${String(n + 1).padStart(2, "0")}`,
  }));
  const space_id = await teamSpace(page, "General");
  const books = await makeDatabase(page, { title: "Books", space_id }, rows);
  await page.goto(pageAddress(books));
  await table(page).getByRole("gridcell").first().focus();
  await page.keyboard.press("Control+ArrowDown");
  for (let up = 0; up < 20; up += 1) await page.keyboard.press("ArrowUp");
  const cell = cellOf(page, "Book 41", 0);
  await expect(cell).toBeFocused();
  const before = await cell.boundingBox();
  const path = { workspace_id: await workspaceId(page, "family"), page_id: books };
  for (const title of ["Newest", "Newer"]) {
    const made = await call(page, "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows", {
      path,
      body: { title, position: "first" },
    });
    expect(made.status).toBe(201);
  }
  await expect(table(page)).toHaveAttribute("aria-rowcount", "64");
  await expect(cell).toBeFocused();
  expect((await cell.boundingBox())?.y).toBe(before?.y);
});

test("a guest who can only read sees the rows, and can change nothing", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const guests = await join(page, browser, gus, "guest");
  const path = { workspace_id: await workspaceId(page, "family"), page_id: known.tasks };
  const shared = await call(page, "PUT /api/workspaces/{workspace_id}/pages/{page_id}/access", {
    path,
    body: { user_id: (await whoAmI(guests)).id, level: "view" },
  });
  expect(shared.status).toBe(200);
  await guests.goto(pageAddress(known.tasks));
  await expect.poll(() => rowNames(guests)).toHaveLength(4);
  await expect(table(guests)).toHaveAttribute("aria-readonly", "true");
  await expect(guests.getByRole("button", { name: "New row" })).toHaveCount(0);
  await cellOf(guests, "Paint", 1).click();
  await guests.keyboard.type("1000");
  await guests.keyboard.press("Enter");
  await expect(cellOf(guests, "Paint", 1)).toHaveText("11");
  await expect(table(guests).getByRole("textbox")).toHaveCount(0);
});
