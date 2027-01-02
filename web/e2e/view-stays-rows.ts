import { expect, type Locator, type Page } from "@playwright/test";

import { write } from "./public-links-page.ts";
import { makeDatabase } from "./support/databases.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";
import { goTo, text, TWO_FRAMES } from "./view-stays-page.ts";

const lines = (name: string) => Array.from({ length: 30 }, (_, n) => `Line ${name}${n}.`);
const aRow = (page: Page) => text(page).getByText("Row 3.", { exact: true });

/** From now on nothing arrives of the rows of any database, until the result is called. */
async function holdRows(page: Page): Promise<() => Promise<void>> {
  let arrives: () => void = () => undefined;
  const late = new Promise<void>((resolve) => {
    arrives = resolve;
  });
  await page.route("**/databases/*/search", async (route) => {
    await late;
    await route.continue();
  });
  return async () => {
    // They were held: otherwise nothing of this would say anything.
    await expect(text(page).getByRole("status", { name: "Loading the rows" })).toBeAttached();
    await expect(aRow(page)).toHaveCount(0);
    arrives();
    await expect(aRow(page)).toBeAttached();
    await page.evaluate(TWO_FRAMES);
    await page.unroute("**/databases/*/search");
  };
}

/** The line stands where it was, and in the window, when the rows have arrived. */
async function staysFor(page: Page, line: Locator, arrive: () => Promise<void>, what: string) {
  await page.evaluate(TWO_FRAMES);
  await expect(line).toBeInViewport({ ratio: 1 });
  const was = await line.boundingBox();
  await arrive();
  expect(await line.boundingBox(), what).toEqual(was);
}

/** The rows of a database among the lines of a long page: what is read stays when they arrive, and while somebody is in them. */
export async function rowsInText(page: Page): Promise<void> {
  const space_id = await teamSpace(page, "General");
  const rows = Array.from({ length: 30 }, (_, n) => ({
    title: `Row ${n}.`,
    values: { Status: "To do" },
  }));
  const status = { name: "Status", kind: "select" as const, options: ["To do", "Done"] };
  const late = { title: "Late rows", space_id, columns: [status] };
  const database = await makeDatabase(page, late, rows, [
    { name: "Board", layout: "board", group_by: "Status" },
  ]);
  const id = await makePage(page, "With rows", { in: "space", space_id });
  const shown = `[Late rows](zettel:page/${database} "database")`;
  await write(page, id, [...lines("a"), shown, ...lines("b")].join("\n\n"));

  // Nobody knows yet how high the rows are, and the reader is far below them.
  const first = await holdRows(page);
  await page.goto(pageAddress(id));
  const below = text(page).getByText("Line b9.");
  await expect(below).toBeAttached();
  await goTo(below);
  await staysFor(page, below, first, "the rows arrive above");

  // With the next visit the reader has the block in front of them, and the text below it.
  const size = page.viewportSize();
  if (size === null) throw new Error("This window has no size");
  await page.setViewportSize({ ...size, height: 1700 });
  for (const layout of ["Table", "Board"]) {
    await text(page).getByRole("tab", { name: layout }).click();
    await expect(aRow(page)).toBeVisible();
    await page.evaluate(TWO_FRAMES);
    const again = await holdRows(page);
    await page.reload();
    await expect(text(page).getByText("Line a29.")).toBeAttached();
    await goTo(text(page).getByText("Line a29."));
    const next = text(page).getByText("Line b0.");
    await staysFor(page, next, again, `the rows arrive in front of the reader: ${layout}`);
  }
  await page.setViewportSize(size);
  await text(page).getByRole("tab", { name: "Table" }).click();
  const name = text(page).getByRole("gridcell", { name: "Row 3." });
  await expect(name).toBeVisible();

  // What is done in the rows leaves the text where it is.
  const above = text(page).getByText("Line a29.");
  await goTo(above);
  await page.evaluate(TWO_FRAMES);
  const before = await above.boundingBox();
  const stays = async (what: string) => {
    await page.evaluate(TWO_FRAMES);
    expect(await above.boundingBox(), what).toEqual(before);
  };
  await name.click();
  await page.keyboard.press("Escape");
  await expect(name).toBeFocused();
  await stays("a cell is left with Escape");
  await page.getByRole("button", { name: "Actions for Row 3." }).click();
  await expect(page.getByRole("menu")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await stays("the menu of a row is closed");
  await page.keyboard.press("Escape");
  await expect(text(page)).toBeFocused();
  await stays("the rows are left with Escape");
}
