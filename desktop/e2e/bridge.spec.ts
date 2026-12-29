import { expect, test, type ElectronApplication } from "@playwright/test";

import { CHANNELS, MEMBERS } from "../src/shared/bridge.ts";

import { badges, closed, dataWith, opened, press, shown, windowAt, World } from "./support/app.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

const NOTICE = {
  title: "Ana wrote to you",
  body: "On the page Garden",
  tag: "mention-1",
  path: "/w/family",
};

/** What a page's process could send if the script before the page were not there, or were an enemy's. */
interface Forged {
  readonly channel: string;
  /** The window whose address begins with this. */
  readonly window: string;
  readonly frame: "top" | "inner";
  readonly sent: unknown;
}

/** Hands a message to the main process as Electron would: with the frame it came from. */
async function forge(app: ElectronApplication, forged: Forged): Promise<void> {
  await app.evaluate(({ ipcMain, BrowserWindow }, { channel, window, frame, sent }) => {
    const from = BrowserWindow.getAllWindows().find((candidate) =>
      candidate.webContents.getURL().startsWith(window),
    );
    const top = from?.webContents.mainFrame;
    const senderFrame = frame === "top" ? top : top?.frames[0];
    if (from === undefined || senderFrame === undefined) throw new Error("no such frame");
    ipcMain.emit(channel, { sender: from.webContents, senderFrame }, sent);
  }, forged);
}

test("a page of the chosen server gets the four members, and nothing of the computer", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const version = await app.evaluate(({ app: electron }) => electron.getVersion());

  const seen = await page.evaluate(() => ({
    members: Object.keys(window.zettelDesktop ?? {}).sort(),
    version: window.zettelDesktop?.version,
    node: [typeof require, typeof process, typeof module, typeof Buffer, typeof global].join(),
    electron: Object.keys(window).filter((name) => /electron|ipc/i.test(name)),
  }));
  expect(seen).toEqual({
    members: [...MEMBERS].sort(),
    version,
    node: "undefined,undefined,undefined,undefined,undefined",
    electron: [],
  });
});

test("a frame in the page and a page of another place get no bridge", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.goto(`${server.origin}/framed`);
  await page.evaluate((address) => {
    const frame = document.createElement("iframe");
    frame.id = "foreign";
    frame.src = address;
    document.body.append(frame);
  }, `${other.origin}/`);
  const inner = page.frameLocator("#inner").locator(":root");
  const foreign = page.frameLocator("#foreign").locator(":root");
  await expect(page.frameLocator("#foreign").getByRole("heading")).toHaveText("Stand-in /");
  expect(await inner.evaluate(() => typeof window.zettelDesktop)).toBe("undefined");
  expect(await foreign.evaluate(() => typeof window.zettelDesktop)).toBe("undefined");
  expect(await page.evaluate(() => typeof window.zettelDesktop)).toBe("object");
});

test("a notification is shown, and pressing it opens its path in the window", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.evaluate((notice) => {
    window.zettelDesktop?.notify(notice);
  }, NOTICE);
  await expect.poll(() => shown(app)).toEqual([{ title: NOTICE.title, body: NOTICE.body }]);
  await press(app, 0);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/family");
  expect(page.url()).toBe(`${server.origin}/w/family`);
});

test("the count goes to the icon, and an address to the system's browser", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.evaluate(() => {
    const desktop = window.zettelDesktop;
    desktop?.setUnread(3);
    desktop?.setUnread(0);
    desktop?.openExternal("https://example.org/garden");
    desktop?.openExternal("mailto:ana@example.org");
  });
  await expect.poll(() => badges(app)).toEqual([3, 0]);
  await expect
    .poll(() => opened(app))
    .toEqual(["https://example.org/garden", "mailto:ana@example.org"]);
});

