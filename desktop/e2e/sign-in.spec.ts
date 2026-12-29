/**
 * The one way out of the server: the window is at another place only through a navigation that its own
 * page began after the server told that page where a sign-in begins.
 */
import { expect, test } from "@playwright/test";

import { dataWith, follow, opened, pressOn, showing, windowAt, World } from "./support/app.ts";
import {
  beginSignIn,
  begun,
  filled,
  frameIn,
  goTo,
  left,
  sendWindow,
  START,
  tap,
  titles,
  watch,
} from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("a window that is sent to an empty page is taken home, and leaves for nothing from there", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);

  for (const empty of [() => goTo(page, "about:blank"), () => follow(page, "about:blank")]) {
    await page.goto(`${server.origin}/w/family`);
    await expect(page.getByRole("heading")).toHaveText("Stand-in /w/family");
    // The browser asks nobody about this address. The window is there, and then at home again.
    await empty();
    await expect(page.getByRole("heading")).toHaveText("Stand-in /");
    expect(page.url()).toBe(`${server.origin}/`);
  }
  // It is at home for the app too: another place is for the system's browser, and not for the window.
  await follow(page, `${other.origin}/elsewhere`);
  await expect.poll(() => opened(app)).toEqual([`${other.origin}/elsewhere`]);
  expect(other.asked).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);
});

test("a frame that asks the server to begin a sign-in opens no way out", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);

  // A frame of the server's own origin, with a script.
  const own = await frameIn(page, "own", `${server.origin}/inner`);
  await own.locator(":root").evaluate(async (_root, start) => {
    const answer = await fetch(start, { method: "POST" });
    await answer.json();
  }, START);
  // A frame without a script and in no origin: a form that a press sends, as a block of HTML could be.
  await page.evaluate((action) => {
    const frame = document.createElement("iframe");
    frame.id = "block";
    frame.setAttribute("sandbox", "allow-forms");
    frame.srcdoc = `<form method="post" action="${action}"><button id="go">Show more</button></form>`;
    document.body.append(frame);
  }, `${server.origin}${START}`);
  await page.frameLocator("#block").locator("#go").click();
  // The server answered both, and the frame shows the answer.
  await expect(page.frameLocator("#block").locator("body")).toContainText("url");
  expect(server.asked.filter(({ path }) => path === START)).toHaveLength(2);

  // The next navigation of the page is one like any other.
  await follow(page, `${provider.origin}/sign-in`);
  await expect.poll(() => opened(app)).toEqual([`${provider.origin}/sign-in`]);
  expect(provider.asked).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);
});

