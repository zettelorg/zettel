import { expect, test, type Page } from "@playwright/test";

import { claim, fillSignIn, newPerson, signIn, whoAmI } from "./support/app.ts";
import { join, tree } from "./support/pages.ts";
import { slowProxy, type SlowProxy } from "./support/slow-proxy.ts";

/**
 * The server answers every sign-out by taking the browser's cookie away, whoever it belongs to by
 * then. So an answer that comes late, after somebody else has signed in, signs that person out.
 * These tests put a slow line between the browser and the real server.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tidy otter marmalade" };
const LOGOUT = "/api/auth/logout";

let line: SlowProxy;

test.beforeAll(async () => {
  line = await slowProxy();
});

test.afterAll(async () => {
  await line.close();
});

async function signOut(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: `Account: ${name}` }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login/);
}

/** Bob is signed in on this page, and stays so once every late answer has come or been given up. */
async function expectStaysSignedIn(page: Page): Promise<void> {
  await expect(tree(page)).toBeVisible({ timeout: 20_000 });
  const { id } = await whoAmI(page);
  await line.quiet();
  // The browser has had the answer for a moment.
  await page.waitForTimeout(500);
  expect((await whoAmI(page)).id).toBe(id);
  await page.reload();
  await expect(page).toHaveURL(/\/w\/family/);
  await expect(tree(page)).toBeVisible();
  await expect(page.getByRole("button", { name: "Account: Bob" })).toBeVisible();
}

test("a late answer to Ana's sign-out does not sign Bob out, who signed in after her", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const bobs = await join(page, browser, bob, "member");
  await bobs.context().close();

  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  await expect(tree(tab)).toBeVisible();
  // The answer to her sign-out is on its way for seven seconds. The login page is there at once,
  // tells the server once more, and is answered at once.
  line.hold(LOGOUT, 7000, 1);
  await signOut(tab, "Ana");
  await fillSignIn(tab, bob);
  await expectStaysSignedIn(tab);
  await tab.context().close();
});

test("nor does an answer that another tab of the browser still waits for", async ({ browser }) => {
  const first = await newPerson(browser, { baseURL: line.origin });
  await signIn(first, ana);
  await expect(tree(first)).toBeVisible();
  // Every answer to a sign-out takes four seconds: the login page of this tab waits for one.
  line.hold(LOGOUT, 4000);
  await signOut(first, "Ana");
  await expect.poll(() => line.holding()).toBeGreaterThanOrEqual(1);
  // The line is quick again for whoever asks from now on: a second tab, in which Bob signs in.
  line.hold(LOGOUT, 0);
  const second = await first.context().newPage();
  await second.goto("/login");
  await fillSignIn(second, bob);
  await expectStaysSignedIn(second);
  // The first tab is his too by now.
  await first.reload();
  await expect(first.getByRole("button", { name: "Account: Bob" })).toBeVisible();
  await first.context().close();
});

test("a browser whose storage is full signs Ana out all the same, in every tab", async ({
  browser,
}) => {
  const first = await newPerson(browser, { baseURL: line.origin });
  await first.context().addInitScript(() => {
    Storage.prototype.setItem = () => {
      throw new DOMException("full", "QuotaExceededError");
    };
  });
  await signIn(first, ana);
  await expect(tree(first)).toBeVisible();
  const second = await first.context().newPage();
  await second.goto("/");
  await expect(tree(second)).toBeVisible();
  // Slow enough for either tab to be at the login page before the server has heard of it.
  line.hold(LOGOUT, 1000);
  await signOut(first, "Ana");
  await expect(second).toHaveURL(/\/login/);
  line.hold(LOGOUT, 0);
  for (const tab of [first, second]) {
    await tab.goto("/");
    await expect(tab).toHaveURL(/\/login/);
    await expect(tab.getByRole("button", { name: "Sign in", exact: true })).toBeVisible();
  }
  await first.context().close();
});
