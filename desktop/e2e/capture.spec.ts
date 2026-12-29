import { expect, test } from "@playwright/test";

import { keysFor, keysShown } from "../src/main/keys.ts";

import { addresses, choose, dataWith, picker, run, windowAt, World } from "./support/app.ts";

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
  await capture.getByRole("button", { name: "Done" }).click();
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
  await picker(app);
  expect((await run(data, ["--capture"])).code).toBe(0);
  await picker(app);
  await expect.poll(() => app.windows().length).toBe(1);
});

test("closing the window hides it, and a second start shows it again", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  await windowAt(app, server.origin);
  const visible = (): Promise<boolean[]> =>
    app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows().map((window) => window.isVisible()),
    );
  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) window.close();
  });
  await expect.poll(visible).toEqual([false]);
  expect((await run(data, [])).code).toBe(0);
  await expect.poll(visible).toEqual([true]);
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
