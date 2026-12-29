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
  readonly filled: string[];
  readonly left: string[];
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

/**
 * The most that a page gives a frame of another site, such as a player: its scripts, its own origin, and
 * new windows that are held to nothing. What the app keeps from a frame, it keeps from this one.
 */
export const PLAYER = "allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox";

/**
 * Puts a frame into the page and waits until it shows its page. With `sandbox` it is held to that, as
 * the frame of a player is.
 */
export async function frameIn(
  page: Page,
  id: string,
  address: string,
  sandbox?: string,
): Promise<FrameLocator> {
  await page.evaluate(
    ([name, source, held]) => {
      const frame = document.createElement("iframe");
      frame.id = name ?? "";
      if (held !== undefined) frame.setAttribute("sandbox", held);
      frame.src = source ?? "";
      document.body.append(frame);
    },
    [id, address, sandbox],
  );
  const frame = page.frameLocator(`#${id}`);
  await expect(frame.getByRole("heading")).toBeVisible();
  return frame;
}

/**
 * Puts a link into a frame and presses it where it is in the window. The frame's own tool for a click is
 * not used: it waits for a navigation that the app may have stopped (`pressOn`).
 */
export async function followIn(page: Page, frame: FrameLocator, address: string): Promise<void> {
  const link = frame.locator("a#pressed");
  await frame.locator(":root").evaluate((_root, href) => {
    const made = document.createElement("a");
    made.id = "pressed";
    made.href = href;
    made.target = "_blank";
    made.textContent = "a link of the frame";
    document.body.prepend(made);
  }, address);
  const box = await link.boundingBox();
  if (box === null) throw new Error("the frame shows no link");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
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
 * asked about it, each time that it lets a page fill the screen or that a window stops doing so, and each
 * file that is offered to a window of the session that the first window has. A file is written down with what the app decided, and is never
 * saved: nobody is asked where to.
 */
export async function watch(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ BrowserWindow }) => {
    const watched: Watched = { begun: [], offered: [], filled: [], left: [] };
    globalThis.zettelWatched = watched;
    for (const window of BrowserWindow.getAllWindows()) {
      const { webContents } = window;
      window.on("leave-full-screen", () => {
        watched.left.push(webContents.getURL());
      });
      webContents.on("will-navigate", (details) => {
        if (details.isMainFrame) watched.begun.push(details.url);
      });
      webContents.on("enter-html-full-screen", () => {
        watched.filled.push(webContents.getURL());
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

/** Where the window was each time that the app let a page fill the screen since `watch`. */
export function filled(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelWatched?.filled ?? []);
}

/** Where the window was each time that it stopped filling the screen since `watch`. */
export function left(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelWatched?.left ?? []);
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
