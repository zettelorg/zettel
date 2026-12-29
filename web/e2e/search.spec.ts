import { expect, test, type Page } from "@playwright/test";

import { call, claim, expectFits, newPerson, read, signIn, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, join, makePage, menuOf, pageAddress, teamSpace, tree } from "./support/pages.ts";
import { comeToRest } from "./support/rest.ts";
import {
  answer,
  box,
  group,
  hit,
  holdAnswer,
  inText,
  line,
  marked,
  nodes,
  openSwitcher,
  SEARCH,
  selected,
} from "./support/search.ts";

/**
 * Search in the text of pages, from the quick switcher.
 *
 * The first part gives the server's answers itself: it is about what the browser does with them,
 * when they come late, and how they look. The second part asks the server.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tidy otter marmalade" };
const W = "/api/workspaces/{workspace_id}";

test.describe("with answers that the test gives", () => {
  test("what the server finds comes last, and a late answer moves nothing", async ({ page }) => {
    await claim(page, ana, "Family");
    const space_id = await teamSpace(page, "General");
    for (const title of ["Apple pie", "Minutes of May", "Annual leave", "שלום עולם"]) {
      await makePage(page, title, { in: "space", space_id });
    }
    await page.reload();
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    const release = await holdAnswer(page, () => [
      hit(all.get("Minutes of May")),
      hit(all.get("Apple pie")),
    ]);

    await openSwitcher(page);
    await page.keyboard.type("apple");
    await expect(selected(page)).toHaveText(/^Apple pie/);
    await comeToRest(page);
    const before = await selected(page).boundingBox();
    // The answer arrives: one row below, the page found by its title not again, nothing moved.
    release();
    await expect(inText(page)).toHaveText([/^Minutes of May/]);
    await expect(selected(page)).toHaveText(/^Apple pie/);
    expect(await selected(page).boundingBox()).toEqual(before);

    await page.keyboard.press("Enter");
    await expect(heading(page, "Apple pie")).toBeFocused();
  });

  test("Enter before the answer opens the first page the server then finds", async ({ page }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    const release = await holdAnswer(page, () => [
      hit(all.get("Annual leave")),
      hit(all.get("Minutes of May")),
    ]);
    await openSwitcher(page);
    await page.keyboard.type("vacation");
    await page.keyboard.press("Enter");
    release();
    await expect(heading(page, "Annual leave")).toBeFocused();
  });

  test("a row says where the page is, what was found, and why, in both themes and on a phone", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    const long = "we book every vacation two weeks ahead, and whoever is away for longer than ";
    await answer(page, () => [
      hit(all.get("Annual leave"), {
        name: marked("", "Vacation", ""),
        path: [{ step: "space", name: "General" }, { step: "hidden" }],
        snippet: { parts: marked(long, "three weeks", " asks first"), start: "cut", end: "cut" },
        reason: { why: "without", words: ["policy"] },
      }),
      hit(all.get("שלום עולם"), {
        snippet: {
          parts: marked("", "שלום", " לכולם, זה דף בעברית"),
          start: "whole",
          end: "whole",
        },
      }),
    ]);
    await openSwitcher(page);
    await page.keyboard.type("vacation policy");
    const rows = inText(page);
    await expect(rows).toHaveCount(2);
    await expect(rows.first()).toContainText("Annual leave also Vacation");
    await expect(rows.first()).toContainText("General / …");
    await expect(rows.first()).toContainText("Without “policy”");
    await expect(rows.first().locator("mark")).toHaveText(["Vacation", "three weeks"]);
    await expect(selected(page)).toHaveText(/^Annual leave/);
    await expectAccessible(page);

    await page.setViewportSize({ width: 390, height: 844 });
    await expect(rows).toHaveCount(2);
    await expectFits(page);
    // The filters scroll inside the palette, and do not make it wider than the screen.
    const size = await page.getByRole("dialog", { name: "Find a page" }).boundingBox();
    expect(size).toMatchObject({ x: 0, width: 390 });
    const bar = await group(page, "Filters").boundingBox();
    expect(bar).toMatchObject({ x: 0, width: 390 });
    // Every filter is on the screen: one beyond the edge is one that nobody finds.
    const buttons = group(page, "Filters").getByRole("button");
    for (const button of await buttons.all()) {
      const place = await button.boundingBox();
      expect((place?.x ?? 0) + (place?.width ?? 0)).toBeLessThanOrEqual(390);
      expect(place?.x).toBeGreaterThanOrEqual(0);
    }
    // And the box says all of what it is for: its hint is no wider than the box.
    const cut: unknown = await page.evaluate(`(() => {
      const input = document.querySelector('[role="combobox"]');
      const pen = document.createElement("canvas").getContext("2d");
      pen.font = getComputedStyle(input).font;
      return pen.measureText(input.placeholder).width > input.clientWidth;
    })()`);
    expect(cut).toBe(false);
    // Nothing of a row is wider than the list, in either direction of writing.
    const overflow: unknown = await page.evaluate(
      `[...document.querySelectorAll('[role="option"]')].map((row) => row.scrollWidth - row.clientWidth)`,
    );
    expect(overflow).toEqual([0, 0, 0]);
  });

  test("a filter is chosen with its button or by its name, and taken back with Backspace", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const workspace_id = await workspaceId(page, "family");
    const made = await call(page, `POST ${W}/tags`, {
      path: { workspace_id },
      body: { name: "recipes", color: "green" },
    });
    expect(made.status, JSON.stringify(made.body)).toBe(201);
    const all = await nodes(page);
    const asked = await answer(page, () => [hit(all.get("Apple pie"))]);

    await openSwitcher(page);
    await group(page, "Filters").getByRole("button", { name: "Tag filter" }).click();
    await expect(box(page)).toHaveValue("tag:");
    await expect(box(page)).toBeFocused();
    await expect(group(page, "Tags").getByRole("option")).toHaveText(["recipes"]);
    await page.keyboard.press("Enter");
    const chosen = group(page, "Filters").getByRole("button", { name: /^Remove filter/ });
    await expect(chosen).toHaveAccessibleName("Remove filter: Tag: recipes");
    // Without any words the server lists the pages of the tag.
    await expect(group(page, "Results").getByRole("option")).toHaveText([/^Apple pie/]);
    expect(read(asked.at(-1), "sort")).toBe("edited_newest");

    await page.keyboard.type("edited:week pie");
    await expect(chosen).toHaveCount(2);
    await expect(box(page)).toHaveValue("pie");
    await expectAccessible(page);

    await page.keyboard.press("Home");
    await page.keyboard.press("Backspace");
    await expect(chosen).toHaveCount(1);
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Escape");
    await expect(chosen).toHaveCount(0);
    await expect(box(page)).toBeFocused();
  });

  test("a title that only resembles what was typed is shown while the server is silent, and stays put when it answers", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    const all = await nodes(page);
    const release = await holdAnswer(page, () => [hit(all.get("Minutes of May"))]);
    await openSwitcher(page);
    await page.keyboard.type("aple pie");
    // No title has "aple". After a moment without an answer the one that comes close is listed,
    // under a heading that says what it is, and Enter would not open it yet.
    const similar = group(page, "Similar titles").getByRole("option");
    await expect(similar).toHaveText([/^Apple pie/]);
    await expect(selected(page)).toHaveCount(0);
    await expect(line(page, "Nothing found")).toHaveCount(0);
    const before = await similar.first().boundingBox();
    await expectAccessible(page);

    // The server has a page with all that was typed: it comes below, and is the one Enter opens.
    release();
    await expect(inText(page)).toHaveText([/^Minutes of May/]);
    await expect(similar).toHaveText([/^Apple pie/]);
    expect(await similar.first().boundingBox()).toEqual(before);
    await expect(selected(page)).toHaveText(/^Minutes of May/);
    await page.keyboard.press("Enter");
    await expect(heading(page, "Minutes of May")).toBeFocused();
  });

  test("when the server cannot answer the list says so, and titles still open", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    await page.route(SEARCH, (route) => route.abort());
    await openSwitcher(page);
    await page.keyboard.type("apple");
    await expect(
      line(page, "The server did not answer, so the text of pages was not searched."),
    ).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(heading(page, "Apple pie")).toBeFocused();
  });
});

test.describe("against the server's own search", () => {
  /** Writes `text` into the page with this id, as Ana. */
  async function write(page: Page, id: string, text: string): Promise<void> {
    await page.goto(pageAddress(id));
    const body = page.getByRole("textbox", { name: "Page text" });
    await body.click();
    await page.keyboard.type(text);
  }

  /**
   * Waits until a search finds something. The server reads a page a moment after it was changed, and
   * an open list keeps what it was told for a while.
   */
  async function searchable(
    page: Page,
    text: string,
    filters: { filter: "tag"; tag_id: string }[] = [],
  ) {
    const workspace_id = await workspaceId(page, "family");
    const found = async () => {
      const { body } = await call(page, `POST ${W}/search`, {
        path: { workspace_id },
        body: { text, typing: "complete", filters, sort: "best" },
      });
      return JSON.stringify(body).includes('"hits":[{');
    };
    await expect.poll(found, { timeout: 15_000 }).toBe(true);
  }

  test("what is typed into a page is found in another browser", async ({ page, browser }) => {
    await signIn(page, ana);
    const bobs = await join(page, browser, bob, "member");
    const space_id = await teamSpace(page, "General");
    const id = await makePage(page, "Garden", { in: "space", space_id });
    await write(page, id, "The quince tree needs pruning in February.");

    await expect(tree(bobs)).toBeVisible();
    await searchable(bobs, "quince");
    await openSwitcher(bobs);
    await bobs.keyboard.type("quince");
    await expect(inText(bobs).first()).toContainText("Garden");
    await expect(inText(bobs).first().locator("mark")).toHaveText(["quince"]);
    await bobs.context().close();
  });

  test("a page that is taken away meanwhile leaves the open list", async ({ page, browser }) => {
    await signIn(page, ana);
    const bobs = await newPerson(browser);
    await signIn(bobs, bob);
    await expect(tree(bobs)).toBeVisible();
    await openSwitcher(bobs);
    await bobs.keyboard.type("quince");
    await expect(inText(bobs)).toHaveText([/^Garden/]);
    await menuOf(page, "Garden", "Move to trash");
    await expect(inText(bobs)).toHaveCount(0);
    await bobs.context().close();
  });

  test("a misspelt word, another name, and a date written another way all find their page", async ({
    page,
  }) => {
    await signIn(page, ana);
    const space_id = await teamSpace(page, "General");
    const workspace_id = await workspaceId(page, "family");
    const id = await makePage(page, "Annual leave rules", { in: "space", space_id });
    const named = await call(page, `PATCH ${W}/pages/{page_id}`, {
      path: { workspace_id, page_id: id },
      body: { edit: "set_other_names", names: ["Vacation"] },
    });
    expect(named.status, JSON.stringify(named.body)).toBe(200);
    await write(page, id, "Whoever is abroad on 2026-12-24 tells the secretary.");

    await searchable(page, "secretary");
    await openSwitcher(page);

    for (const [typed, shown] of [
      ["secretery", "Found with another spelling"],
      ["vacation", "also Vacation"],
      ["24 December 2026", "2026-12-24"],
    ] as const) {
      const row = page.getByRole("option", { name: /^(?!New page).*Annual leave rules/ });
      await page.keyboard.press("Control+a");
      await page.keyboard.type(typed);
      await expect(row).toContainText(shown);
    }
  });

  test("a misspelt title finds its page as a similar one, unless a page has the word as it was typed", async ({
    page,
  }) => {
    await signIn(page, ana);
    await expect(tree(page)).toBeVisible();
    await openSwitcher(page);
    // Nothing in the workspace has "aple": the server has no page with all of it, and says so.
    await page.keyboard.type("aple pie");
    const similar = group(page, "Similar titles").getByRole("option");
    await expect(similar.first()).toHaveText(/^Apple pie/);
    await expect(selected(page)).toHaveText(/^Apple pie/);
    await expect(line(page, "Nothing found")).toHaveCount(0);
    await page.keyboard.press("Enter");
    await expect(heading(page, "Apple pie")).toBeFocused();

    // A page with that very word in its text is what was meant, and not the title that resembles it.
    const space_id = await teamSpace(page, "General");
    const id = await makePage(page, "Spelling", { in: "space", space_id });
    await write(page, id, "Words I get wrong: aple, recieve.");
    // By a word that nothing else comes close to: "aple" alone finds the pie by guessing.
    await searchable(page, "recieve");
    await openSwitcher(page);
    await page.keyboard.type("aple");
    await expect(inText(page).first()).toHaveText(/^Spelling/);
    await expect(selected(page)).toHaveText(/^Spelling/);
  });

  test("a tag and a person narrow the list, and each alone lists its pages", async ({ page }) => {
    await signIn(page, ana);
    const workspace_id = await workspaceId(page, "family");
    const space_id = await teamSpace(page, "General");
    const page_id = await makePage(page, "Orchard", { in: "space", space_id });
    await write(page, page_id, "The quince stands beside the plum.");
    const tags = await call(page, `GET ${W}/tags`, { path: { workspace_id } });
    const known: unknown[] = Array.isArray(tags.body) ? tags.body : [];
    const tag = known[0];
    const tagged = await call(page, `PUT ${W}/pages/{page_id}/tags/{tag_id}`, {
      path: { workspace_id, page_id, tag_id: read(tag, "id") },
    });
    expect(tagged.status).toBe(204);

    const results = group(page, "Results").getByRole("option");
    const chosen = group(page, "Filters").getByRole("button", { name: /^Remove filter/ });
    await searchable(page, "plum", [{ filter: "tag", tag_id: read(tag, "id") }]);
    await openSwitcher(page);
    await page.keyboard.type("tag:recipes ");
    await expect(results).toHaveText([/^Orchard/]);
    await page.keyboard.type("by:me quince");
    await expect(chosen).toHaveCount(2);
    await expect(results).toHaveText([/^Orchard/]);
    await page.keyboard.press("Control+a");
    await page.keyboard.type("walnut");
    await expect(line(page, "Nothing found with these filters.")).toBeVisible();
  });
});