test("what a page hands over is read as an enemy's, by the page's process and again by the main one", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const wrong: readonly unknown[] = [
    { ...NOTICE, path: "https://example.org/" },
    { ...NOTICE, path: "//example.org/w/family" },
    { ...NOTICE, path: "/\\example.org" },
    { ...NOTICE, path: "w/family" },
    { ...NOTICE, title: "x".repeat(121) },
    { ...NOTICE, title: " " },
    { ...NOTICE, body: 7 },
    { title: NOTICE.title, body: NOTICE.body, path: NOTICE.path },
    "a notification",
    null,
  ];
  const counts: readonly unknown[] = [-1, 1.5, "3", 100_000, null];
  const links = [
    "file:///etc/passwd",
    "javascript:alert(1)",
    "smb://example.org/share",
    "https://ana:secret@example.org/",
  ];

  // Through the bridge.
  await page.evaluate(
    ({ notices, numbers, addresses, last }) => {
      const desktop = window.zettelDesktop;
      if (desktop === undefined) throw new Error("no bridge");
      // Whatever a page calls it with: the types of the page are not the shell's to rely on.
      const call = (member: string, value: unknown): void => {
        const found: unknown = Reflect.get(desktop, member);
        if (typeof found === "function") Reflect.apply(found, desktop, [value]);
      };
      for (const notice of notices) call("notify", notice);
      for (const count of numbers) call("setUnread", count);
      for (const address of addresses) call("openExternal", address);
      call("notify", last);
    },
    { notices: wrong, numbers: counts, addresses: links, last: NOTICE },
  );
  await expect.poll(() => shown(app)).toHaveLength(1);

  // Past the bridge, as if the script before the page had checked nothing.
  const top = { window: server.origin, frame: "top" } as const;
  for (const sent of wrong) await forge(app, { ...top, channel: CHANNELS.notify, sent });
  for (const sent of counts) await forge(app, { ...top, channel: CHANNELS.unread, sent });
  for (const sent of links) await forge(app, { ...top, channel: CHANNELS.open, sent });
  await forge(app, { ...top, channel: CHANNELS.notify, sent: { ...NOTICE, tag: "mention-2" } });
  await expect.poll(() => shown(app)).toHaveLength(2);
  expect(await badges(app)).toEqual([]);
  expect(await opened(app)).toEqual([]);
});

test("the main process takes nothing from a frame, nor from a page of another place", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.goto(`${server.origin}/framed`);
  await expect(page.frameLocator("#inner").getByRole("heading")).toHaveText("Inner");

  const everything = async (from: Pick<Forged, "window" | "frame">): Promise<void> => {
    await forge(app, { ...from, channel: CHANNELS.notify, sent: NOTICE });
    await forge(app, { ...from, channel: CHANNELS.unread, sent: 4 });
    await forge(app, { ...from, channel: CHANNELS.open, sent: "https://example.org/" });
  };
  await everything({ window: server.origin, frame: "inner" });

  // The window is at a provider of sign-ins, where the server itself has sent it.
  await page.evaluate(async (address) => {
    await fetch("/api/auth/sso/test/start", { method: "POST" });
    window.location.href = address;
  }, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  expect(await page.evaluate(() => typeof window.zettelDesktop)).toBe("undefined");
  await everything({ window: provider.origin, frame: "top" });

  // And back, where it is the page of the server again.
  await page.evaluate((address) => {
    window.location.href = address;
  }, `${server.origin}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  await everything({ window: server.origin, frame: "top" });
  expect(await shown(app)).toHaveLength(1);
  expect(await badges(app)).toEqual([4]);
  expect(await opened(app)).toEqual(["https://example.org/"]);
});

test("a notification with the same tag takes the place of the one before it", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.evaluate((notice) => {
    window.zettelDesktop?.notify(notice);
    window.zettelDesktop?.notify({ ...notice, tag: "mention-2", body: "On the page Cellar" });
    window.zettelDesktop?.notify({ ...notice, body: "On the page Kitchen" });
  }, NOTICE);
  await expect.poll(() => shown(app)).toHaveLength(3);
  expect(await closed(app)).toEqual([NOTICE.body]);
});
