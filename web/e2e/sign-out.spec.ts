import { expect, test, type Page, type Request } from "@playwright/test";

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

async function askToSignOut(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: `Account: ${name}` }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
}

async function signOut(page: Page, name: string): Promise<void> {
  await askToSignOut(page, name);
  await expect(page).toHaveURL(/\/login/);
}

/**
 * Done when this browser has the answer to a sign-out, in whichever tab, or has given the request up.
 * A browser says neither of a request whose page is gone: then this is over when it has waited in vain.
 */
function lateAnswer(page: Page): Promise<unknown> {
  const told = { predicate: (request: Request) => request.url().endsWith(LOGOUT), timeout: 5000 };
  const context = page.context();
  return Promise.race([
    context.waitForEvent("requestfinished", told).catch(() => undefined),
    context.waitForEvent("requestfailed", told).catch(() => undefined),
  ]);
}

/**
 * Bob is signed in on this page. Now the late answer comes, and he stays so once the browser has it
 * or has given it up.
 */
async function expectStaysSignedIn(page: Page): Promise<void> {
  await expect(tree(page)).toBeVisible({ timeout: 20_000 });
  const { id } = await whoAmI(page);
  // An answer that somebody in this browser still waits for arrives now.
  const heard = lateAnswer(page);
  const waits = line.holding() > 0;
  line.letGo();
  await line.quiet();
  if (waits) await heard;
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
  // The first answer to her sign-out is on its way for as long as anybody waits for it. The login
  // page is there at once, and whoever tells the server once more is answered at once.
  line.hold(LOGOUT, 1);
  await signOut(tab, "Ana");
  await fillSignIn(tab, bob);
  await expectStaysSignedIn(tab);
  await tab.context().close();
});

test("nor does an answer that another tab of the browser still waits for", async ({ browser }) => {
  const first = await newPerson(browser, { baseURL: line.origin });
  await signIn(first, ana);
  await expect(tree(first)).toBeVisible();
  // Every answer to a sign-out is late: the login page of this tab waits for one.
  line.hold(LOGOUT);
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
  // The answer of the server is late. This browser can keep no note that it is owed, and waits for it.
  line.hold(LOGOUT);
  await askToSignOut(first, "Ana");
  await expect.poll(() => line.holding()).toBeGreaterThanOrEqual(1);
  line.letGo();
  await expect(first).toHaveURL(/\/login/);
  await expect(second).toHaveURL(/\/login/);
  for (const tab of [first, second]) {
    await tab.goto("/");
    await expect(tab).toHaveURL(/\/login/);
    await expect(tab.getByRole("button", { name: "Sign in", exact: true })).toBeVisible();
  }
  await first.context().close();
});
