import { expect, test } from "@playwright/test";

import { claim, expectFits, newPerson, signIn } from "./support/app.ts";
import {
  cellOf,
  dayFromNow,
  dragTo,
  makeDatabase,
  rowNames,
  rowOf,
  showView,
  table,
  valuesStored,
} from "./support/databases.ts";
import { pageAddress, pageIdOf, row, teamSpace, titleField } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const known = { made: "", tasks: "" };

test("a database is made with one press, and filled without the mouse", async ({ page }) => {
  await claim(page, ana, "Family");
  await page.getByRole("button", { name: "New database" }).click();
  await expect(page.getByText("Type a name to make the first row")).toBeVisible();
  await expect(titleField(page)).toBeFocused();
  await page.keyboard.type("Garden");
  known.made = pageIdOf(page);

  // From the title into the table: the tag, the views and the tools lie in between.
  const newRow = page.getByRole("gridcell", { name: "New row: type its name" });
  await newRow.focus();
  await page.keyboard.type("Order seeds");
  await page.keyboard.press("Tab");
  // The next cell is the status. Its first letters are enough.
  await page.keyboard.type("do");
  await expect(page.getByRole("option", { name: "Doing" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(cellOf(page, "Order seeds", 1)).toHaveText("Doing");
  await expect(cellOf(page, "Order seeds", 1)).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.type("Dig the beds");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Compost");
  await page.keyboard.press("Enter");
  await expect.poll(() => rowNames(page)).toEqual(["Order seeds", "Dig the beds", "Compost"]);

  await valuesStored(page);
  await page.reload();
  await expect.poll(() => rowNames(page)).toEqual(["Order seeds", "Dig the beds", "Compost"]);
  await expect(cellOf(page, "Order seeds", 1)).toHaveText("Doing");
  await expect(row(page, "Garden")).toBeVisible();
});

test("what was done is undone, one thing after the other", async ({ page }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.made));
  await cellOf(page, "Compost", 1).click();
  await page.keyboard.type("done");
  await page.keyboard.press("Enter");
  await expect(cellOf(page, "Compost", 1)).toHaveText("Done");
  await cellOf(page, "Dig the beds", 0).click();
  await page.keyboard.press("End");
  await page.keyboard.type(" again");
  await page.keyboard.press("Enter");
  await expect.poll(() => rowNames(page)).toContain("Dig the beds again");
  await expect(cellOf(page, "Compost", 0)).toBeFocused();
  await page.keyboard.press("Control+z");
  await expect.poll(() => rowNames(page)).toEqual(["Order seeds", "Dig the beds", "Compost"]);
  await page.keyboard.press("Control+z");
  await expect(cellOf(page, "Compost", 1)).toHaveText("");
  await page.keyboard.press("Control+Shift+z");
  await expect(cellOf(page, "Compost", 1)).toHaveText("Done");
});

test("cells come from a spreadsheet, and go to one", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await signIn(page, ana);
  await page.goto(pageAddress(known.made));
  await cellOf(page, "Compost", 0).click();
  await page.keyboard.press("Escape");
  await page.evaluate(
    "navigator.clipboard.writeText('Compost bin\\tTo do\\nRain barrel\\tLater\\n')",
  );
  await page.keyboard.press("Control+v");
  await expect
    .poll(() => rowNames(page))
    .toEqual(["Order seeds", "Dig the beds", "Compost bin", "Rain barrel"]);
  // An option that was not there is made.
  await expect(cellOf(page, "Rain barrel", 1)).toHaveText("Later");
  await cellOf(page, "Compost bin", 0).click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Control+c");
  await expect
    .poll(() => page.evaluate("navigator.clipboard.readText()"))
    .toBe("Compost bin\tTo do\nRain barrel\tLater");
});

test("a filter is for one person, until it is saved for everybody", async ({ page }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.made));
  await page.getByRole("button", { name: "Filter" }).click();
  await page.getByRole("button", { name: "Add a filter" }).click();
  await page.getByRole("menuitem", { name: "Status" }).click();
  await page.getByRole("button", { name: /^Compare Status with/ }).click();
  await page.getByRole("option", { name: "To do", exact: true }).click();
  await expect.poll(() => rowNames(page)).toEqual(["Compost bin"]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(page.getByText("Only you see the rows like this.")).toBeVisible();
  await page.reload();
  await expect.poll(() => rowNames(page)).toHaveLength(4);
});

