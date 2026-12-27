import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, pathOf, read, whoAmI } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { NAME } from "./support/provider.ts";

/**
 * The server of `sso.spec.ts` with `ZETTEL_PASSWORD_SIGN_IN=admins`, on a day without the provider,
 * which never starts here. The sign-in page does not show the password form, and an admin who knows
 * its address gets in.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const newPassword = "a passphrase for a bad day";

const passwordField = (page: Page) => page.getByLabel("Password", { exact: true });

/** The ways to sign in are there, and a password is not among them, not even in words. */
async function expectProviderAlone(page: Page): Promise<void> {
  const ways = page.getByRole("group", { name: "Ways to sign in" });
  await expect(
    ways.getByRole("button", { name: `Continue with ${NAME}`, exact: true }),
  ).toBeVisible();
  await expect(passwordField(page)).toHaveCount(0);
  await expect(ways).not.toContainText(/password/i);
}

async function signInAtTheForm(page: Page, password: string): Promise<void> {
  await expect(page.getByText(/^Only admins of this server sign in with a password/)).toBeVisible();
  await page.getByRole("textbox", { name: "Email address" }).fill(ana.email);
  await passwordField(page).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
}

test("an admin finds the password form at its own address only", async ({ page }) => {
  await claim(page, ana, "Family");
  await page.getByRole("button", { name: `Account: ${ana.name}` }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login\?signed_out/);
  await expectProviderAlone(page);

  await page.goto("/login");
  await expectProviderAlone(page);
  await expectAccessibleAtEverySize(page);

  await page.goto("/login?password");
  await expect(passwordField(page)).toBeVisible();
  await expectAccessibleAtEverySize(page);
  await signInAtTheForm(page, ana.password);
});

test("a reset link leads to the form, and the dialog above a page has none", async ({
  page,
  browser,
}) => {
  await page.goto("/login?password");
  await signInAtTheForm(page, ana.password);
  const { id } = await whoAmI(page);
  const made = await call(page, "POST /api/admin/users/{user_id}/reset-link", {
    path: { user_id: id },
  });
  expect(made.status).toBe(201);

  const elsewhere = await newPerson(browser);
  await elsewhere.goto(pathOf(read(made.body, "url")));
  await elsewhere.getByLabel("New password").fill(newPassword);
  await elsewhere.getByRole("button", { name: "Change password" }).click();

  // The reset has ended the session of the page that is still open.
  await expect(page.getByRole("dialog", { name: "Sign in again" })).toBeVisible();
  await expectProviderAlone(page);

  await elsewhere.getByRole("link", { name: "Sign in", exact: true }).click();
  await expect(elsewhere).toHaveURL(/\/login\?password/);
  await signInAtTheForm(elsewhere, newPassword);
});
