import { expect, test, type Locator, type Page } from "@playwright/test";

import {
  call,
  claim,
  expectFits,
  itemsIn,
  newPerson,
  read,
  signIn,
  whoAmI,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, join, makePage, pageAddress, teamSpace, withoutReload } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const gus = { name: "Gus", email: "gus@example.org", password: "only here for the recipes" };

const W = "/api/workspaces/{workspace_id}";
const P = `${W}/pages/{page_id}`;

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { workspace: "", plan: "", notes: "", diary: "" };

/** Longer than the moment within which two presses are one, as a held key is. */
const NEW_PRESS_MS = 400;

const tags = (page: Page) => page.getByRole("region", { name: "Tags" });
const field = (page: Page) => page.getByRole("combobox", { name: "Add a tag" });

/** The names on the chips of the open page, in the order they are drawn. */
const chips = (page: Page): Locator => tags(page).getByRole("listitem");

/**
 * Waits until the row of tags says this of a change, which it does once the server has it. The chip is there before that,
 * and a browser that is closed or loads the page anew takes the request with it.
 */
const stored = (page: Page, words: string) =>
  expect(tags(page).getByRole("status").filter({ hasText: words })).toHaveCount(1);

/** The names of every tag that the person of `page` is told of. */
async function tagNames(page: Page): Promise<string[]> {
  const { body } = await call(page, `GET ${W}/tags`, { path: { workspace_id: known.workspace } });
  return itemsIn(body).map((tag) => read(tag, "name"));
}

/** Lets somebody change a page, by name. */
async function share(admin: Page, page_id: string, other: Page): Promise<void> {
  const { status } = await call(admin, `PUT ${P}/access`, {
    path: { workspace_id: known.workspace, page_id },
    body: {
      user_id: (await whoAmI(other)).id,
      level: "edit",
    },
  });
  expect(status).toBe(200);
}

test("1. tags are typed one after another, and are on the other person's screen without a reload", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  known.workspace = await workspaceId(page, "family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  known.notes = await makePage(page, "Notes", general);
  const bobs = await join(page, browser, bob, "member");
  await bobs.goto(pageAddress(known.plan));
  await expect(heading(bobs, "Plan")).toBeVisible();
  const bobStays = await withoutReload(bobs);

  await page.goto(pageAddress(known.plan));
  await field(page).click();
  // Type, Enter, type, Enter: the field is empty and has the focus after each.
  await page.keyboard.type("work");
  await expect(page.getByRole("option", { name: /New tag\s*work/ })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("");
  // Whoever hears of both at once reads them in the order of their names, and there would be nothing to keep.
  await expect(chips(bobs)).toHaveText(["work"]);
  await page.keyboard.type("Garden");
  await page.keyboard.press("Enter");
  await expect(field(page)).toBeFocused();
  await expect(chips(page)).toHaveText(["work", "Garden"]);

  // In the order they came in, as on her screen: no chip moves when the next one arrives.
  await expect(chips(bobs)).toHaveText(["work", "Garden"]);
  await bobStays();
  // Read anew, they are in the order of their names.
  await bobs.reload();
  await expect(chips(bobs)).toHaveText(["Garden", "work"]);
  expect(await tagNames(page)).toEqual(["Garden", "work"]);
  await bobs.context().close();
});

test("2. a tag that is there is found by a part of its name, and a key that is held takes one tag off at most", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.notes));
  await field(page).click();
  await page.keyboard.type("gar");
  const offer = page.getByRole("option", { name: "Garden", exact: true });
  await expect(offer).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await page.keyboard.type("WORK");
  // The one that is there, whatever its case, and no second one.
  await expect(page.getByRole("option")).toHaveText(["work"]);
  await page.keyboard.press("Enter");
  await expect(chips(page)).toHaveText(["Garden", "work"]);
  expect(await tagNames(page)).toEqual(["Garden", "work"]);

  await expect(field(page)).toHaveValue("");
  // From here on the test can put the clock of this page forward.
  await page.clock.install();
  // A key that is held marks the last tag and says so, and takes none off however long it is down.
  for (let n = 0; n < 8; n += 1) await page.keyboard.down("Backspace");
  await page.keyboard.up("Backspace");
  await expect(
    tags(page).getByText("Press Backspace again to remove the tag work."),
  ).toBeAttached();
  await expect(chips(page)).toHaveText(["Garden", "work"]);
  // Only a press of its own takes it off: one that begins a moment after the last.
  await page.clock.fastForward(NEW_PRESS_MS);
  await page.keyboard.press("Backspace");
  await expect(chips(page)).toHaveText(["Garden"]);
  await expect(field(page)).toBeFocused();

  // Enter that is held on the button of a tag takes that one, and not the one that the focus
  // moves to.
  await page.keyboard.type("work");
  await page.keyboard.press("Enter");
  await expect(chips(page)).toHaveText(["Garden", "work"]);
  // So that what is said of the next change is not what was said of the same one before.
  await stored(page, "Added the tag work.");
  await page.clock.fastForward(NEW_PRESS_MS);
  await tags(page).getByRole("button", { name: "Remove the tag work" }).focus();
  for (let n = 0; n < 8; n += 1) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await expect(chips(page)).toHaveText(["Garden"]);
  await expect(tags(page).getByRole("button", { name: "Remove the tag Garden" })).toBeFocused();
  await stored(page, "Removed the tag work.");
  // After a reload it is what the server has.
  await page.reload();
  await expect(chips(page)).toHaveText(["Garden"]);
});

