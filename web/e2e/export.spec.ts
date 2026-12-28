import { readFile } from "node:fs/promises";

import { expect, test, type Download, type Page } from "@playwright/test";

import { claim, signIn } from "./support/app.ts";
import { heading, makePage, pageAddress, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

// The second test exports what the first one made.
test.describe.configure({ mode: "serial" });

/** What a click saves: the file is written while the server sends it, and the app stays where it is. */
async function saved(page: Page, click: () => Promise<void>): Promise<Download> {
  const app = page.url();
  const download = page.waitForEvent("download");
  await click();
  const file = await download;
  expect(page.url()).toBe(app);
  return file;
}

/**
 * The archive, once all of it is there. The names of its entries stand in it as they are, so a test
 * can look for them without unpacking, and a whole archive ends with the end of its directory.
 */
async function archive(download: Download): Promise<Buffer> {
  const zip = await readFile(await download.path());
  expect(zip.subarray(0, 4).toString("latin1")).toBe("PK\u0003\u0004");
  expect(zip.subarray(-22, -18).toString("latin1")).toBe("PK\u0005\u0006");
  return zip;
}

test("1. a page is exported from its menu, with the pages below it and no others", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const trip = await makePage(page, "Trip", general);
  await makePage(page, "Packing list", { in: "page", page_id: trip });
  await makePage(page, "Elsewhere", general);

  await page.goto(pageAddress(trip));
  await expect(heading(page, "Trip")).toBeVisible();
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: "Export", exact: true }).click();
  const markdown = page.getByRole("menuitem", { name: "As Markdown", exact: true });
  const download = await saved(page, () => markdown.click());
  expect(download.suggestedFilename()).toBe("Trip.zip");

  const zip = await archive(download);
  for (const name of ["Trip.md", "Trip/Packing list.md", "zettel/export.json"]) {
    expect(zip.includes(name), name).toBe(true);
  }
  expect(zip.includes("Elsewhere")).toBe(false);
  expect(zip.includes("index.html")).toBe(false);
});

test("2. the settings export every page of the workspace, to read in a browser", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto("/w/family/settings/general");
  const section = page.getByRole("region", { name: "Export" });
  await expect(section).toContainText("The export has the pages that you can open.");
  const html = section.getByRole("link", { name: "As HTML", exact: true });
  const download = await saved(page, () => html.click());
  expect(download.suggestedFilename()).toBe("Family.zip");

  const zip = await archive(download);
  for (const name of [
    "index.html",
    "General/Trip.html",
    "General/Trip/Packing list.html",
    "General/Elsewhere.html",
    "zettel/export.json",
  ]) {
    expect(zip.includes(name), name).toBe(true);
  }
  expect(zip.includes("Trip.md")).toBe(false);
});

test("3. a space is exported from the list of spaces", async ({ page }) => {
  await signIn(page, ana);
  await page.goto("/w/family/settings/spaces");
  await page.getByRole("button", { name: "Actions for General" }).click();
  await page.getByRole("menuitem", { name: "Export", exact: true }).click();
  const markdown = page.getByRole("menuitem", { name: "As Markdown", exact: true });
  const download = await saved(page, () => markdown.click());
  expect(download.suggestedFilename()).toBe("General.zip");

  const zip = await archive(download);
  for (const name of ["Trip.md", "Trip/Packing list.md", "Elsewhere.md"]) {
    expect(zip.includes(name), name).toBe(true);
  }
  // A space is its pages: it has no folder of its own in its export.
  expect(zip.includes("General/")).toBe(false);
});
