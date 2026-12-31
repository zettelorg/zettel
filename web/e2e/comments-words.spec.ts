import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, signIn, whoAmI, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { onPage, openPanel, panel, startThread, thread } from "./support/comments.ts";
import {
  heading,
  join,
  makePage,
  pageAddress,
  row,
  teamSpace,
  tree,
  withoutReload,
} from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const gus = { name: "Gus", email: "gus@example.org", password: "only here for the recipes" };

/**
 * The whole way of a comment on some words, by two people: one marks the words and asks, the other
 * is told of it, follows the link, answers and is answered. The tests run in order, on one server.
 */
test.describe.configure({ mode: "serial" });

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** What the tests learn on the way and need later. */
const known = { workspace: "", plan: "" };

const BEFORE = "Let us meet ";
const WORDS = "next Tuesday";
const ASKED = `Comment by Bob on: ${WORDS}, no answers, open`;
const ANSWERED = `Comment by Bob on: ${WORDS}, 1 answer, open`;

const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });
/** The highlights that somebody sees in the text. */
const highlights = (page: Page) => page.locator(".ProseMirror .commented");
const inbox = (page: Page, name: string | RegExp) =>
  page.getByRole("navigation", { name: "Workspace" }).getByRole("link", { name });

async function openPlan(page: Page): Promise<void> {
  await expect(tree(page)).toBeVisible();
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  await expect(page.getByText(BEFORE + WORDS)).toBeVisible();
}

/**
 * Marks "next Tuesday" with the keyboard, as somebody who writes does. ProseMirror looks 20 ms after the text got the
 * focus whether the caret of the browser is still where it was at first, which is the beginning, and then puts
 * it where the press was: a Home that is pressed before that is undone. No hand is as quick as this test on a machine
 * that is busy. So it marks them again then, in a text that has the focus.
 */
async function markWords(page: Page): Promise<void> {
  await expect(async () => {
    await text(page).click();
    await page.keyboard.press("ControlOrMeta+Home");
    for (const _letter of BEFORE) await page.keyboard.press("ArrowRight");
    for (const _letter of WORDS) await page.keyboard.press("Shift+ArrowRight");
    expect(await page.evaluate("String(getSelection())")).toBe(WORDS);
  }).toPass();
}

/** Begins a comment on the marked words with the button of the bar over them. */
async function comment(page: Page, bar: "Formatting" | "Marked text"): Promise<void> {
  await page
    .getByRole("toolbar", { name: bar })
    .getByRole("button", { name: "Comment", exact: true })
    .click();
  await expect(page.getByRole("textbox", { name: "Comment on the marked words" })).toBeFocused();
}