test("3. nothing moves when a tag is added: the title and the text stay where they are", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.notes));
  await expect(chips(page)).toHaveText(["Garden"]);
  const top = async () => (await heading(page, "Notes").boundingBox())?.y;
  const rowTop = async () => (await field(page).boundingBox())?.y;
  const before = { title: await top(), row: await rowTop() };
  await field(page).click();
  await page.keyboard.type("ideas");
  await expect(page.getByRole("option", { name: /New tag/ })).toBeVisible();
  // The list floats over the page, and pushes nothing down.
  expect({ title: await top(), row: await rowTop() }).toEqual(before);
  await page.keyboard.press("Enter");
  await expect(chips(page)).toHaveText(["Garden", "ideas"]);
  expect({ title: await top(), row: await rowTop() }).toEqual(before);
  await stored(page, "Made the tag ideas and added it.");
});

test("4. a tag over the limit of a page is shown, taken back, and the reason is said", async ({
  page,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const full = await makePage(page, "Full", general);
  for (let n = 0; n < 100; n += 1) {
    const made = await call(page, `POST ${W}/tags`, {
      path: { workspace_id: known.workspace },
      body: { name: `t${String(n).padStart(3, "0")}` },
    });
    expect(made.status, JSON.stringify(made.body)).toBe(201);
    const put = await call(page, `PUT ${P}/tags/{tag_id}`, {
      path: { workspace_id: known.workspace, page_id: full, tag_id: read(made.body, "id") },
    });
    expect(put.status).toBe(200);
  }
  await page.goto(pageAddress(full));
  await expect(chips(page)).toHaveCount(100);
  await field(page).click();
  await page.keyboard.type("gard");
  await page.keyboard.press("Enter");
  await expect(tags(page).getByRole("alert")).toContainText("“Garden” was not added.");
  await expect(tags(page).getByRole("alert")).toContainText("100 tags");
  await expect(chips(page)).toHaveCount(100);
  await expect(field(page)).toBeFocused();
});

test("5. a guest is offered the tags of the pages they can read, and cannot make one", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.diary = await makePage(page, "Diary", general);
  const guests = await join(page, browser, gus, "guest");
  await share(page, known.notes, guests);
  await share(page, known.diary, guests);

  // Notes has "Garden" and "ideas". "work" is on Plan only, which the guest cannot open.
  expect(await tagNames(guests)).toEqual(["Garden", "ideas"]);
  await guests.goto(pageAddress(known.diary));
  await field(guests).click();
  await expect(guests.getByRole("option")).toHaveText(["Garden", "ideas"]);
  await guests.keyboard.type("work");
  await expect(guests.getByRole("option")).toHaveCount(0);
  const why =
    "No tag is called “work”. As a guest you can add the tags you see, but not make new ones.";
  // To read under the field, and said to a screen reader.
  await expect(tags(guests).locator("p").filter({ hasText: why })).toBeVisible();
  await expect(tags(guests).getByRole("status").filter({ hasText: why })).toHaveCount(1);
  await guests.keyboard.press("Enter");
  await expect(chips(guests)).toHaveCount(0);

  // A new name is not made either, and the server was not asked to.
  await field(guests).fill("brand new");
  await guests.keyboard.press("Enter");
  await expect(chips(guests)).toHaveCount(0);
  expect(await tagNames(page)).not.toContain("brand new");

  await field(guests).fill("gard");
  await guests.keyboard.press("Enter");
  await expect(chips(guests)).toHaveText(["Garden"]);
  await expectFits(guests);
  await stored(guests, "Added the tag Garden.");
  await guests.context().close();
});

