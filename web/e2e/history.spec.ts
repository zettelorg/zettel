import { expect, test, type Locator, type Page } from "@playwright/test";

import {
  block,
  caretAtEndOf,
  expectSaved,
  overlapsInTheTopBar,
  settled,
  shown,
  text,
  twoOnAPage,
  words,
  type Two,
} from "./coedit-page.ts";
import { call, expectFits, workspaceId } from "./support/app.ts";
import { expectAccessible, sizes } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

/**
 * The history of a page, with two people on it: one of them goes back to an older version while
 * the other has the page open and types. Both get the old text at once, what is typed after it
 * stays, and what the restore replaced is kept as a version, so that it can be undone.
 *
 * A version is kept soon after the first words of a page and then about every ten minutes, which
 * no test waits for. A program that replaces the text keeps what was there at once: that is how
 * the versions that are restored here come to be.
 */

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** The two browsers, opened by the first test and used by all. */
const open: { two?: Two } = {};

function here(): Two {
  if (open.two === undefined) throw new Error("the first test failed");
  return open.two;
}

const history = (page: Page): Locator => page.getByRole("dialog", { name: "Version history" });
/** The line of a version in the list. Its choice is drawn by the line, so the line is pressed. */
const line = (page: Page, name: RegExp): Locator =>
  history(page).locator("label").filter({ hasText: name });
/** The page as it was in the version that is chosen. */
const shownVersion = (page: Page): Locator => history(page).locator(".rb");

const REPLACED = /Before a program replaced the text/;
const RESTORED = /Before a restore/;

