/**
 * What a person does in a window, and what a test has to see of the app to know that something did not
 * happen: a navigation that was begun, a file that was offered, the title of a window.
 */
import { expect, type ElectronApplication, type FrameLocator, type Page } from "@playwright/test";

import { pressOn } from "./app.ts";

/** What the main process wrote down for a test. */
interface Watched {
  readonly begun: string[];
  readonly offered: string[];
}

declare global {
  var zettelWatched: Watched | undefined;
}

/** The path that begins a sign-in at a provider, on the stand-in server. */
export const START = "/api/auth/sso/test/start";

/**
 * Presses something that does nothing by itself: the heading of the page, or of a frame in it. The app
 * counts it as a person deciding something, which is all that this is for.
 */
export async function tap(page: Page, frame?: FrameLocator): Promise<void> {
  if (frame === undefined) {
    await pressOn(page, "h1");
    return;
  }
  // A frame says where it is in the window only through the tool, which is asked before the page has
  // begun any navigation that the app stops (`pressOn`).
  const box = await frame.getByRole("heading").first().boundingBox();
  if (box === null) throw new Error("the frame shows no heading");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/** Puts a frame into the page and waits until it shows its page. */
export async function frameIn(page: Page, id: string, address: string): Promise<FrameLocator> {
  await page.evaluate(
    ([name, source]) => {
      const frame = document.createElement("iframe");
      frame.id = name ?? "";
      frame.src = source ?? "";
      document.body.append(frame);
    },
    [id, address],
  );
  const frame = page.frameLocator(`#${id}`);
  await expect(frame.getByRole("heading")).toBeVisible();
  return frame;
}

/**
 * The page asks the server where a sign-in begins, and reads the answer to its end as the web app does. The
 * app has heard the answer by then: the browser tells the page of the end of an answer after the app.
 */
export async function beginSignIn(page: Page): Promise<void> {
  await page.evaluate(async (start) => {
    const answer = await fetch(start, { method: "POST" });
    await answer.json();
  }, START);
}

/** The page sends its window to an address by itself, as a script does after that answer. */
export async function goTo(page: Page, address: string): Promise<void> {
  await page.evaluate((target) => {
    window.location.href = target;
  }, address);
}

/**
 * Has the app write down each navigation of a window that something in it begins, as the app itself is
 * asked about it, and each file that is offered to a window of the session that the first window has. A
 * file is written down with what the app decided, and is never saved: nobody is asked where to.
 */
export async function watch(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ BrowserWindow }) => {
    const watched: Watched = { begun: [], offered: [] };
    globalThis.zettelWatched = watched;
    for (const { webContents } of BrowserWindow.getAllWindows()) {
      webContents.on("will-navigate", (details) => {
        if (details.isMainFrame) watched.begun.push(details.url);
      });
      webContents.session.on("will-download", (event, item) => {
        watched.offered.push(`${event.defaultPrevented ? "refused" : "taken"} ${item.getURL()}`);
        event.preventDefault();
      });
    }
  });
}

/** The navigations that were begun in a window since `watch`. */
export function begun(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelWatched?.begun ?? []);
}

/** The files that were offered since `watch`, each with what the app decided about it. */
export function offered(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelWatched?.offered ?? []);
}

/** The title of each window, as the system shows it on the window. */
export function titles(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map((window) => window.getTitle()),
  );
}
