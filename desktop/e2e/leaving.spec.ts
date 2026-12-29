import { expect, test } from "@playwright/test";

import { PICKER_PAGE } from "../src/shared/picker.ts";

import {
  cookiesOf,
  dataWith,
  follow,
  NAME,
  NAMED,
  opened,
  showing,
  windowAt,
  World,
} from "./support/app.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("another place opens in the system's browser, and the window stays", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);

  await follow(page, `${other.origin}/elsewhere`);
  await expect.poll(() => opened(app)).toEqual([`${other.origin}/elsewhere`]);
  await follow(page, "https://example.org/garden", "_blank");
  await follow(page, "mailto:ana@example.org");
  await page.evaluate(() => {
    window.open("https://example.org/window");
  });
  // The server itself sends the window to another place.
  await follow(page, "/away");
  await expect
    .poll(() => opened(app))
    .toEqual([
      `${other.origin}/elsewhere`,
      "https://example.org/garden",
      "mailto:ana@example.org",
      "https://example.org/window",
      "http://127.0.0.1:1/",
    ]);
  expect(other.asked).toEqual([]);
  expect(app.windows()).toHaveLength(1);
  expect(page.url()).toBe(`${server.origin}/`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /");
});

test("a link to a file, or to anything that is no address of the web, does nothing", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  for (const address of [
    "file:///etc/passwd",
    "smb://example.org/share",
    "zettel-desktop://open",
    // The app's own screen is no page that a server can send the window to.
    PICKER_PAGE,
    "https://ana:secret@example.org/",
  ]) {
    await follow(page, address);
    await follow(page, address, "_blank");
    await page.evaluate((target) => {
      window.open(target);
    }, address);
  }
  // The app is still there, and still does what it is for.
  await follow(page, "https://example.org/after");
  await expect.poll(() => opened(app)).toEqual(["https://example.org/after"]);
  await expect.poll(() => showing(app)).toEqual([`Stand-in / at ${server.origin}/`]);
});

test("a page of the server that asks for a new window gets the main one", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  // A moment later, so that the page has answered the test before the app takes it elsewhere.
  await page.evaluate(() => {
    setTimeout(() => window.open("/w/family?tab=notes", "_blank"), 0);
  });
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/family");
  expect(page.url()).toBe(`${server.origin}/w/family?tab=notes`);
  expect(app.windows()).toHaveLength(1);
  expect(await opened(app)).toEqual([]);
});

test("the window leaves for a sign-in only when the server has begun one", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);

  // Without the server's word it is a link like any other.
  await follow(page, `${provider.origin}/sign-in`);
  await expect.poll(() => opened(app)).toEqual([`${provider.origin}/sign-in`]);
  expect(provider.asked).toEqual([]);

  await page.evaluate(async (address) => {
    await fetch("/api/auth/sso/test/start", { method: "POST" });
    window.location.href = address;
  }, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  // From there on to a place of plain http on another machine: not in the window.
  await follow(page, `${provider.named(NAME)}/plain`);
  await expect
    .poll(() => opened(app))
    .toEqual([`${provider.origin}/sign-in`, `${provider.named(NAME)}/plain`]);

  await follow(page, `${server.origin}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  // Once back, the way out is closed again.
  await follow(page, `${provider.origin}/again`);
  await expect.poll(() => opened(app)).toHaveLength(3);
  expect(page.url()).toBe(`${server.origin}/back`);
});

test("signing out of the server ends what a provider remembers in the app", async () => {
  // The server under a name, so that its cookies are not those of the provider on the same machine.
  const [server, provider] = [await world.server(), await world.server()];
  const home = server.named(NAME);
  const app = await world.start(await dataWith([home]), [NAMED]);
  const page = await windowAt(app, home);

  await page.evaluate(async (address) => {
    await fetch("/api/auth/sso/test/start", { method: "POST" });
    window.location.href = address;
  }, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  await follow(page, `${home}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  expect(await cookiesOf(app)).toEqual(["127.0.0.1", NAME]);

  // Something else that the server answers changes nothing, and neither does a page at the same path.
  await page.evaluate(() => fetch("/api/auth/sso/test/start", { method: "POST" }).then(() => null));
  await page.evaluate(() => fetch("/api/auth/logout").then(() => null));
  expect(await cookiesOf(app)).toEqual(["127.0.0.1", NAME]);

  await page.evaluate(() => fetch("/api/auth/logout", { method: "POST" }).then(() => null));
  await expect.poll(() => cookiesOf(app)).toEqual([]);
  // The provider is asked as by somebody it has never seen.
  await page.evaluate(async (address) => {
    await fetch("/api/auth/sso/test/start", { method: "POST" });
    window.location.href = address;
  }, `${provider.origin}/again`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /again");
  const pages = provider.asked.filter(({ path }) => path === "/sign-in" || path === "/again");
  expect(pages.map(({ path, cookie }) => [path, cookie])).toEqual([
    ["/sign-in", null],
    ["/again", null],
  ]);
});

test("a page is refused what it asks the browser for", async () => {
  const server = await world.server();
  // With devices that Chromium makes up, so that a refusal is the app's and not a missing camera's.
  const app = await world.start(await dataWith([server.origin]), [
    "--use-fake-device-for-media-stream",
  ]);
  const page = await windowAt(app, server.origin);
  const answers = await page.evaluate(async () => {
    const state = async (name: PermissionName): Promise<string> =>
      (await navigator.permissions.query({ name })).state;
    /** How a request ended: with what was asked for, or with the name of why not. */
    const refused = (asked: Promise<unknown>): Promise<string> =>
      asked.then(
        () => "given",
        (error: unknown) => (error instanceof DOMException ? error.name : "refused"),
      );
    return {
      notifications: await Notification.requestPermission(),
      geolocation: await state("geolocation"),
      camera: await refused(navigator.mediaDevices.getUserMedia({ video: true })),
      microphone: await refused(navigator.mediaDevices.getUserMedia({ audio: true })),
      screen: await refused(navigator.mediaDevices.getDisplayMedia()),
    };
  });
  expect(answers).toEqual({
    notifications: "denied",
    geolocation: "denied",
    // Not allowed, which is another answer than a camera that is not there.
    camera: "NotAllowedError",
    microphone: "NotAllowedError",
    screen: "NotAllowedError",
  });
});
