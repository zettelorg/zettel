/**
 * What goes to the system's browser, and who is said to have asked the server for a page: an address
 * goes only for something that a person pressed, and the app asks the server for nothing that a page chose.
 */
import { expect, test } from "@playwright/test";

import { badges, dataWith, follow, NAME, NAMED, opened, windowAt, World } from "./support/app.ts";
import { begun, frameIn, goTo, tap, watch } from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("a frame of another site sends nothing to the system's browser unless somebody pressed something", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`);
  const inFrame = frame.locator(":root");

  // The app has answered each of these when the frame goes on: a page waits for its new window.
  await inFrame.evaluate(() => {
    for (let each = 0; each < 50; each += 1) window.open(`https://example.org/${String(each)}`);
  });
  expect(await opened(app)).toEqual([]);

  // One press inside the frame, and one address.
  await tap(page, frame);
  await inFrame.evaluate(() => {
    window.open("https://example.org/first");
    window.open("https://example.org/second");
  });
  expect(await opened(app)).toEqual(["https://example.org/first"]);
});

test("one press lets one address out, however many a page hands over", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  /** Hands over this many addresses, and then a count, which arrives after them. */
  const burst = (many: number, mark: number): Promise<void> =>
    page.evaluate(
      ([addresses, count]) => {
        for (let each = 0; each < (addresses ?? 0); each += 1) {
          window.zettelDesktop?.openExternal(
            `https://example.org/${String(count)}/${String(each)}`,
          );
        }
        window.zettelDesktop?.setUnread(count ?? 0);
      },
      [many, mark],
    );

  await burst(3, 1);
  await expect.poll(() => badges(app)).toEqual([1]);
  expect(await opened(app)).toEqual([]);

  await tap(page);
  await burst(501, 2);
  await expect.poll(() => badges(app)).toEqual([1, 2]);
  expect(await opened(app)).toEqual(["https://example.org/2/0"]);

  // A key is a press as well.
  await page.keyboard.press("Shift");
  await burst(2, 3);
  await expect.poll(() => badges(app)).toEqual([1, 2, 3]);
  expect(await opened(app)).toEqual(["https://example.org/2/0", "https://example.org/3/0"]);
});

test("a page that sends its window to another place by itself opens nothing", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await watch(app);

  await goTo(page, "https://example.org/by-itself");
  await expect.poll(() => begun(app)).toEqual(["https://example.org/by-itself"]);
  expect(await opened(app)).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);

  await follow(page, "https://example.org/pressed");
  await expect.poll(() => opened(app)).toEqual(["https://example.org/pressed"]);
});

test("the server is told who asked for a page that a frame sent the window to", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`);
  const inFrame = frame.locator(":root");

  // A new window at a page of the server is loaded for nobody: the app cannot tell which frame asked.
  await tap(page, frame);
  await inFrame.evaluate((_root, address) => {
    window.open(address);
  }, `${server.origin}/w/in-a-window`);

  // The frame sends the whole window there. The browser goes on with that itself, and says who began it.
  await inFrame.evaluate((_root, address) => {
    if (window.top !== null) window.top.location.href = address;
  }, `${server.origin}/w/chosen`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/chosen");
  const asked = server.asked.filter(({ path }) => path.startsWith("/w/"));
  // Not as by the person, and without the cookie that is for the server's own pages alone.
  expect(asked.map(({ path, site, cookie }) => ({ path, site, cookie }))).toEqual([
    { path: "/w/chosen", site: "cross-site", cookie: "seen=yes" },
  ]);
  expect(await opened(app)).toEqual([]);
});
