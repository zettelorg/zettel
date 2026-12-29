import { type BrowserContext, chromium, expect, test, type Page } from "@playwright/test";

import { claim, expectFits, fillSignIn, ORIGIN, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { makePage, ownSpace, row, titleField, tree } from "./support/pages.ts";
import { comeToRest } from "./support/rest.ts";

/**
 * Zettel as an installed app. No test can install it, but the browser can be started with a window
 * of the kind that an installed app gets, without its bars: `display-mode: standalone` is true in
 * it, which is all that the app itself sees of being installed. What a system does around such a
 * window is not here: where a link to another site opens, or which app a link to a page opens.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const DESKTOP = { width: 1280, height: 720 };
const PHONE = { width: 390, height: 844 };

const windows: BrowserContext[] = [];

test.afterEach(async () => {
  for (const one of windows.splice(0)) await one.close();
});

/**
 * Opens the window of the app, with nobody signed in. It takes the whole browser of the image and
 * not the one without windows that the other tests run in, which knows no such window. Nothing
 * of it is kept after the test.
 */
async function appWindow(viewport = DESKTOP): Promise<Page> {
  const context = await chromium.launchPersistentContext("", {
    channel: "chromium",
    args: [`--app=${ORIGIN}/login`],
    baseURL: ORIGIN,
    reducedMotion: "reduce",
    viewport,
  });
  windows.push(context);
  const page = context.pages()[0] ?? (await context.waitForEvent("page"));
  expect(await page.evaluate("matchMedia('(display-mode: standalone)').matches")).toBe(true);
  return page;
}

const back = (page: Page) => page.getByRole("button", { name: "Back", exact: true });
const forward = (page: Page) => page.getByRole("button", { name: "Forward", exact: true });

test("the installed app has a way back and forward of its own, and a browser has only its own", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await expect(tree(page)).toBeVisible();
  await expect(back(page)).toHaveCount(0);
  const space = await ownSpace(page);
  await makePage(page, "Plan", { in: "space", space_id: space });
  await makePage(page, "Recipes", { in: "space", space_id: space });

  const app = await appWindow();
  await signIn(app, ana);
  await expect(tree(app)).toBeVisible();
  await expect(forward(app)).toBeDisabled();

  await row(app, "Plan").click();
  await expect(titleField(app)).toHaveValue("Plan");
  await row(app, "Recipes").click();
  await expect(titleField(app)).toHaveValue("Recipes");
  await expect(forward(app)).toBeDisabled();

  await back(app).click();
  await expect(titleField(app)).toHaveValue("Plan");
  await forward(app).click();
  await expect(titleField(app)).toHaveValue("Recipes");
  await expect(forward(app)).toBeDisabled();

  await back(app).click();
  await back(app).click();
  await expect(app).toHaveURL(/\/w\/family$/);
  await expect(forward(app)).toBeEnabled();
  await expectAccessible(app);
});

test("it opens where it was left, and signing out leaves nothing of that", async () => {
  const app = await appWindow();
  await signIn(app, ana);
  await row(app, "Plan").click();
  await expect(app).toHaveURL(/\/p\/plan-[0-9a-f]{32}$/);
  // The place is noted when its screen is there, which is after its address.
  await expect(titleField(app)).toHaveValue("Plan");

  // The icon always opens the start.
  await app.goto("/");
  await expect(app).toHaveURL(/\/p\/plan-[0-9a-f]{32}$/);
  await expect(titleField(app)).toHaveValue("Plan");

  await app.goto("/account/security");
  await expect(app.getByRole("heading", { level: 1 })).toBeVisible();
  await app.goto("/");
  await expect(app).toHaveURL(/\/account\/security$/);

  await app.getByRole("button", { name: "Account: Ana" }).click();
  await app.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(app).toHaveURL(/\/login/);
  // What is kept on purpose says only that somebody signed out here. Where they were is gone.
  const kept = "Object.keys(localStorage).concat(Object.keys(sessionStorage))";
  const names = await app.evaluate<string[]>(kept);
  expect(names.filter((name) => name.includes("last-"))).toEqual([]);
  // The browser keeps nothing of the app to show later: no worker, and no cache.
  const workers = "navigator.serviceWorker.getRegistrations().then((all) => all.length)";
  expect(await app.evaluate(workers)).toBe(0);
  expect(await app.evaluate("caches.keys()")).toEqual([]);

  await fillSignIn(app, ana);
  await expect(app).toHaveURL(/\/w\/family$/);
});

