import { expect, test } from "@playwright/test";

import { claim, expectFits, pathOf, signIn } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { makeDatabase } from "./support/databases.ts";
import { pageAddress, teamSpace } from "./support/pages.ts";
import {
  GONE,
  inside,
  linkAction,
  main,
  makeLink,
  newLink,
  publicPart,
  shownAddress,
  title,
  visitor,
} from "./public-links-page.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const known = { tasks: "", address: "" };

test("1. a link of a database shows its rows by name alone, until somebody turns its values on", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  known.tasks = await makeDatabase(
    page,
    {
      title: "Garden",
      space_id: await teamSpace(page, "General"),
      columns: [
        { name: "Status", kind: "select", options: ["To do", "Done"] },
        { name: "Shop", kind: "url" },
        { name: "Who", kind: "person" },
      ],
    },
    [
      { title: "Order seeds", values: { Status: "Done", Shop: "https://example.org/seeds" } },
      { title: "Dig the beds", values: { Status: "To do", Who: "me" } },
      { title: "Compost", values: { Status: "To do" } },
    ],
    [
      { name: "Still to do", filters: [{ property: "Status", is: "any_of", value: ["To do"] }] },
      { name: "By status", layout: "board", group_by: "Status" },
    ],
  );
  await page.goto(pageAddress(known.tasks));
  const part = await publicPart(page, "Garden");
  await makeLink(page, part, "For the club");
  const dialog = shownAddress(page);
  known.address = pathOf(await dialog.getByLabel("Address").inputValue());
  await dialog.getByRole("button", { name: "Done" }).click();

  const { page: theirs } = await visitor(browser);
  await theirs.goto(known.address);
  await expect(inside(theirs).getByRole("link")).toHaveText([
    "Order seeds",
    "Dig the beds",
    "Compost",
  ]);
  await expect(main(theirs)).not.toContainText("Status");
  await theirs.context().close();

  await linkAction(page, part, "the link “For the club”", "Change…");
  const form = page.getByRole("dialog", { name: "Change the link “For the club”" });
  const values = form.getByRole("switch", { name: "Show columns and values" });
  await expect(values).not.toBeChecked();
  await values.click();
  await form.getByRole("button", { name: "Save" }).click();
  await expect(part).toContainText("with the columns and values of databases");
  await expect(newLink(part)).toBeVisible();
});

test("2. a visitor reads the views, and what a row has", async ({ browser }) => {
  const { page, asked } = await visitor(browser);
  await page.goto(known.address);
  const table = page.getByRole("table");
  const names = table.getByRole("rowheader");
  await expect(names).toHaveText(["Order seeds", "Dig the beds", "Compost"]);
  await expect(table.getByRole("row").nth(2)).toContainText("Ana");
  await expect(inside(page)).toHaveCount(0);
  await expectAccessibleAtEverySize(page);
  await expectFits(page);

  await page.getByRole("button", { name: "Still to do" }).click();
  await expect(names).toHaveText(["Dig the beds", "Compost"]);
  await page.getByRole("button", { name: "By status" }).click();
  await expect(page.getByRole("heading", { level: 3 })).toHaveText(["To do 2", "Done 1"]);

  await page.getByRole("link", { name: "Order seeds" }).click();
  await expect(title(page, "Order seeds")).toBeFocused();
  const values = page.getByRole("definition");
  await expect(values.first()).toHaveText("Done");
  const shop = values.getByRole("link", { name: /^example\.org\/seeds/ });
  await expect(shop).toHaveAttribute("href", "https://example.org/seeds");
  await expect(shop).toHaveAttribute("rel", "noopener noreferrer nofollow");
  await expectAccessibleAtEverySize(page);
  // Nobody is asked anything by any other way, and no answer has the address of a person in it.
  expect(asked.filter((url) => new URL(url).pathname.startsWith("/api/workspaces"))).toEqual([]);
  await expect(page.locator("body")).not.toContainText(ana.email);
  // Nor do they load the two files that only the screens of members need.
  expect(asked.filter((url) => /\/assets\/(?:small|forms)-/.test(url))).toEqual([]);
  await page.context().close();
});

test("3. the link is ended from the list of the workspace", async ({ page, browser }) => {
  await signIn(page, ana);
  await page.goto("/w/family/settings/links");
  const called = "the public link “For the club” of “Garden”";
  await page.getByRole("button", { name: `Actions for ${called}` }).click();
  await page.getByRole("menuitem", { name: "End link…" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "End link" }).click();
  await expect(page.getByText("No public links")).toBeVisible();
  const { page: theirs } = await visitor(browser);
  await theirs.goto(known.address);
  await expect(theirs.getByText(GONE)).toBeVisible();
  await theirs.context().close();
});
