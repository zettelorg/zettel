import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, signIn, whoAmI, workspaceId } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { onPage, openPanel, panel, thread } from "./support/comments.ts";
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
 * Comments on a page, by two people who see each other's without a reload, and by somebody who
 * may only read. A comment is typed into a field that a browser edits itself, and each engine
 * does that its own way, so the tests are run in each: `comments.spec.ts`, `…-firefox` and
 * `…-webkit`.
 */

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { workspace: "", plan: "" };

const ASKED = "Comment by Ana on the page, no answers, open";
const ANSWERED = "Comment by Ana on the page, 1 answer, open";

/** The button of the top bar, by what it says to a screen reader. */
const count = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/**
 * Opens the plan in a browser of somebody's own, once the screen they came to is there. Firefox
 * refused the address once when it was loaded right after somebody had joined, with an error
 * that named no reason.
 */
async function openPlan(page: Page): Promise<void> {
  await expect(tree(page)).toBeVisible();
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
}

export function comments(): void {
  // Each test goes on where the last one ended, so after a failure the rest would say nothing.
  test.describe.configure({ mode: "serial" });

  test("1. a comment under the title is on the other person's screen without a reload, and so is the answer", async ({
    page,
    browser,
  }) => {
    await claim(page, ana, "Family");
    known.workspace = await workspaceId(page, "family");
    const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
    known.plan = await makePage(page, "Plan", general);
    const bobs = await join(page, browser, bob, "member");
    await openPlan(bobs);
    await expect(count(bobs, "Comments")).toBeVisible();
    const bobStays = await withoutReload(bobs);

    await openPlan(page);
    const anaStays = await withoutReload(page);
    // With no comment there is only the quiet line, which becomes the field.
    await onPage(page).getByRole("button", { name: "Add a comment…" }).click();
    await expect(page.getByRole("textbox", { name: "Add a comment" })).toBeFocused();
    await page.keyboard.type("Is that the 14th?");
    await page.keyboard.press("Enter");
    await expect(thread(onPage(page), ASKED)).toContainText("Is that the 14th?");
    await expect(page.getByRole("textbox", { name: "Add a comment" })).toHaveCount(0);
    await expect(count(page, "Comments, 1 open")).toHaveText("1");

    // Bob has it, and the number on his button, and answers.
    const asked = thread(onPage(bobs), ASKED);
    await expect(asked).toContainText("Is that the 14th?");
    await expect(count(bobs, "Comments, 1 open")).toBeVisible();
    await asked.getByRole("button", { name: "Answer…" }).click();
    await expect(asked.getByRole("textbox", { name: "Answer" })).toBeFocused();
    await bobs.keyboard.type("Yes.");
    await bobs.keyboard.press("Enter");
    await expect(thread(onPage(bobs), ANSWERED)).toContainText("Yes.");
    await bobStays();

    await expect(thread(onPage(page), ANSWERED)).toContainText("Yes.");
    await anaStays();
    await expectAccessible(page);
    await bobs.context().close();
  });

  test("2. a thread is resolved and reopened in the panel, and the other person's screen follows", async ({
    page,
    browser,
  }) => {
    await signIn(page, ana);
    await openPlan(page);
    const bobs = await newPerson(browser);
    await signIn(bobs, bob);
    await openPlan(bobs);
    await expect(thread(onPage(bobs), ANSWERED)).toBeVisible();
    const bobStays = await withoutReload(bobs);

    const side = await openPanel(page);
    await thread(side, ANSWERED).getByRole("button", { name: "Resolve" }).click();
    await expect(side.getByText("No open comments.")).toBeVisible();
    await expect(thread(onPage(page), ANSWERED)).toHaveCount(0);
    await expect(count(page, "Comments")).toBeVisible();
    // For Bob it is gone from under the title, and from the number.
    await expect(thread(onPage(bobs), ANSWERED)).toHaveCount(0);
    await expect(count(bobs, "Comments")).toBeVisible();

    await side.getByRole("tab", { name: "Resolved" }).click();
    const resolved = thread(side, "Comment by Ana on the page, 1 answer, resolved");
    await expect(resolved).toContainText("Resolved by Ana");
    await expect(resolved.getByText("Reopen to answer")).toBeVisible();
    // The panel beside the page, and the sheet under it on a phone.
    await expectAccessibleAtEverySize(page);

    await resolved.getByRole("button", { name: "Reopen" }).click();
    await expect(side.getByText("Nothing is resolved yet.")).toBeVisible();
    await side.getByRole("tab", { name: "Open" }).click();
    await expect(thread(side, ANSWERED)).toBeVisible();
    await expect(thread(onPage(bobs), ANSWERED)).toBeVisible();
    await expect(count(bobs, "Comments, 1 open")).toBeVisible();
    await bobStays();

    await page.getByRole("button", { name: "Close the comments" }).click();
    await expect(panel(page)).toHaveCount(0);
    await bobs.context().close();
  });

  test("3. somebody who may only read the page gets its comments, and no field", async ({
    page,
    browser,
  }) => {
    await signIn(page, ana);
    const guss = await join(page, browser, gus, "guest");
    const path = { workspace_id: known.workspace, page_id: known.plan };
    const shared = await call(page, `PUT ${P}/access`, {
      path,
      body: {
        grantee: { kind: "user", user_id: (await whoAmI(guss)).id },
        change: { change: "set", level: "view" },
      },
    });
    expect(shared.status).toBe(204);

    // The page comes to the guest's list by itself, and that is their way in.
    await row(guss, "Plan").getByRole("link").click();
    await expect(heading(guss, "Plan")).toBeVisible();
    const asked = thread(onPage(guss), ANSWERED);
    await expect(asked).toContainText("Is that the 14th?");
    await expect(onPage(guss).getByText("You can read comments here.")).toBeVisible();
    await expect(guss.getByRole("button", { name: "Add a comment…" })).toHaveCount(0);
    await expect(guss.getByRole("button", { name: "Answer…" })).toHaveCount(0);
    await expect(guss.getByRole("button", { name: "Resolve" })).toHaveCount(0);
    await expectAccessible(guss);
    // The server says the same to whoever asks it without the screen.
    const refused = await call(guss, `POST ${P}/threads`, {
      path,
      body: { target: { on: "page" }, text: [{ type: "text", text: "Me too.", marks: [] }] },
    });
    expect(refused.status).toBe(403);
    await guss.context().close();
  });
}
