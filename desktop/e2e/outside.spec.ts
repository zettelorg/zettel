/**
 * What goes to the system's browser, and who is said to have asked the server for a page: an address
 * goes only for something that a person pressed on the page of the window, never for a press inside a
 * frame, and the app asks the server for nothing that a page chose.
 */
import {
  expect,
  test,
  type ElectronApplication,
  type FrameLocator,
  type Page,
} from "@playwright/test";

import {
  badges,
  dataWith,
  follow,
  linkOn,
  NAME,
  NAMED,
  opened,
  placeOf,
  windowAt,
  World,
} from "./support/app.ts";
import {
  begun,
  finger,
  followIn,
  frameIn,
  goTo,
  PLAYER,
  sendWindow,
  sentOn,
  tap,
  watch,
} from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

/**
 * A frame asks for a new window at each address. The app has answered all of them when this is over: a
 * page waits for its new window.
 */
async function asksFor(frame: FrameLocator, addresses: readonly string[]): Promise<void> {
  await frame.locator(":root").evaluate((_root, targets) => {
    for (const target of targets) window.open(target);
  }, addresses);
}

/** The page hands these addresses over, and then a count, which arrives after them. */
async function handsOver(
  app: ElectronApplication,
  page: Page,
  addresses: readonly string[],
  mark: number,
): Promise<void> {
  await page.evaluate(
    ({ targets, count }) => {
      for (const target of targets) window.zettelDesktop?.openExternal(target);
      window.zettelDesktop?.setUnread(count);
    },
    { targets: [...addresses], count: mark },
  );
  await expect.poll(async () => (await badges(app)).at(-1)).toBe(mark);
}

test("a press inside a frame of another site opens nothing, and a press on the page opens one address", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`, PLAYER);

  // Nobody pressed anything.
  const many = Array.from({ length: 50 }, (_, each) => `https://example.org/${String(each)}`);
  await asksFor(frame, many);
  expect(await opened(app)).toEqual([]);

  // A press inside the frame is the frame's: not for a script of it, and not for a link in it.
  await tap(page, frame);
  await asksFor(frame, ["https://example.org/for-a-script"]);
  await followIn(page, frame, "https://example.org/for-a-link");
  await asksFor(frame, ["https://example.org/after-the-link"]);
  expect(await opened(app)).toEqual([]);

  // A press on the page, on no link, is no new window for anybody: nobody says who asks for one.
  await tap(page);
  await asksFor(frame, ["https://example.org/with-the-press-of-the-page"]);
  await page.evaluate(() => {
    window.open("https://example.org/a-window-of-the-page");
  });
  expect(await opened(app)).toEqual([]);

  // It is the page's all the same: one address that the page itself hands over goes for it.
  await handsOver(app, page, ["https://example.org/page", "https://example.org/second"], 1);
  expect(await opened(app)).toEqual(["https://example.org/page"]);
});

test("a link that was pressed on the page goes, and nothing that a frame asks for at that moment", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`, PLAYER);
  const chosen = "https://example.org/chosen";
  /** A person holds the link down, the frame asks, and the person lets go. */
  const pressedWhile = async (asked: readonly string[]): Promise<void> => {
    const at = await placeOf(page, await linkOn(page, chosen, "_blank"));
    await page.mouse.move(at.x, at.y);
    await page.mouse.down();
    await asksFor(frame, asked);
    await page.mouse.up();
  };

  await pressedWhile(["https://example.org/of-the-frame", "https://example.org/another"]);
  await expect.poll(() => opened(app)).toEqual([chosen]);

  // A frame that asks for the very address gets what the person chose, once, and nothing of its own.
  await pressedWhile([chosen, "https://example.org/of-the-frame"]);
  await expect.poll(() => opened(app)).toEqual([chosen, chosen]);
  await asksFor(frame, [chosen]);
  expect(await opened(app)).toEqual([chosen, chosen]);
});

test("one press lets one address out, however many a page hands over", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const burst = (many: number, mark: number): Promise<void> =>
    handsOver(
      app,
      page,
      Array.from(
        { length: many },
        (_, each) => `https://example.org/${String(mark)}/${String(each)}`,
      ),
      mark,
    );

  await burst(3, 1);
  expect(await opened(app)).toEqual([]);

  await tap(page);
  await burst(501, 2);
  expect(await opened(app)).toEqual(["https://example.org/2/0"]);

  // A key is a press as well.
  await page.keyboard.press("Shift");
  await burst(2, 3);
  expect(await opened(app)).toEqual(["https://example.org/2/0", "https://example.org/3/0"]);
});

