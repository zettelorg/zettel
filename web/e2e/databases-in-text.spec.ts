import { expect, type Page, test } from "@playwright/test";

import { write } from "./public-links-page.ts";
import { claim, signIn } from "./support/app.ts";
import { dragTo, makeDatabase, valuesStored } from "./support/databases.ts";
import { join, makePage, menuOf, ownSpace, pageAddress, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const known = { notes: "", tasks: "" };
const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });
const tables = (page: Page) => text(page).getByRole("grid", { name: "Tasks" });
const names = async (page: Page, nth = 0) => {
  const cells = await tables(page).nth(nth).locator("[data-row]").allInnerTexts();
  return cells.map((name) => name.trim());
};
const placeStored = (page: Page) =>
  page.waitForResponse((answer) => /\/rows\/[^/]+$/.test(answer.url()) && answer.ok());

test("a database is made in the text, and filled there", async ({ page }) => {
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  known.notes = await makePage(page, "Notes", { in: "space", space_id });
  await page.goto(pageAddress(known.notes));
  await text(page).click();
  await page.keyboard.type("What we have to do:");
  await page.keyboard.press("Enter");
  await page.keyboard.type("/new database");
  await page.keyboard.press("Enter");
  const made = text(page).getByRole("grid");
  await expect(made).toBeVisible();
  // It is a page below this one, and the person is still here.
  await expect(page).toHaveURL(new RegExp(known.notes.replaceAll("-", "")));
  await page.getByRole("button", { name: "Name it" }).click();
  await page.getByRole("textbox", { name: "Name of the database" }).fill("Shopping");
  await page.keyboard.press("Enter");
  await expect(text(page).getByRole("link", { name: "Shopping" })).toBeVisible();
  await made.getByRole("gridcell", { name: "New row: type its name" }).click();
  await page.keyboard.type("Milk");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Bread");
  await page.keyboard.press("Enter");
  await valuesStored(page);
  await page.reload();
  const again = text(page).getByRole("grid", { name: "Shopping" });
  await expect(again.getByRole("gridcell", { name: "Milk" })).toBeVisible();
  await expect(again.getByRole("gridcell", { name: "Bread" })).toBeVisible();
});

test("one that is there is shown twice, each time in its own view, and its rows are dragged in it", async ({
  page,
}) => {
  await signIn(page, ana);
  known.tasks = await makeDatabase(
    page,
    {
      title: "Tasks",
      space_id: await teamSpace(page, "General"),
      columns: [{ name: "Status", kind: "select", options: ["To do", "Done"] }],
    },
    Array.from({ length: 20 }, (_, n) => ({
      title: `Row ${n + 1}.`,
      values: { Status: n % 2 === 0 ? "To do" : "Done" },
    })),
    [{ name: "Board", layout: "board", group_by: "Status" }],
  );
  await write(
    page,
    known.notes,
    `Before the tasks.\n\n[Tasks](zettel:page/${known.tasks} "database")\n\nBetween them.\n\n[Tasks](zettel:page/${known.tasks} "database")\n\nBehind them.`,
  );
  await page.goto(pageAddress(known.notes));
  await expect(tables(page)).toHaveCount(2);
  await expect.poll(async () => (await names(page)).length).toBe(12);
  await text(page).getByRole("tab", { name: "Board" }).nth(1).click();
  await expect(tables(page)).toHaveCount(1);
  await expect(text(page).locator("[data-card]").first()).toBeVisible();
  const stored = placeStored(page);
  await dragTo(
    page,
    '[role="gridcell"][data-row][aria-label="Row 1."]',
    '[role="gridcell"][data-row][aria-label="Row 4."]',
  );
  await stored;
  expect((await names(page)).indexOf("Row 1.")).toBeGreaterThan(1);
  await page.reload();
  // The view that somebody has looked at is theirs, for that place alone.
  await expect(tables(page)).toHaveCount(1);
  await expect(text(page).locator("[data-card]").first()).toBeVisible();
  await expect(text(page).getByText("Behind them.")).toBeVisible();
});

test("the keyboard goes in, through and out again, and each undo is for its own", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.notes));
  await expect(tables(page).first()).toBeVisible();
  await text(page).getByText("Before the tasks.").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" Mine.");
  const line = text(page).getByText("Before the tasks. Mine.");
  await expect(line).toBeVisible();
  // Down from the line is the block, chosen as a whole.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  const inTable = () => page.evaluate('document.activeElement?.closest("[role=grid]") !== null');
  await expect.poll(inTable).toBe(true);
  const before = await names(page);
  const stored = placeStored(page);
  await page.keyboard.press("Alt+ArrowDown");
  await stored;
  expect(await names(page)).not.toEqual(before);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => names(page)).toEqual(before);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(line).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(text(page)).toBeFocused();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(line).toHaveCount(0);
  expect(await names(page)).toEqual(before);
  // With Tab alone as well, there is an end to it.
  await text(page).getByText("Before the tasks.").click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect.poll(inTable).toBe(true);
  await expect(async () => {
    await page.keyboard.press("Tab");
    expect(await page.evaluate('document.activeElement?.closest(".ProseMirror") === null')).toBe(
      true,
    );
  }).toPass({ intervals: [10] });
});

test("whoever cannot open it is told that there is something, and not what", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  // In the space of one person, which nobody else can open.
  const space_id = await ownSpace(page);
  const own = await makeDatabase(page, { title: "Secret plans", space_id }, [
    { title: "A surprise" },
  ]);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const shown = await makePage(page, "For all", general);
  await write(page, shown, `For everybody.\n\n[x](zettel:page/${own} "database")`);
  const other = await join(page, browser, bob, "member");
  await other.goto(pageAddress(shown));
  await expect(
    text(other).getByText("There is a database here that you cannot open"),
  ).toBeVisible();
  await expect(other.getByText("Secret plans")).toHaveCount(0);
  await expect(other.getByText("A surprise")).toHaveCount(0);
  await page.goto(pageAddress(shown));
  await expect(text(page).getByRole("gridcell", { name: "A surprise" })).toBeVisible();
  // In the trash it says so.
  await menuOf(page, "Secret plans", "Move to trash");
  await expect(text(page).getByText("The database “Secret plans” is in the trash.")).toBeVisible();
  await other.context().close();
});
