import { expect, type Page } from "@playwright/test";

import { write } from "./public-links-page.ts";
import { makeDatabase } from "./support/databases.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";
import { text, TWO_FRAMES } from "./view-stays-page.ts";

/** The rows of a database among the lines of a long page: what is read stays when they arrive, and while somebody is in them. */
export async function rowsInText(page: Page): Promise<void> {
  const space_id = await teamSpace(page, "General");
  const rows = Array.from({ length: 30 }, (_, n) => ({ title: `Row ${n}.` }));
  const database = await makeDatabase(page, { title: "Late rows", space_id }, rows);
  const id = await makePage(page, "With rows", { in: "space", space_id });
  const lines = (name: string) => Array.from({ length: 30 }, (_, n) => `Line ${name}${n}.`);
  const shown = `[Late rows](zettel:page/${database} "database")`;
  await write(page, id, [...lines("a"), shown, ...lines("b")].join("\n\n"));
  // Nothing is known of the rows until the reader is far below them.
  let arrives: () => void = () => undefined;
  const late = new Promise<void>((resolve) => {
    arrives = resolve;
  });
  await page.route("**/search", async (route) => {
    await late;
    await route.continue();
  });
  await page.goto(pageAddress(id));
  const read = text(page).getByText("Line b9.");
  await expect(read).toBeAttached();
  await read.evaluate('(line) => line.scrollIntoView({ block: "center" })');
  await page.evaluate(TWO_FRAMES);
  const was = await read.boundingBox();
  arrives();
  const name = text(page).getByRole("gridcell", { name: "Row 3." });
  await expect(name).toBeAttached();
  await page.evaluate(TWO_FRAMES);
  expect(await read.boundingBox(), "the rows arrive above").toEqual(was);

  // What is done in the rows leaves the text where it is.
  const above = text(page).getByText("Line a29.");
  await above.evaluate('(line) => line.scrollIntoView({ block: "start" })');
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
