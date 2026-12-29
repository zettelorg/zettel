/**
 * What a person does in a window, and what a test has to see of the app to know that something did not
 * happen: a navigation that was begun, a file that was offered, the title of a window.
 */
import {
  expect,
  type ElectronApplication,
  type FrameLocator,
  type Locator,
  type Page,
} from "@playwright/test";

import { pressOn } from "./app.ts";

/** What the main process wrote down for a test. */
interface Watched {
  readonly begun: string[];
  readonly sentOn: string[];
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
 * A finger goes down at the first place, moves along the others and is lifted where it ends, as the
 * browser's own tools send one. At one place alone it is a tap. A finger that moves scrolls the page, and
 * no tap comes of it.
 */
export async function finger(
  page: Page,
  along: readonly [{ x: number; y: number }, ...{ x: number; y: number }[]],
): Promise<void> {
  const session = await page.context().newCDPSession(page);
  const at = ({ x, y }: { x: number; y: number }): { x: number; y: number }[] => [
    { x: Math.round(x), y: Math.round(y) },
  ];
  try {
    const [down, ...moves] = along;
    await session.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(down) });
    for (const move of moves) {
      await session.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: at(move) });
    }
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } finally {
    await session.detach();
  }
}

/**
 * Presses something whose press takes its own window away, and waits for the window to be gone: "Done" in
 * quick capture, which closes its window, or a server on the screen that chooses one, which the window of
 * that server takes the place of.
 *
 * The tool's own click is not for this. After the press it waits for the page to answer, and asks the page
 * what was pressed, and a page whose window is gone answers nothing: that click fails whenever the window
 * is faster than its answer, which it sometimes is. So the window is handed the press on the side of the
 * app, as the system hands one over, and nothing here waits for the page.
 */
export async function pressAway(app: ElectronApplication, target: Locator): Promise<void> {
  const page = target.page();
  await expect(target).toBeEnabled();
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  if (box === null) throw new Error("what is to be pressed is not on the page");
  const at = { x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2) };
  // The app knows a window by what it shows, and the press is for one window.
  const pressed = await app.evaluate(
    ({ BrowserWindow }, { address, x, y }) => {
      const showing = BrowserWindow.getAllWindows().filter(
        ({ webContents }) => webContents.getURL() === address,
      );
      const [window] = showing;
      if (window === undefined || showing.length > 1) return showing.length;
      for (const type of ["mouseDown", "mouseUp"] as const) {
        window.webContents.sendInputEvent({ type, x, y, button: "left", clickCount: 1 });
      }
      return 1;
    },
    { address: page.url(), ...at },
  );
  expect(pressed, `how many windows show ${page.url()}`).toBe(1);
  await expect
    .poll(() => page.isClosed(), "whether the window that was pressed is gone")
    .toBe(true);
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
 * A frame sends the whole window to another address, by a script of its own. It does so once it has
 * answered here, and not before: where the window does go, the frame is gone with the page that it was
 * in, and a frame that is gone answers nothing. Asked to go and to answer at once, it sometimes was gone
 * first ("Frame was detached"). The timer waits for no time: it only lets the answer leave before the
 * frame goes.
 *
 * So this is over when the frame has been told. Whoever calls waits for what they mean: the page that
 * the window shows then, or the navigation that the app was asked about.
 */
export async function sendWindow(frame: FrameLocator, address: string): Promise<void> {
  await frame.locator(":root").evaluate((_root, target) => {
    setTimeout(() => {
      if (window.top !== null) window.top.location.href = target;
    });
  }, address);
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
 * Has the app write down each navigation of a window that something in it begins and each place that a
 * server sends one on to, as the app itself is asked about it and after it has answered, each time that it lets a page fill the screen or that a window stops doing so, and each
 * file that is offered to a window of the session that the first window has. A file is written down with what the app decided, and is never
 * saved: nobody is asked where to.
 */
export async function watch(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ BrowserWindow }) => {
    const watched: Watched = { begun: [], sentOn: [], offered: [], filled: [], left: [] };
    globalThis.zettelWatched = watched;
    for (const window of BrowserWindow.getAllWindows()) {
      const { webContents } = window;
      window.on("leave-full-screen", () => {
        watched.left.push(webContents.getURL());
      });
      webContents.on("will-navigate", (details) => {
        if (details.isMainFrame) watched.begun.push(details.url);
      });
      webContents.on("will-redirect", (details) => {
        if (details.isMainFrame) watched.sentOn.push(details.url);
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

/** Where a server sent a navigation of a window on to since `watch`. The app has judged each by then. */
export function sentOn(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelWatched?.sentOn ?? []);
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
