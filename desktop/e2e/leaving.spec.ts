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
import { beginSignIn, goTo, tap } from "./support/person.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("another place opens in the system's browser, and the window stays", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);

  const went: string[] = [];
  /** A person presses something, and one address goes: the next is pressed when this one has gone. */
  const goes = async (address: string, pressed: () => Promise<void>): Promise<void> => {
    await pressed();
    went.push(address);
    await expect.poll(() => opened(app)).toEqual(went);
  };
  await goes(`${other.origin}/elsewhere`, () => follow(page, `${other.origin}/elsewhere`));
  await goes("https://example.org/garden", () =>
    follow(page, "https://example.org/garden", "_blank"),
  );
  await goes("mailto:ana@example.org", () => follow(page, "mailto:ana@example.org"));
  // Something that is no link was pressed, and the page hands the address over for it.
  await goes("https://example.org/handed-over", async () => {
    await tap(page);
    await page.evaluate(() => {
      window.zettelDesktop?.openExternal("https://example.org/handed-over");
    });
  });
  // The server itself sends the window to another place.
  await goes("http://127.0.0.1:1/", () => follow(page, "/away"));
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

test("a new window at a page of the server is for nobody, and the server is not asked", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await tap(page);
  // The app has answered each of these when the page goes on: a page waits for its new window.
  await page.evaluate(() => {
    window.open("/w/family?tab=notes", "_blank");
    window.open("/w/family");
  });
  await follow(page, "/w/family?tab=notes", "_blank");
  // What a person pressed for these is still there for an address that the page hands over.
  await page.evaluate(() => {
    window.zettelDesktop?.openExternal("https://example.org/after");
  });
  await expect.poll(() => opened(app)).toEqual(["https://example.org/after"]);
  expect(server.asked.filter(({ path }) => path.startsWith("/w/"))).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);
  expect(app.windows()).toHaveLength(1);
});

test("the window leaves for a sign-in only when the server has begun one", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);

  // Without the server's word it is a link like any other.
  await follow(page, `${provider.origin}/sign-in`);
  await expect.poll(() => opened(app)).toEqual([`${provider.origin}/sign-in`]);
  expect(provider.asked).toEqual([]);

  await beginSignIn(page);
  await goTo(page, `${provider.origin}/sign-in`);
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

  await beginSignIn(page);
  await goTo(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  await follow(page, `${home}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  expect(await cookiesOf(app)).toEqual(["127.0.0.1", NAME]);

  // Something else that the server answers changes nothing, and neither does a page at the same path.
  await beginSignIn(page);
  await page.evaluate(() => fetch("/api/auth/logout").then(() => null));
  expect(await cookiesOf(app)).toEqual(["127.0.0.1", NAME]);

  await page.evaluate(() => fetch("/api/auth/logout", { method: "POST" }).then(() => null));
  await expect.poll(() => cookiesOf(app)).toEqual([]);
  // The provider is asked as by somebody it has never seen.
  await beginSignIn(page);
  await goTo(page, `${provider.origin}/again`);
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
