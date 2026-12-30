/**
 * Signing in to the app at a provider that takes nothing but a passkey, with nothing in the place of anything
 * but the device that keeps the passkey: the app, the server, the provider, and a browser that the test opens
 * at the address which the app hands to the system.
 *
 * `mise run test:desktop:server` starts the server with this provider in its settings, and claims it as Ana.
 */
import {
  chromium,
  expect,
  test,
  type Browser,
  type ElectronApplication,
  type Page,
} from "@playwright/test";

import { dataWith, opened, pressOn, windowAt, World } from "../support/app.ts";
import { PasskeyProvider, PERSON } from "../support/passkey-provider.ts";

function given(name: string): string {
  const value = process.env[name] ?? "";
  if (value === "") throw new Error(`${name} is not set: mise run test:desktop:server sets it`);
  return value;
}

const origin = given("ZETTEL_DESKTOP_SERVER");
const ana = { email: given("SEEDED_EMAIL"), password: given("SEEDED_PASSWORD") };
const name = given("ZETTEL_OIDC_NAME");
const provider = new PasskeyProvider({
  issuer: given("ZETTEL_OIDC_ISSUER"),
  clientId: given("ZETTEL_OIDC_CLIENT_ID"),
  clientSecret: given("ZETTEL_OIDC_CLIENT_SECRET"),
  server: origin,
});

let world: World;
/** The browser of the system. It stays open from one sign-in to the next, as a person's does. */
let browser: Browser;
let tab: Page;
test.beforeAll(async () => {
  await provider.start();
  browser = await chromium.launch();
  tab = await browser.newPage();
  await provider.givePasskey(tab);
});
test.afterAll(async () => {
  await browser.close();
  await provider.stop();
});
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

/** What the person does in the browser, once the app has opened it: a passkey, and a yes to this question. */
async function goOnInBrowser(address: string, question: string, yes: string): Promise<void> {
  await tab.goto(address);
  await tab.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(tab.getByRole("main")).toContainText(question);
  await tab.getByRole("button", { name: yes, exact: true }).click();
  await expect(tab.getByRole("heading")).toHaveText("Go back to the Zettel app");
  expect(await tab.context().cookies(origin)).toEqual([]);
}

/**
 * Presses a button that opens the browser. The address, once the page says to go on there. The page is pressed
 * and asked by itself (`pressOn`): the tool of the test hears nothing of a page whose navigation the app has
 * stopped, until the page after it.
 */
async function pressForBrowser(app: ElectronApplication, label: string): Promise<string> {
  const page = await windowAt(app, `${origin}/`);
  const before = (await opened(app)).length;
  const button = page.getByRole("button", { name: label });
  await expect(button).toBeEnabled();
  await button.evaluate((found) => {
    found.id = "to-be-pressed";
  });
  await pressOn(page, "#to-be-pressed");
  await expect.poll(async () => (await opened(app)).length).toBe(before + 1);
  const says = (): Promise<string> => page.evaluate(() => document.body.innerText);
  await expect.poll(says).toContain("Go on in your browser");
  expect(await says()).toContain("Open the browser again");
  return (await opened(app)).at(-1) ?? "";
}

async function disconnect(page: Page): Promise<void> {
  await page.getByRole("button", { name: `Disconnect ${name}…` }).click();
  await page.getByRole("button", { name: "Disconnect", exact: true }).click();
}

test("somebody whose provider takes only a passkey connects it, signs in with it and proves who they are", async () => {
  const app = await world.start(await dataWith([origin]));
  const page = await windowAt(app, `${origin}/`);

  // Her account has a password. She connects it to the provider, from the app.
  await page.getByLabel("Email address").fill(ana.email);
  await page.getByLabel("Password", { exact: true }).fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  await page.goto(`${origin}/account/security`);
  const theApp = "Zettel app on this computer";
  await goOnInBrowser(
    await pressForBrowser(app, `Connect ${name}`),
    `Go on in the ${theApp} as ${PERSON.email}?`,
    "Go on",
  );
  await expect(page).toHaveURL(`${origin}/connect`);
  await expect(page.getByRole("main")).toContainText(ana.email);
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page).toHaveURL(`${origin}/account/security`);
  await expect(page.getByRole("button", { name: `Disconnect ${name}…` })).toBeVisible();

  // Signed out, and in again with the passkey alone. The question names the account here.
  await page.getByRole("button", { name: "Account: Ana" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login\?signed_out/);
  await goOnInBrowser(
    await pressForBrowser(app, `Continue with ${name}`),
    `Sign in to the ${theApp} as ${ana.email}?`,
    "Sign in",
  );
  await expect(page).toHaveURL(/\/w\/family$/);

  // That was no proof of who she is now, which disconnecting asks for.
  await page.goto(`${origin}/account/security`);
  await disconnect(page);
  const dialog = page.getByRole("dialog", { name: "Sign in again" });
  await expect(dialog).toBeVisible();
  await goOnInBrowser(
    await pressForBrowser(app, `Continue with ${name}`),
    `Confirm in the ${theApp} that it is you as ${ana.email}?`,
    "Confirm",
  );
  await expect(dialog).toBeHidden();
  await expect(page).toHaveURL(`${origin}/account/security`);
  await disconnect(page);
  await expect(page.getByRole("button", { name: `Connect ${name}` })).toBeVisible();
});

test("whoever goes to another screen of the app is not taken away from it by a sign-in that they left", async () => {
  const app = await world.start(await dataWith([origin]));
  const page = await windowAt(app, `${origin}/`);
  await page.getByLabel("Email address").fill(ana.email);
  await page.getByLabel("Password", { exact: true }).fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  await page.goto(`${origin}/account/security`);
  const address = new URL(await pressForBrowser(app, `Connect ${name}`));
  const waits = `http://127.0.0.1:${address.searchParams.get("port") ?? ""}/`;
  /** Without the state of the sign-in this is no answer to it: whoever listens says that there is nothing. */
  const asks = (): Promise<number | string> =>
    fetch(waits).then(
      ({ status }) => status,
      () => "nobody",
    );
  expect(await asks()).toBe(404);

  // A link of the web app, which shows the other screen without loading a page.
  await pressOn(page, 'a[href="/account/profile"]');
  await expect.poll(() => page.evaluate(() => location.pathname)).toBe("/account/profile");
  await expect.poll(asks).toBe("nobody");
});

test("whoever the server does not let in hears why on the sign-in page of the app", async () => {
  const app = await world.start(await dataWith([origin]));
  const page = await windowAt(app, `${origin}/`);
  await tab.goto(await pressForBrowser(app, `Continue with ${name}`));
  await tab.getByRole("button", { name: "Sign in with a passkey" }).click();
  // Nobody here is connected to her any more, so there is no question: the app hears why at once.
  await expect(tab.getByRole("heading")).toHaveText("Go back to the Zettel app");
  await expect(page).toHaveURL(/\/login\?.*sso=no_account/);
  await expect(page.getByRole("alert")).toContainText(name);
  await expect(page.getByRole("button", { name: `Continue with ${name}` })).toBeEnabled();
});
