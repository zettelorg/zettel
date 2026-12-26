import { expect, test, type Page } from "@playwright/test";

import { claim, newPerson, ORIGIN } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { known, startProvider, type Provider, type Who } from "./support/provider.ts";

/**
 * Single sign-on from end to end, with a provider of the test's own in the place of authentik.
 * The provider starts in the middle of the first test, which also shows that the server starts
 * and works without it.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const anaOnly = "Ana's own notes";

let provider: Provider | null = null;

test.afterAll(async () => {
  await provider?.stop();
});

/** One part of an answer from the API, read without trusting its shape. */
function part(value: unknown, ...path: (string | number)[]): unknown {
  let found = value;
  for (const key of path) {
    if (typeof found !== "object" || found === null) return undefined;
    found = Object.entries(found).find(([name]) => name === String(key))?.[1];
  }
  return found;
}

/** Sends JSON as the app does. A browser adds the origin by itself, and the server wants it. */
async function post(page: Page, path: string, data: object): Promise<unknown> {
  const answer = await page.request.post(path, { data, headers: { origin: ORIGIN } });
  expect(answer.status(), `POST ${path}: ${await answer.text()}`).toBeLessThan(300);
  const body: unknown = await answer.json();
  return body;
}

/** Answers the provider's sign-in page as one of the people it knows. */
async function signInAtProvider(page: Page, who: Who): Promise<void> {
  await expect(page.getByRole("heading", { name: "Sign in to the test provider" })).toBeVisible();
  await page.getByRole("button", { name: known[who].name, exact: true }).click();
}

const signInHeading = (page: Page) => page.getByRole("heading", { level: 1, name: "Sign in" });
const providerButton = (page: Page) =>
  page.getByRole("button", { name: "Continue with authentik" });

async function signOutOfZettel(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: `Account: ${name}` }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login\?signed_out/);
}

test("the server works while the provider is down, and notices when it is back", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await expect(page).toHaveURL(/\/w\/family$/);
  await signOutOfZettel(page, ana.name);

  // The sign-in page offers the provider without asking it, so it is there at once.
  await providerButton(page).click();
  await expect(page.getByRole("alert")).toContainText("authentik does not answer");
  await expect(page.getByLabel("Email address")).toBeEditable();
  await expectAccessible(page);

  provider = await startProvider();
  // The server asks a provider that failed again after ten seconds at most.
  await expect(async () => {
    await providerButton(page).click();
    await expect(page).toHaveURL(/localhost:9400\/authorize/, { timeout: 2000 });
  }).toPass({ timeout: 20_000 });

  // The provider knows an Ana, and nothing here is connected to her: without an invite that is
  // no account, whatever she is called.
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/login\?.*sso=no_account/);
  await expect(page.getByRole("alert")).toContainText("you have no account here yet");
});

test("Ana connects her account after seeing both addresses, and signs in with the button", async ({
  page,
}) => {
  await page.goto("/login");
  await page.getByLabel("Email address").fill(ana.email);
  await page.getByLabel("Password").fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);

  await page.goto("/account/security");
  const methods = page.getByRole("region", { name: "Sign-in methods" });
  await expect(methods.getByRole("listitem", { name: "authentik" })).toContainText("Not connected");
  await expectAccessible(page);

  await methods.getByRole("button", { name: "Connect authentik" }).click();
  await signInAtProvider(page, "ana");

  // Nothing is connected yet: first the question, with whose account it is on both sides.
  await expect(page).toHaveURL(/\/connect$/);
  const question = page.getByRole("main");
  await expect(question).toContainText(known.ana.email);
  await expect(question).toContainText(ana.email);
  await expectAccessible(page);
  await page.getByRole("button", { name: "Connect", exact: true }).click();

  await expect(page).toHaveURL(/\/account\/security$/);
  const connected = methods.getByRole("listitem", { name: "authentik" });
  await expect(connected).toContainText("Connected");
  await expect(connected).toContainText(known.ana.email);

  // A second tab of the same browser, open while she signs out in the first.
  const second = await page.context().newPage();
  await second.goto("/w/family");
  await expect(second.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();

  await signOutOfZettel(page, ana.name);
  await expect(page.getByRole("link", { name: "Sign out of authentik too" })).toHaveAttribute(
    "href",
    "http://localhost:9400/end-session",
  );
  await second.reload();
  await expect(signInHeading(second)).toBeVisible();
  await expect(second).toHaveURL(/\/login/);
  await second.close();

  await providerButton(page).click();
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(page.getByRole("button", { name: `Account: ${ana.name}` })).toBeVisible();
});

