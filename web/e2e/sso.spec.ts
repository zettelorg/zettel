import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, ORIGIN, pathOf, read, workspaceId } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import {
  atProvider,
  ISSUER,
  known,
  NAME,
  providerPagesShown,
  signInAtProvider,
  startProvider,
  type Provider,
} from "./support/provider.ts";

/**
 * Single sign-on from end to end, with a provider of the test's own in the place of authentik.
 * The provider starts in the middle of the first test, which also shows that the server starts
 * and works without it. `sso-redirect.spec.ts` is the same server with automatic redirect on.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const anaOnly = { name: "Ana's own notes", slug: "ana-only" };

let provider: Provider | null = null;

test.afterAll(async () => {
  await provider?.stop();
});

const signInHeading = (page: Page) => page.getByRole("heading", { level: 1, name: "Sign in" });
const providerButton = (page: Page) =>
  page.getByRole("button", { name: `Continue with ${NAME}`, exact: true });
const methods = (page: Page) => page.getByRole("region", { name: "Sign-in methods" });
const connection = (page: Page) => methods(page).getByRole("listitem", { name: NAME });
const connectButton = (page: Page) =>
  connection(page).getByRole("button", { name: `Connect ${NAME}` });

/** The provider, started by the first test. After a failure the tests go on in a new process. */
async function withProvider(): Promise<Provider> {
  provider ??= await startProvider();
  return provider;
}

/** Signs in with the form. The password field has no role of its own, so it goes by its label. */
async function signInWithPassword(page: Page): Promise<void> {
  await page.goto("/login");
  await page.getByRole("textbox", { name: "Email address" }).fill(ana.email);
  await page.getByLabel("Password", { exact: true }).fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
}

/** Signs in with the provider's button, as somebody whose account is connected. */
async function signInThroughProvider(page: Page, who: "ana" | "cy"): Promise<void> {
  await page.goto("/login");
  await providerButton(page).click();
  await signInAtProvider(page, who);
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(page.getByRole("button", { name: `Account: ${known[who].name}` })).toBeVisible();
}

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

  // The sign-in page offers the provider without asking it, so the button is there at once.
  await providerButton(page).click();
  await expect(page.getByRole("alert")).toContainText(`${NAME} does not answer`);
  await expect(page.getByRole("textbox", { name: "Email address" })).toBeEditable();
  await expectAccessibleAtEverySize(page);

  await withProvider();
  // The server asks a provider that failed again after ten seconds at most.
  await expect(async () => {
    await providerButton(page).click();
    await expect(page).toHaveURL(atProvider, { timeout: 2000 });
  }).toPass({ timeout: 20_000 });

  // The provider knows an Ana, and nothing here is connected to her: without an invite that is
  // no account, whatever she is called.
  await signInAtProvider(page, "ana");
  await expect(page).toHaveURL(/\/login\?.*sso=no_account/);
  await expect(page.getByRole("alert")).toContainText("you have no account here yet");
  await expectAccessibleAtEverySize(page);
});

