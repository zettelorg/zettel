import { expect, test, type Page } from "@playwright/test";

import { setUp, signIn } from "./support/app.ts";
import { door } from "./support/search.ts";

/**
 * What draws the toasts is a file that is fetched beside the first screen, by a request of its own.
 * How a browser fetches a file a second time after it could not is each engine's own, so the tests
 * are run in each: `toasts.spec.ts`, `…-firefox` and `…-webkit`.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** The file with what draws the toasts. */
const DRAWN = /\/assets\/Toasts-[\w-]+\.js$/;
/** Where a new page is made. */
const PAGES = /\/api\/workspaces\/[^/]+\/pages$/;

const newPage = (page: Page) => page.getByRole("button", { name: "New page", exact: true });
/**
 * The toast for a change whose answer never came, among the toasts. It stays until somebody closes
 * it. Its words are on the page a second time, for a screen reader.
 */
const lost = (page: Page) =>
  page
    .getByRole("region", { name: "Notifications" })
    .getByText("We don't know if this went through.");

/** Asks for a new page while the request for it is cut off, which is what raises the toast. */
async function loseAnAnswer(page: Page): Promise<void> {
  await page.route(PAGES, (route) =>
    route.request().method() === "POST" ? route.abort() : route.fallback(),
  );
  const cut = page.waitForEvent("requestfailed", (request) => PAGES.test(request.url()));
  await newPage(page).click();
  await cut;
}

export function toasts(): void {
  test("the first screen does not wait for the toasts, and a toast waits for what draws it", async ({
    page,
  }) => {
    const arrival = door();
    const asked = door();
    await page.route(DRAWN, async (route) => {
      asked.open();
      await arrival.opened;
      await route.continue();
    });
    // WebKit holds `load` back for as long as a file has not come that the code of the page asked
    // for before it, and the other engines do not. The file is often asked for that early, and this
    // test keeps it from coming: a navigation that waits for `load` would never end there. So this
    // one does not wait for it, and the screen is waited for by what is on it.
    await setUp(page, ana, "Family");
    await page.goto("/", { waitUntil: "commit" });

    // The screen is there to work with, and the file was asked for without anybody doing anything.
    await expect(newPage(page)).toBeVisible();
    await asked.opened;

    await loseAnAnswer(page);
    await expect(lost(page)).toBeHidden();

    arrival.open();
    await expect(lost(page)).toBeVisible();
    // It is the toast as it always was, and its button puts it away. A toast that interrupts is read
    // out from a copy of its words, and is itself kept from a screen reader until the focus is in it.
    await page.getByRole("button", { name: "Dismiss", includeHidden: true }).click();
    await expect(lost(page)).toBeHidden();
  });

  test("a toast whose file could not be fetched fetches it again, and is shown", async ({
    page,
  }) => {
    const fetches: string[] = [];
    await page.route(DRAWN, (route) => {
      fetches.push(route.request().url());
      return fetches.length === 1 ? route.abort() : route.continue();
    });
    const failed = page.waitForEvent("requestfailed", (request) => DRAWN.test(request.url()));
    await signIn(page, ana);
    await expect(newPage(page)).toBeVisible();
    await failed;

    await loseAnAnswer(page);

    await expect(lost(page)).toBeVisible();
    expect(fetches).toHaveLength(2);
  });
}