test("a press ends with its page, and with the next press, wherever that one is", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);

  // Somebody presses the page, and the window goes to another page of the server: the press was not on
  // that one.
  await tap(page);
  await goTo(page, `${server.origin}/w/next`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/next");
  await handsOver(app, page, ["https://example.org/of-the-page-before"], 1);
  expect(await opened(app)).toEqual([]);

  // Somebody begins to press a link and takes the pointer away, so that the link is not followed. Then
  // they press inside a frame, and the frame asks for a window at that very link.
  const begunAt = "https://example.org/begun";
  const at = await placeOf(page, await linkOn(page, begunAt, "_blank"));
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await page.mouse.move(1, 1);
  await page.mouse.up();
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`, PLAYER);
  await tap(page, frame);
  await asksFor(frame, [begunAt]);
  await handsOver(app, page, [], 2);
  expect(await opened(app)).toEqual([]);
});

test("a finger that goes down on a link and scrolls the page leaves that link to nobody", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`, PLAYER);
  const under = "https://example.org/under-the-finger";
  const link = await linkOn(page, under, "_blank");
  // Room to scroll in, below the link.
  await page.evaluate(() => {
    const tall = document.createElement("div");
    tall.style.height = "4000px";
    document.body.append(tall);
  });
  const at = await placeOf(page, link);
  const before = await page.evaluate(() => window.scrollY);

  // Down on the link, up the screen, and off: the browser takes the finger to scroll, and taps nothing.
  const up = (by: number): typeof at => ({ x: at.x, y: at.y - by });
  await finger(page, [at, up(60), up(120), up(180), up(240)]);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(before);
  // What the page said of that finger has arrived when this count has.
  await handsOver(app, page, [], 1);

  // A frame that nobody pressed asks for a window at the link that the finger began on.
  await asksFor(frame, [under]);
  await handsOver(app, page, [], 2);
  expect(await opened(app)).toEqual([]);

  // The finger was on the page all the same, and the page may send one address for it.
  await handsOver(app, page, ["https://example.org/of-the-page"], 3);
  expect(await opened(app)).toEqual(["https://example.org/of-the-page"]);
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
  await watch(app);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`);

  // A frame that sends the whole window to another place has nothing of what was pressed on the page.
  // The browser lets a frame of another site try that only once somebody has pressed something in it.
  await tap(page, frame);
  await tap(page);
  await sendWindow(frame, "https://example.org/whole-window");
  await expect.poll(() => begun(app)).toEqual(["https://example.org/whole-window"]);
  expect(await opened(app)).toEqual([]);

  // A new window at a page of the server is loaded for nobody: the app cannot tell which frame asked.
  await asksFor(frame, [`${server.origin}/w/in-a-window`]);

  // The frame sends the whole window there. The browser goes on with that itself, and says who began it.
  await sendWindow(frame, `${server.origin}/w/chosen`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/chosen");
  const asked = server.asked.filter(({ path }) => path.startsWith("/w/"));
  // Not as by the person, and without the cookie that is for the server's own pages alone.
  expect(asked.map(({ path, site, cookie }) => ({ path, site, cookie }))).toEqual([
    { path: "/w/chosen", site: "cross-site", cookie: "seen=yes" },
  ]);
  expect(await opened(app)).toEqual([]);
});

/** Where the stand-in sends `/away` on to. */
const ELSEWHERE = "http://127.0.0.1:1/";

test("a navigation that a frame began and the server sent on is the frame's, and opens nothing", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  await watch(app);
  const frame = await frameIn(page, "foreign", `${other.named(NAME)}/`);

  // Somebody pressed the frame, so that the browser lets it move the window, and then the page: that
  // press is there, unused, when the frame sends the window to a page of the server that sends it on.
  await tap(page, frame);
  await tap(page);
  await sendWindow(frame, `${server.origin}/away`);
  await expect.poll(() => sentOn(app)).toEqual([ELSEWHERE]);
  expect(await opened(app)).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);

  // The same step of the page itself is the page's, for the press that is still there.
  await goTo(page, `${server.origin}/away`);
  await expect.poll(() => opened(app)).toEqual([ELSEWHERE]);
});