test("Ana connects her account after seeing both addresses, and signs in with the button", async ({
  page,
}) => {
  await withProvider();
  await signInWithPassword(page);
  await page.goto("/account/security");
  await expect(connection(page)).toContainText("Not connected");
  await expectAccessibleAtEverySize(page);

  // She starts to connect in another tab first, and is asked there.
  const other = await page.context().newPage();
  await other.goto("/account/security");
  await connectButton(other).click();
  await signInAtProvider(other, "ana");
  await expect(other).toHaveURL(/\/connect$/);
  await expect(other.getByRole("button", { name: "Connect", exact: true })).toBeVisible();

  // Then she starts again in this tab. The provider knows her from a moment ago and asks nothing.
  // The server keeps one question for a browser: this newer one.
  await connectButton(page).click();
  await expect(page).toHaveURL(/\/connect$/);
  const question = page.getByRole("main");
  await expect(question).toContainText(known.ana.email);
  await expect(question).toContainText(ana.email);
  await expectAccessibleAtEverySize(page);

  // A yes in the other tab names the older question. It connects nothing, and says so.
  await other.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(
    other.getByRole("heading", { level: 1, name: "This question is no longer open" }),
  ).toBeVisible();
  await expect(other.getByRole("main")).toContainText("Nothing was connected from this page");
  await expectAccessibleAtEverySize(other);
  await other.goto("/account/security");
  await expect(connection(other)).toContainText("Not connected");
  await other.close();

  // The yes to the open question is the one that counts.
  await page.getByRole("button", { name: "Connect", exact: true }).click();

  await expect(page).toHaveURL(/\/account\/security$/);
  await expect(connection(page)).toContainText("Connected");
  await expect(connection(page)).toContainText(known.ana.email);
  await expectAccessibleAtEverySize(page);

  // A second tab of the same browser, open while she signs out in the first.
  const second = await page.context().newPage();
  await second.goto("/w/family");
  await expect(second.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();

  await signOutOfZettel(page, ana.name);
  // The provider's own page for it, with the name this server has there.
  await expect(page.getByRole("link", { name: `Sign out of ${NAME} too` })).toHaveAttribute(
    "href",
    `${ISSUER}/end-session?client_id=zettel`,
  );
  await second.reload();
  await expect(signInHeading(second)).toBeVisible();
  await expect(second).toHaveURL(/\/login/);
  await second.close();

  // The provider still knows her in this browser, so its button signs her in without asking:
  // no page of the provider is shown on the way.
  const shown = providerPagesShown(page);
  await providerButton(page).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(page.getByRole("button", { name: `Account: ${ana.name}` })).toBeVisible();
  expect(shown).toEqual([]);
});

test("Cy joins by an invite through the provider, and a stranger is told to ask for one", async ({
  page,
  browser,
}) => {
  await withProvider();
  await signInThroughProvider(page, "ana");
  const made = await call(page, "POST /api/workspaces/{workspace_id}/invites", {
    path: { workspace_id: await workspaceId(page, "family") },
    body: { role: "member", label: "Cy", lifetime: "day" },
  });
  expect(made.status).toBe(201);
  const link = pathOf(read(made.body, "link", "url"));
  const token = link.split("#").at(-1) ?? "";

  const cys = await newPerson(browser);
  await cys.goto(link);
  await cys.getByRole("button", { name: `Join with ${NAME}`, exact: true }).click();
  // The invite's token went to the server in a request, and is in no address on the way.
  await expect(cys).toHaveURL(atProvider);
  expect(cys.url()).not.toContain(token);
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
  await sams.context().close();
});

test("the admin's page says that the provider answers, and what to enter there", async ({
  page,
}) => {
  await withProvider();
  await signInThroughProvider(page, "ana");

  await page.goto("/admin/sso");
  await expect(page.getByRole("region", { name: NAME, exact: true })).toContainText("Answers");
  const addresses = page.getByRole("region", { name: `Addresses for ${NAME}` });
  await expect(addresses.getByRole("textbox", { name: "Redirect URI" })).toHaveValue(
    `${ORIGIN}/api/auth/sso/oidc/callback`,
  );
  await expect(addresses.getByRole("textbox", { name: "Back-channel logout URI" })).toHaveValue(
    `${ORIGIN}/api/auth/sso/oidc/logout`,
  );
  // Cy came through the provider and is connected, so nobody is left without a connection.
  await expect(page.getByRole("region", { name: "Accounts without a connection" })).toContainText(
    `Everyone who signs in here has connected ${NAME}`,
  );
  await expect(page.getByRole("region", { name: "When somebody leaves" })).toContainText(
    "it does not stop their API tokens",
  );
  await expectAccessibleAtEverySize(page);
});

test("a sign-out at the provider ends Ana's session here, and the next person sees nothing of hers", async ({
  page,
}) => {
  const there = await withProvider();
  await signInThroughProvider(page, "ana");
  // Something only Ana has: a workspace of her own, whose name her browser now knows.
  const made = await call(page, "POST /api/workspaces", { body: anaOnly });
  expect(made.status, JSON.stringify(made.body)).toBeLessThan(300);
  await page.goto(`/w/${anaOnly.slug}`);
  await expect(page.getByRole("main")).toContainText(anaOnly.name);

  expect(await there.signOut("ana")).toBe(204);

  // The session is gone on the server at once. The page learns it when it next asks.
  await page.goto("/login");
  await expect(signInHeading(page)).toBeVisible();

  // Cy sits down at the same browser. The provider has forgotten Ana, so it asks who this is.
  await providerButton(page).click();
  await signInAtProvider(page, "cy");
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(page.getByRole("button", { name: `Account: ${known.cy.name}` })).toBeVisible();
  await expect(page.getByText(anaOnly.name)).toHaveCount(0);
  await page.goto(`/w/${anaOnly.slug}`);
  await expect(page.getByRole("heading", { level: 1, name: "Not found" })).toBeVisible();
  const kept = await page.evaluate(() =>
    JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage)]),
  );
  expect(kept).not.toContain(anaOnly.slug);
});
