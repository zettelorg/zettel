import { expect, test } from "@playwright/test";

import { keysFor, keysShown } from "../src/main/keys.ts";

import {
  addresses,
  choose,
  closeWindows,
  dataWith,
  follow,
  picker,
  remembered,
  run,
  told,
  visible,
  windowAt,
  World,
} from "./support/app.ts";
import { pressAway } from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("a second start with --capture opens quick capture in the app that runs", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  await windowAt(app, `${server.origin}/`);

  const second = await run(data, ["--capture"]);
  expect(second.code).toBe(0);
  const capture = await windowAt(app, `${server.origin}/capture`);
  await expect(capture.getByRole("heading")).toHaveText("Capture");
  // It is a page of the server like the other, with the same bridge.
  expect(await capture.evaluate(() => typeof window.zettelDesktop)).toBe("object");
  expect(app.windows()).toHaveLength(2);

  // Once more: the same window, not a second one.
  expect((await run(data, ["--capture"])).code).toBe(0);
  await expect.poll(() => server.asked.filter(({ path }) => path === "/capture").length).toBe(1);

  // The page closes its window when it is done.
  await pressAway(app, capture.getByRole("button", { name: "Done" }));
  await expect.poll(() => addresses(app)).toEqual([`${server.origin}/`]);
});

test("a start with --capture shows the app and quick capture", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]), ["--capture"]);
  await windowAt(app, `${server.origin}/capture`);
  await windowAt(app, `${server.origin}/`);
});

test("without a server, quick capture asks for one", async () => {
  const data = await dataWith([]);
  const app = await world.start(data);
  const screen = await picker(app);
  // Out of sight first, so that it is the second start that brings the screen back.
  await screen.getByLabel("Address").fill("notes.example");
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);
  expect((await run(data, ["--capture"])).code).toBe(0);
  await expect.poll(() => visible(app)).toEqual([true]);
  // It is the same screen, with what somebody was typing there.
  await expect(screen.getByLabel("Address")).toHaveValue("notes.example");
  expect(app.windows()).toHaveLength(1);
});

test("closing the window hides it, and a second start shows it again", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  await windowAt(app, server.origin);
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);
  expect((await run(data, [])).code).toBe(0);
  await expect.poll(() => visible(app)).toEqual([true]);
});

test("quick capture that cannot be opened goes alone, and the main window stays as it is", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  const main = await windowAt(app, `${server.origin}/`);
  // The server is gone, which is when a page has most that is not saved yet.
  await server.close();

  expect((await run(data, ["--capture"])).code).toBe(0);
  await expect
    .poll(() => told(app))
    .toEqual([
      `Quick capture could not be opened. ${server.origin} could not be loaded (ERR_CONNECTION_REFUSED).`,
    ]);
  // The test tool hears of a window that is gone a moment after the app has said so.
  await expect.poll(() => addresses(app)).toEqual([`${server.origin}/`]);
  await expect(main.getByRole("heading")).toHaveText("Stand-in /");
});

test("quick capture goes with its server, when another one is opened or it is forgotten", async () => {
  const [first, second] = [await world.server(), await world.server()];
  const data = await dataWith([first.origin, second.origin]);
  const app = await world.start(data);
  await windowAt(app, `${second.origin}/`);
  await choose(app, "Choose a server…");
  const screen = await picker(app);

  // The screen that chooses a server is up, and the chosen server is still the second.
  expect((await run(data, ["--capture"])).code).toBe(0);
  await windowAt(app, `${second.origin}/capture`);
  await pressAway(app, screen.getByRole("listitem").first().getByRole("button", { name: "Open" }));
  await windowAt(app, `${first.origin}/`);
  // A note would have gone to the server that is no longer the chosen one.
  await expect.poll(() => addresses(app)).toEqual([`${first.origin}/`]);

  await choose(app, "Choose a server…");
  const again = await picker(app);
  expect((await run(data, ["--capture"])).code).toBe(0);
  await windowAt(app, `${first.origin}/capture`);
  const row = again.getByRole("listitem").filter({ hasText: first.origin });
  await row.getByRole("button", { name: "Forget" }).click();
  await row.getByRole("button", { name: "Forget and sign out here?" }).click();
  await expect.poll(() => remembered(data)).toEqual([second.origin]);
  // No page of a server that was forgotten runs on, to store again what was just removed.
  await expect.poll(() => addresses(app).filter((at) => at.startsWith(first.origin))).toEqual([]);
});

test("quick capture in the main window takes that window with it, and the app opens a new one", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  const main = await windowAt(app, `${server.origin}/`);
  // Nothing of the app leads there, but a link of the server can.
  await follow(main, `${server.origin}/capture`);
  const capture = await windowAt(app, `${server.origin}/capture`);
  expect(app.windows()).toHaveLength(1);

  // The page says that it is done, as it does in the small window, and knows nothing of windows.
  await pressAway(app, capture.getByRole("button", { name: "Done" }));
  await expect.poll(() => addresses(app)).toEqual([]);

  // The app is still there, and a second start shows the server from its beginning.
  expect((await run(data, [])).code).toBe(0);
  await windowAt(app, `${server.origin}/`);
  await expect.poll(() => addresses(app)).toEqual([`${server.origin}/`]);
});

test("a press that takes its window away is over when the window is gone, however soon that is", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const main = await windowAt(app, `${server.origin}/`);
  // Sooner than any page closes its window: with the press itself, before the page has said a word about it.
  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) {
      window.webContents.on("input-event", (_event, { type }) => {
        if (type === "mouseUp") window.destroy();
      });
    }
  });
  await pressAway(app, main.getByRole("heading"));
  await expect.poll(() => addresses(app)).toEqual([]);
});

test("the app says whether the shortcut for quick capture is taken", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  await windowAt(app, server.origin);
  const keys = keysFor(process.platform);
  const taken = await app.evaluate(
    ({ globalShortcut }, accelerator) => globalShortcut.isRegistered(accelerator),
    keys,
  );
  await choose(app, "Choose a server…");
  const screen = await picker(app);
  const said = taken
    ? `Quick capture opens with ${keysShown(process.platform)}.`
    : `${keysShown(process.platform)} could not be taken for quick capture`;
  await expect(screen.locator("#shortcut")).toContainText(said);
  // Whatever the system said, the command is a way that always works: see the first test.
});