test("1. somebody asks about some words, and whoever they mention is told and follows the link", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  known.workspace = await workspaceId(page, "family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  const path = { workspace_id: known.workspace, page_id: known.plan };
  const written = await call(page, `PUT ${P}/markdown`, {
    path,
    body: { mode: "replace", markdown: `${BEFORE}${WORDS} at noon.` },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
  const bobs = await join(page, browser, bob, "member");
  await openPlan(bobs);
  await page.goto("/w/family");
  await expect(inbox(page, "Inbox")).toBeVisible();
  const anaStays = await withoutReload(page);

  await markWords(bobs);
  await comment(bobs, "Formatting");
  await bobs.keyboard.type("Which one, @an");
  await expect(bobs.getByRole("option", { name: /Ana/ })).toBeVisible();
  await bobs.keyboard.press("Enter");
  await bobs.keyboard.type("?");
  await bobs.keyboard.press("Enter");
  // The thread is there, with the focus on it, and its words stand out.
  const asked = thread(panel(bobs), ASKED);
  await expect(asked).toContainText("Which one, @Ana ?");
  await expect(asked).toBeFocused();
  await expect(highlights(bobs)).toHaveText(WORDS);
  await expectAccessible(bobs);

  // Ana hears of it where she is, and follows it to the words.
  await inbox(page, "Inbox 1 unread").click();
  await expect(page.getByRole("heading", { level: 1, name: "Inbox" })).toBeFocused();
  const told = page.getByRole("link", { name: /Bob mentioned you on Plan/ });
  await expect(told).toContainText("Which one, @Ana ?");
  await expectAccessibleAtEverySize(page);
  await told.click();
  await expect(heading(page, "Plan")).toBeVisible();
  await expect(thread(panel(page), ASKED)).toBeFocused();
  await expect(highlights(page)).toHaveText(WORDS);
  await expect(inbox(page, "Inbox")).toBeVisible();

  // She answers there, and Bob has it without a reload.
  await thread(panel(page), ASKED).getByRole("button", { name: "Answer…" }).click();
  await expect(page.getByRole("textbox", { name: "Answer" })).toBeFocused();
  await page.keyboard.type("The 14th.");
  await page.keyboard.press("Enter");
  await expect(thread(panel(bobs), ANSWERED)).toContainText("The 14th.");
  await expect(inbox(bobs, "Inbox 1 unread")).toBeVisible();

  // He resolves it, and the words are words like any others once nobody reads the thread.
  await thread(panel(bobs), ANSWERED).getByRole("button", { name: "Resolve" }).click();
  await expect(panel(page).getByText(/^Resolved by Bob/)).toBeVisible();
  await page.getByRole("button", { name: "Close the comments" }).click();
  await expect(highlights(page)).toHaveCount(0);
  await expect(page.getByText(BEFORE + WORDS)).toBeVisible();
  await anaStays();
  await bobs.context().close();
});

test("2. two people comment on the same words at once, and both comments are there", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await openPlan(page);
  const bobs = await newPerson(browser);
  await signIn(bobs, bob);
  await openPlan(bobs);
  for (const person of [page, bobs]) {
    await markWords(person);
    await comment(person, "Formatting");
    await person.keyboard.type("Noon is early.");
  }
  await Promise.all([page.keyboard.press("Enter"), bobs.keyboard.press("Enter")]);
  for (const person of [page, bobs]) {
    await expect(person.getByRole("button", { name: "Comments, 2 open" })).toBeVisible();
    await person.getByRole("button", { name: "All comments" }).click();
    for (const { name } of [ana, bob]) {
      await expect(
        thread(panel(person), `Comment by ${name} on: ${WORDS}, no answers, open`),
      ).toBeVisible();
    }
  }

  // The words go, and the threads stay, apart from those that still have theirs.
  await markWords(page);
  await page.keyboard.press("Delete");
  const lost = panel(bobs).getByRole("region", { name: "No longer in the text" });
  await expect(lost.getByRole("article")).toHaveCount(2);
  await expect(highlights(bobs)).toHaveCount(0);
  await bobs.context().close();
});

test("3. a guest who may comment and not write marks words, gets that one button, and copies the link", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const guss = await join(page, browser, gus, "guest");
  const shared = await call(page, `PUT ${P}/access`, {
    path: { workspace_id: known.workspace, page_id: known.plan },
    body: { user_id: (await whoAmI(guss)).id, level: "comment" },
  });
  expect(shared.status).toBe(200);
  await row(guss, "Plan").getByRole("link").click();
  await expect(heading(guss, "Plan")).toBeVisible();
  // The text takes no typing, so it is marked as a mouse marks it.
  await guss.getByText("Let us meet").dblclick({ position: { x: 12, y: 12 } });
  await comment(guss, "Marked text");
  await expectAccessible(guss);
  await guss.keyboard.type("I am away.");
  await guss.keyboard.press("Enter");
  const said = thread(panel(guss), /^Comment by Gus on: /);
  await expect(said).toBeFocused();

  // Ana copies the link of the thread, and it alone leads her there.
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await expect(tree(page)).toBeVisible();
  await page.goto(pageAddress(known.plan));
  const side = await openPanel(page);
  await thread(side, /^Comment by Gus on: /)
    .getByRole("button", { name: "Actions for the comment by Gus" })
    .click();
  await page.getByRole("menuitem", { name: "Copy link" }).click();
  await expect(page.getByText("Link copied")).toBeVisible();
  const link = String(await page.evaluate("navigator.clipboard.readText()"));
  await page.goto("/w/family");
  await page.goto(link);
  await expect(thread(panel(page), /^Comment by Gus on: /)).toBeFocused();
  await expect(thread(panel(page), /^Comment by Gus on: /)).toContainText("I am away.");
  await guss.context().close();
});

test("4. an answer to a thread that is deleted meanwhile is not lost: it is there to copy", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await expect(tree(page)).toBeVisible();
  const path = { workspace_id: known.workspace, page_id: known.plan };
  const started = await startThread(page, path, "Who brings the map?");
  const bobs = await newPerson(browser);
  await signIn(bobs, bob);
  await expect(tree(bobs)).toBeVisible();
  await bobs.goto(pageAddress(known.plan));
  const asked = thread(onPage(bobs), "Comment by Ana on the page, no answers, open");
  await asked.getByRole("button", { name: "Answer…" }).click();
  await expect(bobs.getByRole("textbox", { name: "Answer" })).toBeFocused();
  await bobs.keyboard.type("I do.");
  const gone = await call(page, `DELETE ${P}/threads/{thread_id}`, {
    path: { ...path, thread_id: started },
  });
  expect(gone.status).toBe(204);
  const kept = bobs.getByText("You wrote the answer “I do.” to a thread that is gone");
  await expect(kept).toBeVisible();
  // Also after a reload, until it is put away.
  await bobs.reload();
  await expect(kept).toBeVisible();
  await expectAccessible(bobs);
  await bobs.getByRole("button", { name: "Put it away" }).click();
  await expect(kept).toHaveCount(0);
  await bobs.context().close();
});
