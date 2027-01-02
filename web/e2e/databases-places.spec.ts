import { expect, type Page, test } from "@playwright/test";

import { claim, signIn } from "./support/app.ts";
import { cellOf, dragTo, makeDatabase, rowNames, rowOf, table } from "./support/databases.ts";
import { makePage, pageAddress, row, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const MANY = 60;

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const known = { long: "", jobs: "", trip: "" };

const nameCell = (name: string) => `[role="gridcell"][data-row][aria-label="${name}"]`;
const placeStored = (page: Page) =>
  page.waitForResponse((answer) => /\/rows\/[^/]+$/.test(answer.url()) && answer.ok());

test("a row is dragged to another place, and is there for good", async ({ page }) => {
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  const rows = Array.from({ length: MANY }, (_, n) => ({ title: `Row ${n}.` }));
  known.long = await makeDatabase(page, { title: "Long", space_id }, rows);
  await page.goto(pageAddress(known.long));
  const stored = placeStored(page);
  await dragTo(page, nameCell("Row 1."), nameCell("Row 4."));
  await stored;
  const shown = async () => (await rowNames(page)).slice(0, 6);
  // The middle of a line is its upper half or its lower one: it is beside Row 4 in any case.
  const order = await shown();
  expect(order.indexOf("Row 1.")).toBeGreaterThan(2);
  expect(order.filter((name) => name !== "Row 1.")).toEqual(
    ["Row 0.", "Row 2.", "Row 3.", "Row 4.", "Row 5."].slice(0, 5),
  );
  await expect(cellOf(page, "Row 1.", 0)).toBeFocused();
  await page.reload();
  await expect.poll(shown).toEqual(order);
  await cellOf(page, "Row 0.", 0).focus();
});

test("the table scrolls while a row is held near its edge, and one undo takes the row back", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.long));
  const around = table(page).locator("..");
  const from = await cellOf(page, "Row 0.", 0).boundingBox();
  const box = await around.boundingBox();
  if (from === null || box === null) throw new Error("the table is not drawn");
  const x = from.x + 40;
  const bottom = Math.min(box.y + box.height, page.viewportSize()?.height ?? 0);
  await page.mouse.move(x, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(x + 10, from.y + from.height, { steps: 4 });
  await page.mouse.move(x, bottom - 6, { steps: 8 });
  const last = cellOf(page, `Row ${MANY - 1}.`, 0);
  // The test tool says where a row is only while the hand moves, and a browser all the time.
  let nudge = 0;
  let stood = Number.NaN;
  await expect(async () => {
    nudge = 1 - nudge;
    await page.mouse.move(x + nudge, bottom - 6);
    await expect(last).toBeInViewport({ ratio: 1, timeout: 100 });
    // And everything around it has come to its end as well.
    const before = stood;
    stood = (await last.boundingBox())?.y ?? Number.NaN;
    expect(stood).toBe(before);
  }).toPass({ intervals: [50] });
  const end = await last.boundingBox();
  if (end === null) throw new Error("the last row is not drawn");
  const stored = placeStored(page);
  await page.mouse.move(x, end.y + end.height - 5, { steps: 4 });
  await page.mouse.move(x, end.y + end.height - 3);
  await expect(rowOf(page, `Row ${MANY - 1}.`)).toHaveAttribute("data-drop", "below");
  await page.mouse.up();
  await stored;
  await expect.poll(async () => (await rowNames(page)).at(-1)).toBe("Row 0.");
  await expect(cellOf(page, "Row 0.", 0)).toBeInViewport();
  const back = placeStored(page);
  await page.keyboard.press("ControlOrMeta+z");
  await back;
  await page.reload();
  await expect.poll(async () => (await rowNames(page))[0]).toBe("Row 0.");
});

test("a row gets the value of the group that it is dragged into, and has no place where something sorts", async ({
  page,
}) => {
  await signIn(page, ana);
  known.jobs = await makeDatabase(
    page,
    {
      title: "Jobs",
      space_id: await teamSpace(page, "General"),
      columns: [
        { name: "Status", kind: "select", options: ["To do", "Done"] },
        { name: "Points", kind: "number" },
      ],
    },
    [
      { title: "Paint", values: { Status: "To do", Points: 2 } },
      { title: "Sand", values: { Status: "To do", Points: 1 } },
      { title: "Sweep", values: { Status: "Done", Points: 3 } },
    ],
  );
  await page.goto(pageAddress(known.jobs));
  await page.getByRole("button", { name: "Points", exact: true }).click();
  await page.getByRole("menuitem", { name: "Smallest first" }).click();
  await expect.poll(() => rowNames(page)).toEqual(["Sand", "Paint", "Sweep"]);
  await dragTo(page, nameCell("Sweep"), nameCell("Sand"));
  await expect(page.getByText("The rows are sorted by Points").first()).toBeVisible();
  await page.getByRole("button", { name: "Remove the sorting" }).first().click();
  await expect.poll(() => rowNames(page)).toEqual(["Paint", "Sand", "Sweep"]);

  await page.getByRole("button", { name: "Status", exact: true }).click();
  await page.getByRole("menuitem", { name: "Group by this" }).click();
  await expect(page.getByRole("button", { name: "Fold the group" }).first()).toBeVisible();
  const stored = placeStored(page);
  await dragTo(page, nameCell("Paint"), nameCell("Sweep"));
  await stored;
  await expect(cellOf(page, "Paint", 1)).toHaveText("Done");
  await page.reload();
  await expect(cellOf(page, "Paint", 1)).toHaveText("Done");
});

test("a page with pages in it becomes a database, with its text below the table", async ({
  page,
}) => {
  await signIn(page, ana);
  const space_id = await teamSpace(page, "General");
  known.trip = await makePage(page, "Trip", { in: "space", space_id });
  for (const title of ["Tickets", "Bags"])
    await makePage(page, title, { in: "page", page_id: known.trip });
  await page.goto(pageAddress(known.trip));
  const words = page.getByRole("textbox", { name: "Page text" });
  await words.click();
  await page.keyboard.type("We leave on Friday.");
  await expect(page.getByRole("button", { name: "Page actions" })).toBeVisible();
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Turn into a database…" }).click();
  const asked = page.getByRole("alertdialog");
  await expect(asked).toContainText("The 2 pages inside it become its rows");
  await expect(asked).toContainText("This cannot be undone");
  await asked.getByRole("button", { name: "Turn into a database" }).click();
  await expect(asked).toHaveCount(0);
  await expect.poll(() => rowNames(page)).toEqual(["Tickets", "Bags"]);
  await expect(page.getByText("We leave on Friday.")).toBeVisible();
  await expect(row(page, "Trip")).toBeVisible();
  await expect(row(page, "Tickets")).toHaveCount(0);
  await page.reload();
  await expect.poll(() => rowNames(page)).toEqual(["Tickets", "Bags"]);
  await expect(page.getByText("We leave on Friday.")).toBeVisible();
});