test("Cy joins by an invite through the provider, and a stranger is told to ask for one", async ({
  page,
  browser,
}) => {
  // Ana, signed in through the provider as the last test left her browser.
  await page.goto("/login");
  await providerButton(page).click();
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/w\/family$/);
  const session: unknown = await (await page.request.get("/api/session")).json();
  const family = String(part(session, "me", "workspaces", 0, "id"));
  const invite = await post(page, `/api/workspaces/${family}/invites`, {
    role: "member",
    label: "Cy",
    lifetime: "day",
  });
  const link = new URL(String(part(invite, "link", "url")));

  const cys = await newPerson(browser);
  await cys.goto(link.pathname + link.hash);
  await cys.getByRole("button", { name: "Join with authentik" }).click();
  // The invite's token went to the server in a request, and is in no address on the way.
  await expect(cys).toHaveURL(/localhost:9400\/authorize/);
  expect(cys.url()).not.toContain(link.hash.slice(1));
  await signInAtProvider(cys, "cy");
  await expect(cys).toHaveURL(/\/w\/family$/);
  await expect(cys.getByRole("button", { name: `Account: ${known.cy.name}` })).toBeVisible();
  await cys.context().close();

  const sams = await newPerson(browser);
  await sams.goto("/login");
  await providerButton(sams).click();
  await signInAtProvider(sams, "sam");
  await expect(sams).toHaveURL(/\/login\?.*sso=no_account/);
  await expect(sams.getByRole("alert")).toContainText(
    "Ask someone in a workspace for an invite link",
  );
  await expectAccessible(sams);
  await sams.context().close();
});

test("the admin's page says that the provider works, and what to enter there", async ({ page }) => {
  await page.goto("/login");
  await providerButton(page).click();
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/w\/family$/);

  await page.goto("/admin/sso");
  await expect(page.getByRole("region", { name: "authentik" })).toContainText("Working");
  const addresses = page.getByRole("region", { name: "Addresses for authentik" });
  await expect(addresses.getByLabel("Redirect URI")).toHaveValue(
    `${ORIGIN}/api/auth/sso/oidc/callback`,
  );
  await expect(addresses.getByLabel("Back-channel logout URI")).toHaveValue(
    `${ORIGIN}/api/auth/sso/oidc/logout`,
  );
  // Cy came through the provider and is connected, so nobody is left without a connection.
  await expect(page.getByRole("region", { name: "Accounts without a connection" })).toContainText(
    "Everyone who signs in here has connected authentik",
  );
  await expect(page.getByRole("region", { name: "When somebody leaves" })).toContainText(
    "it does not stop their API tokens",
  );
  await expectAccessible(page);
});

test("a sign-out at the provider ends Ana's session here, and the next person sees nothing of hers", async ({
  page,
}) => {
  await page.goto("/login");
  await providerButton(page).click();
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/w\/family$/);
  // Something only Ana has: a workspace of her own, which her browser now knows the name of.
  await post(page, "/api/workspaces", { name: anaOnly, slug: "ana-only" });
  await page.goto("/w/ana-only");
  await expect(page.getByRole("main")).toContainText(anaOnly);

  expect(await provider?.signOut("ana")).toBe(204);

  // Her open tab is told over its socket, asks who is signed in, and offers to sign in again.
  await expect(page.getByRole("dialog", { name: "Sign in again" })).toBeVisible();
  await page.reload();
  await expect(signInHeading(page)).toBeVisible();

  // Cy sits down at the same browser.
  await providerButton(page).click();
  await signInAtProvider(page, "cy");
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(page.getByRole("button", { name: `Account: ${known.cy.name}` })).toBeVisible();
  await expect(page.getByText(anaOnly)).toHaveCount(0);
  await page.goto("/w/ana-only");
  await expect(page.getByRole("heading", { level: 1, name: "Not found" })).toBeVisible();
  const kept = await page.evaluate(() =>
    JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage)]),
  );
  expect(kept).not.toContain("ana-only");
});