test("6. the page of a tag lists its pages, and a member renames and recolours it for everybody", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const bobs = await newPerson(browser);
  await signIn(bobs, bob);
  await bobs.goto(pageAddress(known.notes));
  await expect(chips(bobs)).toHaveText(["Garden", "ideas"]);

  await page.goto(pageAddress(known.notes));
  await tags(page).getByRole("link", { name: "Garden" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Garden" })).toBeFocused();
  const list = page.getByRole("list", { name: "Pages with the tag Garden" });
  // Plan, Notes and Diary have it. The full page was refused it.
  await expect(list.getByRole("link")).toHaveText([/Plan/, /Notes/, /Diary/]);

  await page.getByRole("button", { name: "Rename" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename tag" });
  await dialog.getByLabel("Name").fill("WORK");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(
    dialog.getByText("There is a tag with this name already.", { exact: false }),
  ).toBeVisible();
  await dialog.getByLabel("Name").fill("Allotment");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Allotment" })).toBeVisible();
  await expect(chips(bobs)).toHaveText(["Allotment", "ideas"]);

  await page.getByRole("button", { name: "Colour" }).click();
  await page.getByRole("radio", { name: "Rose" }).click();
  await expect(page.getByRole("radio", { name: "Rose" })).toBeChecked();
  await page.keyboard.press("Escape");
  await page.reload();
  await page.getByRole("button", { name: "Colour" }).click();
  await expect(page.getByRole("radio", { name: "Rose" })).toBeChecked();
  await page.keyboard.press("Escape");
  await expectAccessible(page);
  await bobs.context().close();
});

test("7. only an admin deletes a tag, after a question with the number of pages", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const bobs = await newPerson(browser);
  await signIn(bobs, bob);
  await bobs.goto(pageAddress(known.notes));
  await tags(bobs).getByRole("link", { name: "Allotment" }).click();
  await expect(bobs.getByRole("button", { name: "Rename" })).toBeVisible();
  await expect(bobs.getByRole("button", { name: "Delete…" })).toHaveCount(0);
  const tagAddress = new URL(bobs.url()).pathname;
  await bobs.goto(pageAddress(known.notes));
  await expect(chips(bobs)).toHaveText(["Allotment", "ideas"]);

  await page.goto(tagAddress);
  await expect(page.getByText("On 3 pages that you can open.")).toBeVisible();
  await page.getByRole("button", { name: "Delete…" }).click();
  const question = page.getByRole("alertdialog", { name: "Delete the tag “Allotment”?" });
  await expect(question).toContainText("It is on 3 pages that you can open.");
  await question.getByRole("button", { name: "Delete tag" }).click();
  await expect(page).toHaveURL(/\/w\/family\/?$/);
  expect(await tagNames(page)).not.toContain("Allotment");

  // Off Bob's page without a reload, and its own screen says that it is not there.
  await expect(chips(bobs)).toHaveText(["ideas"]);
  await bobs.goto(tagAddress);
  await expect(bobs.getByText("This tag is not here")).toBeVisible();
  await bobs.context().close();
});

test("8. the row of tags fits a phone, with a long name and one in a script that runs the other way", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(pageAddress(known.plan));
  await field(page).click();
  const long = "a very long name for a tag that nobody would ever want to read in full";
  await page.keyboard.type(long);
  await page.keyboard.press("Enter");
  await page.keyboard.type("ملاحظات");
  await page.keyboard.press("Enter");
  await expect(chips(page)).toHaveCount(3);
  await expect(chips(page).nth(1).locator("bdi")).toHaveAttribute("title", long);
  await expectFits(page);
  await expectAccessible(page);
  // The list of offers stays inside the window as well.
  await page.keyboard.type("i");
  await expect(page.getByRole("listbox", { name: "Tags" })).toBeVisible();
  await expectFits(page);
});
