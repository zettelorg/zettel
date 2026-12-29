import { expect, test, type ElectronApplication } from "@playwright/test";

import { CHANNELS, MEMBERS } from "../src/shared/bridge.ts";

import { badges, closed, dataWith, opened, press, shown, windowAt, World } from "./support/app.ts";
import { beginSignIn, frameIn, goTo, tap } from "./support/person.ts";
import { SEALED } from "./support/stand-in.ts";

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
  await frameIn(page, "foreign", `${other.origin}/`);
  // Frames of every kind that a page can make, each with a heading so that it is there before it is asked.
  await page.evaluate(() => {
    const add = (id: string, set: (frame: HTMLIFrameElement) => void): void => {
      const frame = document.createElement("iframe");
      frame.id = id;
      set(frame);
      document.body.append(frame);
    };
    const text = "<h1>Made by the page</h1>";
    add("written", (frame) => {
      frame.srcdoc = text;
    });
    add("blob", (frame) => {
      frame.src = URL.createObjectURL(new Blob([text], { type: "text/html" }));
    });
    add("data", (frame) => {
      frame.src = `data:text/html,${text}`;
    });
    add("sandboxed", (frame) => {
      frame.setAttribute("sandbox", "allow-scripts allow-same-origin");
      frame.src = "/inner";
    });
  });
  for (const id of ["inner", "foreign", "written", "blob", "data", "sandboxed"]) {
    const frame = page.frameLocator(`#${id}`);
    await expect(frame.getByRole("heading"), id).toBeVisible();
    expect(await frame.locator(":root").evaluate(() => typeof window.zettelDesktop), id).toBe(
      "undefined",
    );
  }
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
  // The page went there itself, as for a link on it, and the server is told so: the app loads no address
  // that a page gave it, which the server would take for one that the person typed.
  const asked = server.asked.find(({ path }) => path === "/w/family");
  expect(asked?.site).toBe("same-origin");
  expect(asked?.cookie).toContain("strict=yes");
});

test("what a page writes in a notification is shown as text, and is markup to no desktop", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  const body = 'Ana <a href="file:///etc/passwd">wrote</a> & <img src="smb://example.org/x.png">';
  await page.evaluate(
    (notice) => {
      window.zettelDesktop?.notify(notice);
    },
    { ...NOTICE, body },
  );
  // The desktops of Linux read these words as markup, so each sign of it is handed over spelled out.
  // The others show what they are given, sign for sign.
  const spelled =
    'Ana &lt;a href="file:///etc/passwd"&gt;wrote&lt;/a&gt; &amp; &lt;img src="smb://example.org/x.png"&gt;';
  const handed = process.platform === "linux" ? spelled : body;
  await expect.poll(() => shown(app)).toEqual([{ title: NOTICE.title, body: handed }]);
});

test("the count goes to the icon, and an address to the system's browser", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.evaluate(() => {
    const desktop = window.zettelDesktop;
    desktop?.setUnread(3);
    desktop?.setUnread(0);
  });
  await expect.poll(() => badges(app)).toEqual([3, 0]);
  // An address goes for what a person pressed, one for each press.
  for (const [at, address] of ["https://example.org/garden", "mailto:ana@example.org"].entries()) {
    await tap(page);
    await page.evaluate((link) => window.zettelDesktop?.openExternal(link), address);
    await expect.poll(() => opened(app)).toHaveLength(at + 1);
  }
  expect(await opened(app)).toEqual(["https://example.org/garden", "mailto:ana@example.org"]);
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

  // Somebody has pressed something, so an address that got through would go to the system's browser.
  await tap(page);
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
  // And that press is still there for an address that may go.
  await forge(app, { ...top, channel: CHANNELS.open, sent: "https://example.org/after" });
  expect(await opened(app)).toEqual(["https://example.org/after"]);
});

test("the main process takes nothing from a frame, nor from a page of another place", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.goto(`${server.origin}/framed`);
  await expect(page.frameLocator("#inner").getByRole("heading")).toHaveText("Inner");

  // Each sender with a count, a tag and an address of its own, so that what arrives says who was let in.
  // Somebody has pressed something on the page that is there, so an address that anybody may send would
  // go: a press is for its own page, and each page here gets one.
  const everything = async (from: Pick<Forged, "window" | "frame">, own: number): Promise<void> => {
    await tap(page);
    const sent = { ...NOTICE, tag: `mention-${String(own)}`, body: `from sender ${String(own)}` };
    await forge(app, { ...from, channel: CHANNELS.notify, sent });
    await forge(app, { ...from, channel: CHANNELS.unread, sent: own });
    await forge(app, {
      ...from,
      channel: CHANNELS.open,
      sent: `https://example.org/${String(own)}`,
    });
  };
  await everything({ window: server.origin, frame: "inner" }, 4);

  // The window is at a provider of sign-ins, where the server itself has sent it.
  await beginSignIn(page);
  await goTo(page, `${provider.origin}/sign-in`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /sign-in");
  expect(await page.evaluate(() => typeof window.zettelDesktop)).toBe("undefined");
  await everything({ window: provider.origin, frame: "top" }, 5);

  // At an address of the server, in an origin that is not the server's: no page of the server either.
  await page.goto(`${server.origin}${SEALED}`);
  await expect(page.getByRole("heading")).toHaveText("Sealed");
  expect(await page.evaluate(() => [window.origin, typeof window.zettelDesktop])).toEqual([
    "null",
    "undefined",
  ]);
  await everything({ window: `${server.origin}${SEALED}`, frame: "top" }, 6);

  // And back, where it is the page of the server again.
  await page.goto(`${server.origin}/back`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /back");
  await everything({ window: server.origin, frame: "top" }, 7);
  expect(await shown(app)).toEqual([{ title: NOTICE.title, body: "from sender 7" }]);
  expect(await badges(app)).toEqual([7]);
  expect(await opened(app)).toEqual(["https://example.org/7"]);
});

test("a press is the page's word about something that the app saw, and nobody else's", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await page.goto(`${server.origin}/framed`);
  const inner = page.frameLocator("#inner");
  await expect(inner.getByRole("heading")).toHaveText("Inner");
  const [top, frame] = [
    { window: server.origin, frame: "top" },
    { window: server.origin, frame: "inner" },
  ] as const;
  const address = "https://example.org/for-a-press";
  /** A process says that a person pressed something, and the page's process asks for an address. */
  const saysAndAsks = async (who: Pick<Forged, "window" | "frame">): Promise<string[]> => {
    await forge(app, { ...who, channel: CHANNELS.pressed, sent: null });
    await forge(app, { ...top, channel: CHANNELS.open, sent: address });
    return opened(app);
  };

  // Nobody pressed anything: the word of a page's process alone is no press.
  expect(await saysAndAsks(top)).toEqual([]);
  // Somebody pressed something inside the frame, of which the page's own script says nothing, and the
  // word of the frame's process is not taken for it.
  await tap(page, inner);
  expect(await saysAndAsks(frame)).toEqual([]);
  // The most that a page's process gets by a lie: one address for a press that was in its window.
  expect(await saysAndAsks(top)).toEqual([address]);
  expect(await saysAndAsks(top)).toEqual([address]);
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
