/**
 * A page that holds something unsaved holds back whoever leaves it, and a browser asks the person then.
 * Electron asks nobody and stays where it is, so the app asks, and these tests answer for the person.
 */
import { expect, test, type Page } from "@playwright/test";

import {
  addresses,
  answerWith,
  asked,
  choose,
  closeWindows,
  dataWith,
  follow,
  picker,
  run,
  visible,
  windowAt,
  World,
} from "./support/app.ts";
import type { StandIn } from "./support/stand-in.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

const QUESTION = "Some changes are not saved yet.";

/** The main window on a page that holds back whoever leaves, with something done in it. */
async function editing(main: Page, server: StandIn): Promise<void> {
  await follow(main, `${server.origin}/unsaved`);
  await expect(main.getByRole("heading")).toHaveText("Unsaved");
  // A page holds back only somebody who has done something in it.
  await main.getByRole("button", { name: "Edit" }).click();
}

test("a page with something unsaved is left for another screen only if the person says so", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const main = await windowAt(app, `${server.origin}/`);
  await editing(main, server);

  // "Stay": the page is as it was, and no other screen has taken its place.
  await choose(app, "Choose a server…");
  await expect.poll(() => asked(app)).toEqual([QUESTION]);
  expect(addresses(app)).toEqual([`${server.origin}/unsaved`]);
  await expect(main.getByRole("heading")).toHaveText("Unsaved");

  await answerWith(app, "leave");
  await choose(app, "Choose a server…");
  await picker(app);
  expect(await asked(app)).toEqual([QUESTION, QUESTION]);
  await expect.poll(() => app.windows().length).toBe(1);
});

test("quitting with something unsaved asks, and the app goes on as before if the person stays", async () => {
  const server = await world.server();
  const data = await dataWith([server.origin]);
  const app = await world.start(data);
  const main = await windowAt(app, `${server.origin}/`);
  await editing(main, server);

  await choose(app, "Quit Zettel");
  await expect.poll(() => asked(app)).toEqual([QUESTION]);
  await expect(main.getByRole("heading")).toHaveText("Unsaved");

  // It is not half on its way out: closing the window hides it as ever, and a second start shows it.
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);
  expect((await run(data, [])).code).toBe(0);
  await expect.poll(() => visible(app)).toEqual([true]);
  expect(addresses(app)).toEqual([`${server.origin}/unsaved`]);
  expect(await asked(app)).toEqual([QUESTION]);
});

test("a reload of such a page asks as well", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const main = await windowAt(app, `${server.origin}/`);
  await editing(main, server);
  const loads = (): number => server.asked.filter(({ path }) => path === "/unsaved").length;
  expect(loads()).toBe(1);

  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) window.webContents.reload();
  });
  await expect.poll(() => asked(app)).toEqual([QUESTION]);
  expect(loads()).toBe(1);

  await answerWith(app, "leave");
  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) window.webContents.reload();
  });
  await expect.poll(loads).toBe(2);
});