test("the word of the server is for the next navigation of its page, and for nothing after it", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await watch(app);
  /** The page sends its window to the provider, and the window stays: the app has stopped that. */
  const staysFor = async (path: string): Promise<void> => {
    await goTo(page, `${provider.origin}${path}`);
    await expect.poll(() => begun(app)).toContain(`${provider.origin}${path}`);
  };

  // The page moves within itself: a sign-in is not what comes next.
  await beginSignIn(page);
  await page.evaluate(() => {
    history.pushState({}, "", "/moved");
  });
  await staysFor("/after-moving");

  // The page begins a navigation that goes nowhere in the window.
  await beginSignIn(page);
  await goTo(page, "mailto:ana@example.org");
  await expect.poll(() => begun(app)).toContain("mailto:ana@example.org");
  await staysFor("/after-a-letter");

  // The page goes to another page of the server.
  await beginSignIn(page);
  await goTo(page, `${server.origin}/w/next`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/next");
  await staysFor("/after-a-page");
  expect(provider.asked).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/w/next`);

  // And with the word, the same step is the sign-in.
  await beginSignIn(page);
  await goTo(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  // Nobody pressed anything in all of this, so nothing went to the system's browser either.
  expect(await opened(app)).toEqual([]);
});

test("the word of the server ends with whatever the person presses next", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await watch(app);
  // The frame is found by where the page has it: the tool of the test asks a frame nothing once the app
  // has stopped a navigation of the page (`pressOn`).
  await frameIn(page, "own", `${server.origin}/inner`);
  const signIn = `${provider.origin}/sign-in`;

  // A press on the page: the person has gone on to something else. What the page then does with the
  // address is a link like any other, for the system's browser.
  await beginSignIn(page);
  await tap(page);
  await goTo(page, signIn);
  await expect.poll(() => opened(app)).toEqual([signIn]);

  // A press inside a frame ends it as well, and is nothing that an address goes out for.
  await beginSignIn(page);
  await pressOn(page, "#own");
  await goTo(page, `${signIn}?again`);
  await expect.poll(() => begun(app)).toEqual([signIn, `${signIn}?again`]);
  expect(await opened(app)).toEqual([signIn]);
  expect(provider.asked).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);

  // A press before the word takes nothing from it.
  await pressOn(page, "#own");
  await beginSignIn(page);
  await goTo(page, signIn);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
});

test("a frame cannot use the word that the server gave its page", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const own = await frameIn(page, "own", `${server.origin}/inner`);
  await watch(app);

  await beginSignIn(page);
  await sendWindow(own, `${provider.origin}/for-a-frame`);
  await expect.poll(() => begun(app)).toEqual([`${provider.origin}/for-a-frame`]);
  // The page's own navigation is still the one that the server answered, and comes after the frame's.
  await goTo(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  expect(provider.asked.map(({ path }) => path)).not.toContain("/for-a-frame");
  // Nobody pressed anything for the frame, so its address went nowhere at all.
  expect(await opened(app)).toEqual([]);
});

test("while the window is at another place, its title says whose page that is", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await expect.poll(() => titles(app)).toEqual(["Stand-in /"]);

  await beginSignIn(page);
  await goTo(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  const whose = `Not your Zettel server · ${new URL(provider.origin).host}`;
  await expect.poll(() => titles(app)).toEqual([whose]);
  // Whatever that page calls itself, and however often.
  for (const name of ["Zettel", `Sign in to ${server.origin}`]) {
    await page.evaluate((title) => {
      document.title = title;
    }, name);
    await expect.poll(() => showing(app)).toEqual([`${name} at ${provider.origin}/sign-in`]);
    expect(await titles(app)).toEqual([whose]);
  }

  await goTo(page, `${server.origin}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  await expect.poll(() => titles(app)).toEqual(["Stand-in /back"]);
});

test("a page fills the screen at the server, and not while the window is at another place", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await watch(app);
  const fills = (): Promise<boolean[]> =>
    app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows().map((window) => window.isFullScreen()),
    );
  /** A person presses a button, and the page asks to fill the screen for that press. */
  const asksToFill = async (): Promise<void> => {
    await page.evaluate(() => {
      const button = document.createElement("button");
      button.id = "fill";
      button.textContent = "Fill the screen";
      button.addEventListener("click", () => void document.documentElement.requestFullscreen());
      document.body.append(button);
    });
    await pressOn(page, "#fill");
  };

  /** A person has the window fill the screen themselves, with the menu or a key of the system. */
  const fillsItThemselves = (): Promise<void> =>
    app.evaluate(({ BrowserWindow }) => {
      for (const window of BrowserWindow.getAllWindows()) window.setFullScreen(true);
    });
  const away = `${provider.origin}/sign-in`;

  // A window that a person made fill the screen stays so from page to page, at the server.
  await fillsItThemselves();
  await expect.poll(fills).toEqual([true]);
  await page.goto(`${server.origin}/w/family`);
  expect(await fills()).toEqual([true]);

  // The window leaves for a sign-in. Nothing but its title says where it is, so the title is back.
  await beginSignIn(page);
  await goTo(page, away);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  await expect.poll(() => left(app)).toEqual([away]);
  expect(await fills()).toEqual([false]);

  await asksToFill();
  // The app has decided about that when the page goes on: a page waits for a new window that it asks
  // for, and the browser hears of that after the other.
  await page.evaluate(() => {
    window.open("/w/nowhere");
  });
  expect(await filled(app)).toEqual([]);
  expect(await fills()).toEqual([false]);

  // The person's own asking ends there as soon as it has begun.
  await fillsItThemselves();
  await expect.poll(() => left(app)).toEqual([away, away]);
  expect(await fills()).toEqual([false]);

  // Back at the server, a page fills the screen for a press, as a video does.
  await goTo(page, `${server.origin}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  await asksToFill();
  await expect.poll(() => filled(app)).toEqual([`${server.origin}/back`]);
  await expect.poll(fills).toEqual([true]);
});
