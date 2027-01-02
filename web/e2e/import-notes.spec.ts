import { expect, test } from "@playwright/test";

import { claim, expectFits, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, row } from "./support/pages.ts";
import { asFile, notion, vault } from "./support/trilium-export.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

test("a vault of Obsidian that somebody has zipped becomes pages that link to each other", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await page.goto("/w/family/settings/import");
  const step = (name: string) => page.getByRole("heading", { level: 2, name });
  await page.getByLabel("The ZIP file of the export").setInputFiles(asFile("Notes.zip", vault()));
  await expect(step("What will be imported")).toBeVisible({ timeout: 30_000 });
  // Two notes and their folder.
  await expect(page.getByText("“Notes.zip” holds 3 notes.")).toBeVisible();
  await expect(page.getByText("the settings and the trash of Obsidian")).toBeVisible();
  await expectFits(page);
  await expectAccessible(page);
  await page.getByRole("button", { name: /^Import 3 pages/ }).click();
  await expect(step("Your notes are here")).toBeVisible({ timeout: 60_000 });

  await page.getByRole("link", { name: "“Imported from Obsidian”" }).click();
  await expect(heading(page, "Imported from Obsidian")).toBeVisible();
  await row(page, "Imported from Obsidian").press("ArrowRight");
  await row(page, "Trip").click();
  await expect(heading(page, "Trip")).toBeVisible();
  const text = page.getByRole("main");
  await expect(text.getByRole("img", { name: "map.png" })).toBeVisible();
  await expect(text).toContainText("Pack light");
  await expect(text).not.toContainText("nobody sees this");
  await text.getByRole("link", { name: "Soup" }).click();
  await expect(heading(page, "Soup")).toBeVisible();
  await expect(text).toContainText("Water and salt.");

  // Some time later there is one more note, and whose folder that is says the person.
  await page.goto("/w/family/settings/import");
  const later = vault(["Kitchen/Bread.md", "Flour."]);
  await page.getByLabel("The ZIP file of the export").setInputFiles(asFile("Notes.zip", later));
  await expect(page.getByText("the folder that was imported")).toBeVisible({ timeout: 30_000 });
  await page.getByRole("radio", { name: "Go on with that import" }).check();
  await expectFits(page);
  await expectAccessible(page);
  await page.getByRole("button", { name: /^Import 1 page/ }).click();
  await expect(step("Your notes are here")).toBeVisible({ timeout: 60_000 });
});

test("an export of Notion becomes pages and a database with its rows", async ({ page }) => {
  await signIn(page, ana);
  await page.goto("/w/family/settings/import");
  const step = (name: string) => page.getByRole("heading", { level: 2, name });
  await page.getByLabel("The ZIP file of the export").setInputFiles(asFile("Notion.zip", notion()));
  await expect(step("What will be imported")).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText("“Notion.zip” holds 4 pages.")).toBeVisible();
  await expect(
    page.getByText(/Columns of databases whose kind this export does not say/),
  ).toBeVisible();
  await expectFits(page);
  await expectAccessible(page);
  await page.getByRole("button", { name: /^Import 4 pages/ }).click();
  await expect(step("Your pages are here")).toBeVisible({ timeout: 60_000 });

  await page.getByRole("link", { name: "“Imported from Notion”" }).click();
  await row(page, "Imported from Notion").press("ArrowRight");
  await row(page, "Trip").last().click();
  const text = page.getByRole("main");
  await expect(text).toContainText("Pack light");
  await text.getByRole("link", { name: "Packing" }).first().click();
  await expect(heading(page, "Packing")).toBeVisible();
  await expect(text.getByRole("row", { name: "Boots Yes 2" })).toBeVisible();
  await expect(text.getByRole("row", { name: "Socks No 5" })).toBeVisible();
  // The page of a row has what was written on it.
  await text.getByRole("button", { name: "Open Boots" }).click();
  await expect(page.getByText("The old ones.")).toBeVisible();
});
