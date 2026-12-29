/**
 * The one way out of the server: the window is at another place only through a navigation that its own
 * page began after the server told that page where a sign-in begins.
 */
import { expect, test } from "@playwright/test";

import { dataWith, follow, opened, showing, windowAt, World } from "./support/app.ts";
import { beginSignIn, frameIn, goTo, START, titles } from "./support/person.ts";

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
  const went: string[] = [];
  /** A pressed link to the provider goes to the system's browser, and the window stays. */
  const staysFor = async (path: string): Promise<void> => {
    await follow(page, `${provider.origin}${path}`);
    went.push(`${provider.origin}${path}`);
    await expect.poll(() => opened(app)).toEqual(went);
  };

  // The page moves within itself: a sign-in is not what comes next.
  await beginSignIn(page);
  await page.evaluate(() => {
    history.pushState({}, "", "/moved");
  });
  await staysFor("/after-moving");

  // The page begins a navigation that goes nowhere in the window.
  await beginSignIn(page);
  await follow(page, "mailto:ana@example.org");
  went.push("mailto:ana@example.org");
  await expect.poll(() => opened(app)).toEqual(went);
  await staysFor("/after-a-letter");

  // The page goes to another page of the server.
  await beginSignIn(page);
  await follow(page, `${server.origin}/w/next`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/next");
  await staysFor("/after-a-page");
  expect(provider.asked).toEqual([]);

  // And with the word, the same link is the sign-in.
  await beginSignIn(page);
  await follow(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  expect(await opened(app)).toEqual(went);
});

test("a frame cannot use the word that the server gave its page", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const own = await frameIn(page, "own", `${server.origin}/inner`);

  await beginSignIn(page);
  await own.locator(":root").evaluate((_root, address) => {
    if (window.top !== null) window.top.location.href = address;
  }, `${provider.origin}/for-a-frame`);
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
  const whose = `${new URL(provider.origin).host} · not your Zettel server`;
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
