/**
 * Each way in which a person presses something (`src/shared/presses.ts`), on a link of the page: the app
 * sees the press, the page says that it was on it, and the two are of one moment, so the first press of a
 * window opens its link, and so does every one after it.
 */
import { expect, test, type Page } from "@playwright/test";

import type { WayName } from "../src/shared/presses.ts";

import { dataWith, linkOn, opened, placeOf, windowAt, World } from "./support/app.ts";
import { tap } from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

/** Sends the page what the browser's own tools send for an input, as the system would. */
async function input(page: Page, send: (to: Sender) => Promise<void>): Promise<void> {
  const session = await page.context().newCDPSession(page);
  try {
    await send(session);
  } finally {
    await session.detach();
  }
}
type Sender = Awaited<ReturnType<ReturnType<Page["context"]>["newCDPSession"]>>;

/** How a person follows a link of the page in each way. A new way to press needs its line here. */
const FOLLOWS: Record<WayName, (page: Page, link: string) => Promise<void>> = {
  mouse: async (page, link) => {
    const at = await placeOf(page, link);
    await page.mouse.click(at.x, at.y);
  },
  // A finger goes down and up at one place. The browser makes the tap of it afterwards.
  finger: async (page, link) => {
    const at = await placeOf(page, link);
    const point = { x: Math.round(at.x), y: Math.round(at.y) };
    await input(page, async (to) => {
      await to.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
      await to.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    });
  },
  pen: async (page, link) => {
    const at = await placeOf(page, link);
    const tip = { ...at, button: "left", clickCount: 1, pointerType: "pen" } as const;
    await input(page, async (to) => {
      await to.send("Input.dispatchMouseEvent", { type: "mousePressed", ...tip });
      await to.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...tip });
    });
  },
  // The link has the keys, as after Tab, and Enter follows it. The page is asked itself: the tool's own
  // way to find something waits for a navigation that the app has stopped (`pressOn`).
  key: async (page, link) => {
    await page.evaluate((selector) => {
      const found = document.querySelector(selector);
      if (found instanceof HTMLElement) found.focus();
    }, link);
    await page.keyboard.press("Enter");
  },
};

for (const [way, follows] of Object.entries(FOLLOWS)) {
  test(`a link of the page that is followed with ${way} opens at the first press, and at each one after it`, async () => {
    const server = await world.server();
    const app = await world.start(await dataWith([server.origin]));
    const page = await windowAt(app, server.origin);
    const [first, here, third] = ["first", "here", "third"].map(
      (name) => `https://example.org/${way}/${name}`,
    );
    if (first === undefined || here === undefined || third === undefined)
      throw new Error("no address");

    // Nobody has pressed anything in this window. A link for a new tab is all that the app learns of
    // whoever asks for one, so the press has to be the one that the page told of.
    await follows(page, await linkOn(page, first, "_blank"));
    await expect.poll(() => opened(app)).toEqual([first]);
    // A link that would take the window itself there.
    await follows(page, await linkOn(page, here));
    await expect.poll(() => opened(app)).toEqual([first, here]);
    // After a press of another kind, which was on no link.
    await tap(page);
    await follows(page, await linkOn(page, third, "_blank"));
    await expect.poll(() => opened(app)).toEqual([first, here, third]);
  });
}