test("a card is dragged to another column, and carried there with the keys", async ({ page }) => {
  await signIn(page, ana);
  known.tasks = await makeDatabase(
    page,
    {
      title: "Tasks",
      space_id: await teamSpace(page, "General"),
      columns: [
        { name: "Status", kind: "select", options: ["To do", "Doing", "Done"] },
        { name: "Due", kind: "date" },
      ],
    },
    [
      { title: "Paint", values: { Status: "To do", Due: dayFromNow(0) } },
      { title: "Sand", values: { Status: "To do", Due: `${dayFromNow(0)}/${dayFromNow(1)}` } },
      { title: "Buy paint", values: { Status: "Done" } },
    ],
    [
      { name: "Board", layout: "board", group_by: "Status" },
      { name: "Calendar", layout: "calendar", date_property: "Due" },
    ],
  );
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Board");
  const inColumn = (name: string) =>
    page.getByRole("region", { name: new RegExp(`^${name},`) }).getByRole("listitem");
  await expect(inColumn("To do")).toHaveCount(2);
  const card = (name: string) => `button[data-card]:has(bdi:text-is("${name}"))`;
  await dragTo(page, card("Sand"), 'section[aria-label^="Doing,"]');
  await expect(inColumn("Doing")).toHaveText([/^Sand/]);
  await expect(inColumn("To do")).toHaveText([/^Paint/]);

  await page.locator(card("Paint")).focus();
  await page.keyboard.press("Space");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("status").getByText("Doing, place 2.")).toBeAttached();
  // A card is in its new column before the server knows of it.
  const moved = page.waitForResponse((answer) => /\/rows\/[^/]+$/.test(answer.url()));
  await page.keyboard.press("Space");
  await expect(inColumn("Doing")).toHaveText([/^Sand/, /^Paint/]);
  await moved;
  await page.reload();
  await expect(inColumn("Doing")).toHaveText([/^Sand/, /^Paint/]);
});

test("a row is dragged to another day, and stays as long as it is", async ({ page }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Calendar");
  // A week has all of its days in sight, whatever day of the month it is.
  await page.getByRole("combobox", { name: "How many days to show" }).click();
  await page.getByRole("option", { name: "Week" }).click();
  const isLate = new Date().getDay() > 3;
  const to = dayFromNow(isLate ? -2 : 2);
  await dragTo(page, 'button[data-entry][aria-label^="Paint,"]', `[data-day="${to}"]`);
  await expect(
    page.locator(`[data-day="${to}"]`).getByRole("button", { name: /^Paint/ }),
  ).toBeVisible();
  await valuesStored(page);
  await page.reload();
  await showView(page, "Table");
  await expect(cellOf(page, "Paint", 2)).not.toHaveText("");
  // The one of two days begins where it began, and still has both.
  await expect(cellOf(page, "Sand", 2)).toHaveText(/–/);
});

test("a row opens beside its table, with its properties, and as a page", async ({ page }) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await rowOf(page, "Paint").first().hover();
  await page.getByRole("button", { name: "Open Paint" }).click();
  const beside = page.getByRole("complementary", { name: "Row" });
  await expect(beside.getByRole("textbox", { name: "Title" })).toHaveValue("Paint");
  await beside.getByRole("button", { name: /^Status:/ }).click();
  await page.getByRole("option", { name: "Done", exact: true }).click();
  await expect(cellOf(page, "Paint", 1)).toHaveText("Done");
  await beside.getByRole("link", { name: "Open as page" }).click();
  await expect(titleField(page)).toHaveValue("Paint");
  await expect(page.getByRole("button", { name: "Status: Done" })).toBeVisible();
});

test("the table stays where it is when a row opens beside it, and every tool is there", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Table");
  // What somebody has set for themselves is a line of its own above the table.
  await page.getByRole("button", { name: "Status", exact: true }).click();
  await page.getByRole("menuitem", { name: "First option first" }).click();
  await expect(page.getByText("Only you see the rows like this.")).toBeVisible();
  const top = async () => (await table(page).boundingBox())?.y;
  const before = await top();
  await rowOf(page, "Paint").first().hover();
  await page.getByRole("button", { name: "Open Paint" }).click();
  await expect(page.getByRole("complementary", { name: "Row" })).toBeVisible();
  await expect.poll(top).toBe(before);
  for (const name of ["Filter", "Sort (1)", "View", "New row", "Save for everybody"]) {
    await expect(page.getByRole("button", { name, exact: true })).toBeInViewport({ ratio: 1 });
  }
  await expect(page.getByRole("tab", { name: "Table" })).toBeInViewport();
});

