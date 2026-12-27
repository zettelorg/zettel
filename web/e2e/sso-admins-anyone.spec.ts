import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, ORIGIN, pathOf, read, whoAmI } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import {
  atProvider,
  known,
  NAME,
  signInAtProvider,
  startProvider,
  type Provider,
} from "./support/provider.ts";

/**
 * Passwords are for the admins of the server, and the provider gives an account to everybody. So
 * somebody whose account here is not connected is one wrong press away from a second one.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const password = "a passphrase of my own";

let provider: Provider | null = null;

test.beforeAll(async () => {
  provider = await startProvider();
});
test.afterAll(async () => {
  await provider?.stop();
});

const providerButton = (page: Page) =>
  page.getByRole("button", { name: `Continue with ${NAME}`, exact: true });

/** Types the password, which this server takes only to connect the account, and leaves for the provider. */
async function leaveToConnect(page: Page): Promise<void> {
  await page.getByLabel("Email address").fill(known.cy.email);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: `Connect ${NAME} to continue` }).click();
  await expect(page).toHaveURL(atProvider);
}

test("somebody who cancels while connecting goes on with the account they have", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const first = await newPerson(browser);
  await first.goto("/login");
  await providerButton(first).click();
  await signInAtProvider(first, "cy");
  await expect(first).toHaveURL(/\/no-workspace$/);
  const { id } = await whoAmI(first);
  await first.context().close();

  // A reset disconnects the account from the provider, and gives it a password.
  const link = await call(page, "POST /api/admin/users/{user_id}/reset-link", {
    path: { user_id: id },
  });
  const cys = await newPerson(browser);
  await cys.goto(pathOf(read(link.body, "url")));
  await cys.getByLabel("New password").fill(password);
  await cys.getByRole("button", { name: "Change password" }).click();
  await cys.getByRole("link", { name: "Sign in", exact: true }).click();
  await leaveToConnect(cys);

  // As the provider sends somebody back who presses "Cancel" there.
  const state = new URL(cys.url()).searchParams.get("state") ?? "";
  await cys.goto(`${ORIGIN}/api/auth/sso/oidc/callback?error=access_denied&state=${state}`);
  await expect(cys).toHaveURL(/\/login\?sso=cancelled$/);
  await expect(cys.getByText(`Your account is not connected to ${NAME} yet`)).toBeVisible();
  await expect(providerButton(cys)).toHaveCount(0);
  await expectAccessibleAtEverySize(cys);
  // Nor does it come back with another look at the page.
  await cys.goto("/login");
  await expect(cys.getByLabel("Email address")).toBeVisible();
  await expect(providerButton(cys)).toHaveCount(0);

  // At the provider they have another address than here, so nothing but this keeps the two together.
  await leaveToConnect(cys);
  await signInAtProvider(cys, "sam");
  await expect(cys).toHaveURL(/\/connect$/);
  await cys.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(cys).toHaveURL(/\/no-workspace$/);
  expect((await whoAmI(cys)).id).toBe(id);

  // Everything is as for others once somebody has signed in.
  await cys.getByRole("button", { name: "Sign out" }).click();
  await expect(cys).toHaveURL(/\/login\?signed_out/);
  await expect(providerButton(cys)).toBeVisible();
  await cys.context().close();
});

test("whoever has no account to connect says so, and sees the provider again", async ({
  browser,
}) => {
  const stranger = await newPerson(browser);
  await stranger.goto("/login?password");
  await leaveToConnect(stranger);
  await stranger.goto("/login");
  await stranger.getByRole("button", { name: "Do not connect it" }).click();
  await expect(providerButton(stranger)).toBeVisible();
  await stranger.context().close();
});