test("a browser misses nothing that it asks for before it installs, and the account says how", async ({
  page,
}) => {
  await signIn(page, ana);
  const manifest = await page.request.get("/manifest.webmanifest");
  expect(manifest.headers()["cache-control"]).toBe("no-store");
  expect(await manifest.json()).toMatchObject({ id: "/", scope: "/", display: "standalone" });
  const browser = await page.context().newCDPSession(page);
  expect(await browser.send("Page.getInstallabilityErrors")).toEqual({ installabilityErrors: [] });

  // This browser has no window to install into and so offers nothing: the words say where to look.
  await page.goto("/account/profile");
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Install Zettel" })).toBeVisible();
  await expect(main.getByText("Look in the menu of the browser for “Install”")).toBeVisible();

  const app = await appWindow();
  await signIn(app, ana);
  await app.goto("/account/profile");
  await expect(
    app.getByRole("main").getByText("Zettel is installed here. This is its own window."),
  ).toBeVisible();
  await expect(app.getByRole("main").getByText("Look in the menu of the browser")).toHaveCount(0);
});

/** Run in the page, as text: the colour that the page asks the system to give its own bar, and its own. */
const colours = `(() => {
  const [r = 0, g = 0, b = 0] = getComputedStyle(document.body).backgroundColor.match(/\\d+/g) ?? [];
  const hex = "#" + [r, g, b].map((part) => Number(part).toString(16).padStart(2, "0")).join("");
  return [document.querySelector('meta[name="theme-color"]').content, hex];
})()`;

/** What a box keeps free at one of its edges, in pixels. */
async function padding(page: Page, selector: string, edge: "Top" | "Bottom"): Promise<number> {
  const box = `document.querySelector(${JSON.stringify(selector)})`;
  return page.evaluate<number>(`parseFloat(getComputedStyle(${box}).padding${edge})`);
}

test("on a phone it keeps clear of the edges that the screen takes, in both themes", async () => {
  const app = await appWindow(PHONE);
  const browser = await app.context().newCDPSession(app);
  await signIn(app, ana);
  const drawer = app.getByRole("button", { name: "Open sidebar" });
  await expect(drawer).toBeVisible();

  // Upright: the clock at the top, and the bar of the system at the bottom.
  await browser.send("Emulation.setSafeAreaInsetsOverride", { insets: { top: 47, bottom: 34 } });
  await expect.poll(() => padding(app, "header", "Top")).toBe(47);
  expect(await padding(app, "main", "Bottom")).toBe(34);
  expect((await drawer.boundingBox())?.y).toBeGreaterThanOrEqual(47);
  await expectFits(app);
  await expectAccessible(app);
  for (const theme of ["dark", "light"] as const) {
    await app.emulateMedia({ colorScheme: theme });
    await expect(app.locator("html")).toHaveAttribute("data-theme", theme);
    // The page fades to its new colour.
    await comeToRest(app);
    const [bar, canvas] = await app.evaluate<[string, string]>(colours);
    expect(bar, theme).toBe(canvas);
  }

  // The top bar of a phone is full, so the way back is the first thing in the drawer.
  await expect(back(app)).toHaveCount(0);
  await drawer.click();
  await expect(back(app)).toBeVisible();
  expect((await back(app).boundingBox())?.y).toBeGreaterThanOrEqual(47);
  await expectAccessible(app);
  await row(app, "Plan").click();
  await expect(titleField(app)).toHaveValue("Plan");
  await drawer.click();
  await back(app).click();
  await expect(app).toHaveURL(/\/w\/family$/);
  await expect(tree(app)).toBeHidden();

  // On its side the sidebar has a column of its own: the camera at one end, the bar of the system below.
  await app.setViewportSize({ width: PHONE.height, height: PHONE.width });
  await browser.send("Emulation.setSafeAreaInsetsOverride", {
    insets: { left: 47, right: 47, bottom: 21 },
  });
  await expect.poll(() => padding(app, "header", "Top")).toBe(0);
  const account = await app.getByRole("button", { name: "Account: Ana" }).boundingBox();
  expect((await tree(app).boundingBox())?.x).toBeGreaterThanOrEqual(47);
  expect((account?.x ?? 0) + (account?.width ?? 0)).toBeLessThanOrEqual(PHONE.height - 47);
  await expect(back(app)).toBeVisible();
  await expectFits(app);
});