test("a date that is only begun takes the place of none, and a press elsewhere takes the keyboard", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Table");
  const due = cellOf(page, "Sand", 2);
  const was = (await due.textContent()) ?? "";
  await due.click();
  // One part of the day is taken away, and the browser has no value for what is left.
  await page.getByLabel("First day").focus();
  await page.keyboard.press("Backspace");
  await titleField(page).click();
  await expect(titleField(page)).toBeFocused();
  const unsaved = page.getByRole("list", { name: "Values that are not saved" });
  await expect(unsaved).toContainText("is no date");
  await unsaved.getByRole("button", { name: "Discard" }).click();
  await expect(due).toHaveText(was);

  await cellOf(page, "Sand", 0).click();
  await expect(page.getByRole("textbox", { name: "Name of Sand" })).toBeFocused();
  await titleField(page).click();
  await expect(titleField(page)).toBeFocused();
  await page.reload();
  await expect(due).toHaveText(was);
});

test("a row is moved and put in the trash from its menu, and is back with one press", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.made));
  await expect.poll(() => rowNames(page)).toHaveLength(4);
  const [first = "", second = "", ...rest] = await rowNames(page);
  await cellOf(page, first, 0).hover();
  await cellOf(page, second, 0).hover();
  await page.getByRole("button", { name: `Actions for ${second}` }).click();
  await page.getByRole("menuitem", { name: "Move up" }).click();
  await expect.poll(() => rowNames(page)).toEqual([second, first, ...rest]);
  await page.getByRole("button", { name: `Actions for ${second}` }).click();
  await page.getByRole("menuitem", { name: "Move to trash" }).click();
  await expect.poll(() => rowNames(page)).toEqual([first, ...rest]);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => rowNames(page)).toEqual([second, first, ...rest]);
  await page.reload();
  await expect.poll(() => rowNames(page)).toEqual([second, first, ...rest]);
});

test("a row beside its table closes with Escape, and the keyboard is on the row again", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Table");
  await cellOf(page, "Sand", 1).click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Enter");
  const beside = page.getByRole("complementary", { name: "Row" });
  await expect(beside.getByRole("textbox", { name: "Title" })).toHaveValue("Sand");
  await page.keyboard.press("Escape");
  await expect(beside).toHaveCount(0);
  await expect(cellOf(page, "Sand", 0)).toBeFocused();
});

test("at 400 % there are rows and cards to be seen, and not only their headers", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.setViewportSize({ width: 340, height: 215 });
  await page.goto(pageAddress(known.tasks));
  await showView(page, "Table");
  await expectFits(page);
  await cellOf(page, "Buy paint", 0).scrollIntoViewIfNeeded();
  await expect(cellOf(page, "Buy paint", 0)).toBeInViewport({ ratio: 0.9 });
  await showView(page, "Board");
  const card = page.getByRole("button", { name: /^Sand/ });
  await card.scrollIntoViewIfNeeded();
  await expect(card).toBeInViewport({ ratio: 0.9 });
});

test("on a phone the names stay in sight, and a row opens as a page", async ({ browser, page }) => {
  await signIn(page, ana);
  const phone = await newPerson(browser, {
    storageState: await page.context().storageState(),
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
  });
  await phone.goto(pageAddress(known.tasks));
  await expect(table(phone)).toBeVisible();
  await expectFits(phone);
  const name = cellOf(phone, "Paint", 0);
  const before = await name.boundingBox();
  await phone.evaluate("document.querySelector('[role=grid]').parentElement.scrollLeft = 200");
  await expect.poll(async () => (await name.boundingBox())?.x).toBe(before?.x);
  await name.tap();
  await expect(titleField(phone)).toHaveValue("Paint");
  await expect(phone.getByRole("button", { name: "Status: Done" })).toBeVisible();
});
