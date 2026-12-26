import { expect, test, type Page } from "@playwright/test";

import { claim } from "./support/app.ts";
import {
  atProvider,
  NAME,
  providerPagesShown,
  signInAtProvider,
  startProvider,
  type Provider,
} from "./support/provider.ts";

/**
 * The server of `sso.spec.ts` with `ZETTEL_OIDC_AUTO_REDIRECT=true`: the sign-in page goes to the
 * provider by itself, and these are the visits on which it must not.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

let provider: Provider | null = null;

test.beforeAll(async () => {
  provider = await startProvider();
});

test.afterAll(async () => {
  await provider?.stop();
});

const signInHeading = (page: Page) => page.getByRole("heading", { level: 1, name: "Sign in" });
const providerButton = (page: Page) =>
  page.getByRole("button", { name: `Continue with ${NAME}`, exact: true });

/** The page has made up its mind to wait: its button is there, and it is still the sign-in page. */
async function expectWaits(page: Page): Promise<void> {
  await expect(providerButton(page)).toBeVisible();
  await expect(signInHeading(page)).toBeVisible();
  await expect(page).toHaveURL(/\/login/);
}

test("Ana connects her account, signs out, and is not signed in again by any tab", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await page.goto("/account/security");
  await page.getByRole("button", { name: `Connect ${NAME}` }).click();
  await signInAtProvider(page, "ana");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page).toHaveURL(/\/account\/security$/);

  const second = await page.context().newPage();
  await second.goto("/w/family");
  await expect(second.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();

  await page.getByRole("button", { name: `Account: ${ana.name}` }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login\?signed_out/);
  await expectWaits(page);

  // The provider still knows her. Neither a reload, nor the other tab, nor a new one may use that.
  await second.reload();
  await expectWaits(second);
  await page.goto("/login");
  await expectWaits(page);
  const third = await page.context().newPage();
  await third.goto("/w/family");
  await expectWaits(third);
});

test("the sign-in page goes to the provider by itself, on the way to the page that was asked for", async ({
  page,
}) => {
  await page.goto("/w/family/settings/general");
  // Nobody presses anything on the way there. The provider does not know this browser, and asks.
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/w\/family\/settings\/general$/);
  await expect(page.getByRole("button", { name: `Account: ${ana.name}` })).toBeVisible();

  // Her session here runs out, as it does after some days. The provider still knows her: the next
  // page signs her in again without a click, and without a page of the provider.
  await page.context().clearCookies({ name: "zettel_session" });
  const shown = providerPagesShown(page);
  await page.goto("/w/family/settings/members");
  await expect(page).toHaveURL(/\/w\/family\/settings\/members$/);
  await expect(page.getByRole("button", { name: `Account: ${ana.name}` })).toBeVisible();
  expect(shown).toEqual([]);
});

test("/login?password stays, for a day without the provider", async ({ page }) => {
  await page.goto("/login?password");
  await expectWaits(page);
  await page.getByRole("textbox", { name: "Email address" }).fill(ana.email);
  await page.getByLabel("Password", { exact: true }).fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
});

test("a sign-in that failed is said once, and does not go round again", async ({ page }) => {
  await page.goto("/login");
  await expect(page).toHaveURL(atProvider);
  // Sam is known to the provider and has no account here.
  await signInAtProvider(page, "sam");
  await expect(page).toHaveURL(/\/login\?.*sso=no_account/);
  await expect(page.getByRole("alert")).toContainText("you have no account here yet");
  await expectWaits(page);
});