/** Replaces the text of the page as a program does, which keeps what was there as a version. */
async function replaceText(page: Page, markdown: string): Promise<void> {
  const path = { workspace_id: await workspaceId(page, "family"), page_id: pageIdOf(page) };
  const written = await call(page, `PUT ${P}/markdown`, {
    path,
    body: { mode: "replace", markdown, expected: null },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
}

async function openHistory(page: Page): Promise<void> {
  await page.getByRole("button", { name: /^Edited/ }).click();
  await expect(history(page)).toBeVisible();
}

/** Says yes to the question that comes before a restore. */
const confirm = (page: Page): Locator =>
  page.getByRole("alertdialog").getByRole("button", { name: "Restore this version" });

test("1. the top bar says when the page was edited, and nothing in it lies over anything else", async ({
  browser,
}) => {
  open.two = await twoOnAPage(browser);
  const { anas, bobs } = here();
  for (const page of [anas, bobs]) {
    const edited = page.getByRole("button", { name: /^Edited/ });
    await expect(edited).toBeVisible();
    await expect(edited).toHaveAccessibleName(/Last edited/);
    expect(await page.evaluate(overlapsInTheTopBar)).toEqual([]);
  }
  // The menu of the page leads to the same place, and says who it was at its foot.
  await anas.getByRole("button", { name: "Page actions" }).click();
  await expect(anas.getByRole("menuitem", { name: "Version history" })).toBeVisible();
  await expect(anas.getByRole("menu")).toContainText("Last edited");
  await expectAccessible(anas, "[role=menu]");
  await anas.keyboard.press("Escape");
});

test("2. the history opens on the page as it is, which cannot be restored, and gives the focus back", async () => {
  const { anas } = here();
  await openHistory(anas);
  await expect(history(anas).getByRole("radio", { name: /^Now/ })).toBeChecked();
  await expect(history(anas).getByRole("radio", { name: /^Now/ })).toBeFocused();
  await expect(shownVersion(anas)).toContainText("one");
  await expect(shownVersion(anas)).toContainText("three");
  await expect(history(anas).getByRole("button", { name: /Restore/ })).toBeHidden();
  await expectAccessible(anas);
  await anas.keyboard.press("Escape");
  await expect(history(anas)).toBeHidden();
  // The focus is back where the history was opened from.
  await expect(anas.getByRole("button", { name: /^Edited/ })).toBeFocused();
});

test("3. Ana restores an older version while Bob types: both get the old text, and what Bob types then stays", async () => {
  const { anas, bobs } = here();
  await replaceText(anas, "Something else\n");
  await expect(block(bobs, 0)).toHaveText("Something else");
  await expect(block(anas, 0)).toHaveText("Something else");
  await settled(here());

  await openHistory(anas);
  await line(anas, REPLACED).click();
  // The page as it was.
  await expect(shownVersion(anas)).toContainText("one");
  await expect(shownVersion(anas)).toContainText("three");
  await expect(shownVersion(anas)).not.toContainText("Something else");

  // Compared with the page now: what a restore brings back, and what it takes away.
  await history(anas).getByRole("switch", { name: "Compare with the page now" }).click();
  await expect(
    history(anas).getByRole("status").filter({ hasText: "On the page since:" }),
  ).toBeVisible();
  // The server says which blocks belong together: here it only matters that each one is marked.
  const marked = history(anas).locator("[data-change]");
  await expect(marked.filter({ hasText: "Something else" })).toBeVisible();
  await expect(marked.filter({ hasText: "three" })).toBeVisible();

  await history(anas).getByRole("button", { name: "Restore this version" }).click();
  const asking = anas.getByRole("alertdialog");
  await expect(asking).toContainText("What is on it now is kept as a version of its own");
  await expect(asking).toContainText(
    "Everybody who has the page open sees the restored text at once",
  );
  await expect(asking).toContainText(/blocks? on the page change/);

  // Bob is in the text and types while Ana says yes.
  await caretAtEndOf(bobs, 0);
  await Promise.all([bobs.keyboard.type(" meanwhile", { delay: 30 }), confirm(anas).click()]);
  await expect(history(anas)).toBeHidden();
  await expect(anas.getByText(/^Restored the version of/)).toBeVisible();
  await expect(anas.getByRole("button", { name: "Undo the restore" })).toBeVisible();

  // The old text is on both pages at once, with nothing of it twice.
  await expect(text(bobs)).toContainText("three");
  const after = words(await settled(here()));
  for (const old of ["one", "two", "three"]) {
    expect(after.filter((one) => one.includes(old))).toHaveLength(1);
  }
  expect(after.some((one) => one.includes("Something else"))).toBe(false);

  // What Bob types now is on both pages, as before the restore.
  const at = (await shown(bobs)).findIndex((one) => one.includes("two"));
  await caretAtEndOf(bobs, at);
  await bobs.keyboard.type(" and after");
  await expect(block(anas, at)).toContainText("and after");
  await settled(here());
});

test("4. what the restore replaced is kept as a version, and restoring that one undoes it", async () => {
  const { anas, bobs } = here();
  await openHistory(anas);
  // The newest of them: the server keeps one for each time it began the restore anew because Bob
  // had typed, and the last holds what was on the page right before, with what he had typed by then.
  await line(anas, RESTORED).first().click();
  await expect(shownVersion(anas)).toContainText("Something else");
  await history(anas).getByRole("button", { name: "Restore this version" }).click();
  await confirm(anas).click();
  await expect(history(anas)).toBeHidden();

  await expect(text(bobs)).toContainText("Something else");
  const after = words(await settled(here()));
  expect(after.filter((one) => one.startsWith("Something else"))).toHaveLength(1);
  // What came after it is gone again, also what Bob typed then: it is in the version kept now.
  expect(after.some((one) => one.includes("and after"))).toBe(false);
  await expectSaved(bobs);
});

test("5. a version is given a name in its line, and keeps it", async () => {
  const { anas } = here();
  // What was said of the last restore lies over the foot of the list until it leaves by itself.
  await expect(anas.getByText(/^Restored /)).toHaveCount(0, { timeout: 20_000 });
  await openHistory(anas);
  await line(anas, REPLACED).click();
  await history(anas).getByRole("button", { name: "Name this version" }).click();
  const field = history(anas).getByRole("textbox", { name: /^Name of the version of/ });
  await expect(field).toBeFocused();
  await anas.keyboard.type("Three lines");
  await anas.keyboard.press("Enter");
  const named = history(anas).getByRole("radio", { name: /^Three lines/ });
  await expect(named).toBeVisible();
  await expect(named).toBeFocused();
  await expectAccessible(anas);

  // Escape in the field gives the name up and leaves the history open.
  await history(anas).getByRole("button", { name: "Rename this version" }).click();
  await anas.keyboard.type(" and more");
  await anas.keyboard.press("Escape");
  await expect(history(anas)).toBeVisible();
  await expect(history(anas).getByRole("textbox")).toBeHidden();

  await anas.keyboard.press("Escape");
  await expect(history(anas)).toBeHidden();
  await openHistory(anas);
  await expect(history(anas).getByRole("radio", { name: /^Three lines/ })).toBeVisible();
  await anas.keyboard.press("Escape");
});

test("6. with the keyboard alone: the arrow keys walk the versions, and Tab leads to the restore", async () => {
  const { anas } = here();
  await anas.getByRole("button", { name: /^Edited/ }).focus();
  await anas.keyboard.press("Enter");
  await expect(history(anas).getByRole("radio", { name: /^Now/ })).toBeFocused();
  await anas.keyboard.press("ArrowDown");
  const first = history(anas).getByRole("radio").nth(1);
  await expect(first).toBeFocused();
  await expect(first).toBeChecked();
  await expect(history(anas).getByRole("button", { name: "Restore this version" })).toBeVisible();
  // From the line the Tab key goes to its name, to what it is compared with, to the text, and
  // to the restore: never through every line of the list.
  const restore = history(anas).getByRole("button", { name: "Restore this version" });
  await anas.keyboard.press("Tab");
  await expect(history(anas).getByRole("button", { name: /ame this version$/ })).toBeFocused();
  await anas.keyboard.press("Tab");
  await expect(history(anas).getByRole("switch")).toBeFocused();
  await anas.keyboard.press("Tab");
  await expect(history(anas).getByRole("button", { name: /^The text of the page/ })).toBeFocused();
  await anas.keyboard.press("Tab");
  await expect(restore).toBeFocused();
  await anas.keyboard.press("Escape");
  await expect(history(anas)).toBeHidden();
});

test("7. on a phone the list and the version are two steps, and both fit", async () => {
  const { anas } = here();
  const [desktop, phone] = sizes;
  if (desktop === undefined || phone === undefined) throw new Error("no sizes");
  await anas.setViewportSize(phone);
  // The top bar has no room for it there: the menu leads to the history.
  await expect(anas.getByRole("button", { name: /^Edited/ })).toBeHidden();
  await anas.getByRole("button", { name: "Page actions" }).click();
  await anas.getByRole("menuitem", { name: "Version history" }).click();
  await expect(history(anas)).toBeVisible();
  await expect(history(anas).getByRole("radiogroup", { name: "Versions" })).toBeVisible();
  await expect(shownVersion(anas)).toBeHidden();
  await expectFits(anas);
  await expectAccessible(anas);

  await line(anas, /^Three lines/).click();
  await expect(shownVersion(anas)).toBeVisible();
  await expect(history(anas).getByRole("radiogroup", { name: "Versions" })).toBeHidden();
  await expect(history(anas).getByRole("heading", { name: "Three lines" })).toBeFocused();
  await expect(history(anas).getByRole("button", { name: "Restore this version" })).toBeVisible();
  await expectFits(anas);
  await expectAccessible(anas);

  await history(anas).getByRole("button", { name: "All versions" }).click();
  await expect(history(anas).getByRole("radiogroup", { name: "Versions" })).toBeVisible();
  await expect(history(anas).getByRole("radio", { name: /^Three lines/ })).toBeFocused();
  await anas.keyboard.press("Escape");
  await anas.setViewportSize(desktop);
});
