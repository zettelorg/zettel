import { expect, test } from "@playwright/test";

import { claim, signIn } from "./support/app.ts";
import { heading, makePage, teamSpace, tree } from "./support/pages.ts";
import { expectAccessible } from "./support/axe.ts";
import { comeToRest } from "./support/rest.ts";
import {
  group,
  hit,
  holdAnswer,
  holdSimilar,
  nodes,
  openSwitcher,
  pagesFound,
  selected,
} from "./support/search.ts";
import { searchable, write } from "./support/typed.ts";

/**
 * The one list of the quick switcher: what Enter opens is the best page of all, and nothing that
 * comes later moves a row that somebody may be about to press.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const snippetOf = (text: string) => ({
  parts: [{ text, emphasis: "plain" as const }],
  start: "whole" as const,
  end: "whole" as const,
  heading: null,
});

test("Enter opens the best page, whoever found it, and a page is found by where it is", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  const space_id = await teamSpace(page, "General");
  // Two pages with one title. Only the page above says which is which.
  for (const above of ["Kitchen", "Workshop"]) {
    const parent = await makePage(page, above, { in: "space", space_id });
    const id = await makePage(page, "Budget", { in: "page", page_id: parent });
    await write(page, id, `${above === "Kitchen" ? "Cupboards" : "Planks"} and paint.`);
  }
  // One word of it in a title, and all of it in a text.
  const id = await makePage(page, "Letters", { in: "space", space_id });
  await write(page, id, "The ferry leaves at noon, the timetable is behind the door.");
  await makePage(page, "Timetable of the school", { in: "space", space_id });
  await searchable(page, "ferry timetable");

  await openSwitcher(page);
  await page.keyboard.type("budget workshop");
  await expect(selected(page)).toContainText("Planks and paint.");
  await expect(selected(page)).toContainText("General / Workshop");
  await page.keyboard.press("Enter");
  await expect(heading(page, "Budget")).toBeFocused();
  await expect(page.getByRole("navigation", { name: "Breadcrumb" })).toContainText("Workshop");

  await openSwitcher(page);
  await page.keyboard.type("ferry timetable");
  await expect(selected(page)).toHaveText(/^Letters/);
  // What only makes a page is below everything that was found.
  const rows = page.getByRole("option");
  await expect(rows.last()).toHaveText(/^New page “ferry timetable”/);
  await expect(rows.nth(1)).toHaveText(/^Timetable of the school/);
  await page.keyboard.press("Enter");
  await expect(heading(page, "Letters")).toBeFocused();
});

test("a row under the pointer stays there when the server answers", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const all = await nodes(page);
  const release = await holdAnswer(page, () => [
    hit(all.get("Letters"), { snippet: snippetOf("the timetable is behind the door") }),
    hit(all.get("Timetable of the school"), { snippet: snippetOf("the timetable of term two") }),
  ]);
  await openSwitcher(page);
  await page.keyboard.type("timetable");
  const row = pagesFound(page).filter({ hasText: "Timetable of the school" });
  await row.hover();
  await comeToRest(page);
  const before = await row.boundingBox();
  release();
  await expect(pagesFound(page).filter({ hasText: "Letters" })).toBeVisible();
  expect(await row.boundingBox()).toEqual(before);
  await row.click();
  await expect(heading(page, "Timetable of the school")).toBeFocused();
});

test("similar pages come below everything, and move no row", async ({ page }) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const all = await nodes(page);
  const like = { reason: { why: "by_meaning" }, certainty: "guessed" } as const;
  const show = await holdSimilar(
    page,
    () => [hit(all.get("Timetable of the school"))],
    () => [
      hit(all.get("Timetable of the school"), like),
      hit(all.get("Letters"), { ...like, snippet: snippetOf("The ferry leaves at noon") }),
    ],
  );
  await openSwitcher(page);
  const asked = page.waitForRequest(
    (request) => request.postData()?.includes('"typing":"complete"') === true,
  );
  await page.keyboard.type("timetable");
  // Asked for once the typing has rested, and everything else is there by then.
  await asked;
  const rows = page.getByRole("option");
  await rows.last().hover();
  await comeToRest(page);
  const count = await rows.count();
  const before = await Promise.all((await rows.all()).map((row) => row.boundingBox()));
  show();
  const similar = group(page, "Similar pages").getByRole("option");
  await expect(similar).toHaveCount(1);
  await expect(similar).toHaveText(/^Letters.*The ferry leaves at noon$/);
  const above = (await rows.all()).slice(0, count);
  expect(await Promise.all(above.map((row) => row.boundingBox()))).toEqual(before);
  await expect(selected(page)).not.toContainText("Letters");
  await expectAccessible(page);
  await similar.click();
  await expect(heading(page, "Letters")).toBeFocused();
});
