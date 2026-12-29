/**
 * Starts the app for a test, on data of its own, and keeps what would leave the app: an address for the
 * system's browser, a notification, the number on the icon. Nothing of that reaches the desktop the tests
 * run on.
 */
import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { _electron, expect, type ElectronApplication, type Page } from "@playwright/test";

import { ServerAddress } from "../../src/main/server.ts";
import { NONE, parse, print, remember, STORE_FILE } from "../../src/main/store.ts";
import type { ZettelDesktop } from "../../src/shared/bridge.ts";
import { PICKER_PAGE } from "../../src/shared/picker.ts";

import { standIn, type Kind, type StandIn, type Untrusted } from "./stand-in.ts";

/** The folder of the package, which Electron is started with. */
const DESKTOP = fileURLToPath(new URL("../..", import.meta.url));

/** A name that is no machine. The app is told to find the stand-in there (`NAMED`). */
export const NAME = "notes.test";
/** Has Chromium look the name up at this machine, so that there is a server of plain `http` elsewhere. */
export const NAMED = `--host-resolver-rules=MAP ${NAME} 127.0.0.1`;

/** What the main process kept instead of handing it to the desktop. */
interface Kept {
  readonly opened: string[];
  readonly shown: Electron.Notification[];
  /** The texts of the notifications that the app took away again. */
  readonly closed: string[];
  readonly badges: number[];
}

declare global {
  var zettelKept: Kept | undefined;
  interface Window {
    readonly zettelDesktop?: ZettelDesktop;
  }
}

function electronProgram(): string {
  const program: unknown = createRequire(import.meta.url)("electron");
  if (typeof program !== "string") throw new Error("Electron is not installed as a program");
  return program;
}

/** A folder for the data of an app that remembers these servers, the last of them as the chosen one. */
export async function dataWith(origins: readonly string[]): Promise<string> {
  const data = await mkdtemp(join(tmpdir(), "zettel-desktop-"));
  let servers = NONE;
  for (const origin of origins) {
    const address = ServerAddress.remembered(origin);
    if (address === null) throw new Error(`${origin} is no address of a server`);
    [servers] = remember(servers, address);
  }
  await writeFile(join(data, STORE_FILE), print(servers));
  return data;
}

/** The addresses that the app has written down in a folder. */
export async function remembered(data: string): Promise<string[]> {
  const servers = parse(await readFile(join(data, STORE_FILE), "utf8"));
  return servers.list.map(({ address }) => address.origin);
}

const argumentsFor = (data: string, more: readonly string[]): string[] => [
  DESKTOP,
  `--user-data-dir=${data}`,
  ...more,
];

/** How a start of the program ended that is not driven: its code and what it wrote. */
export interface Ended {
  readonly code: number | null;
  readonly out: string;
  readonly err: string;
}

/** Starts the program and waits for its end: a second start, or one that the program refuses. */
export function run(data: string, more: readonly string[]): Promise<Ended> {
  return new Promise((resolve, reject) => {
    const child = spawn(electronProgram(), argumentsFor(data, more));
    const [out, err]: [Buffer[], Buffer[]] = [[], []];
    child.stdout.on("data", (part: Buffer) => out.push(part));
    child.stderr.on("data", (part: Buffer) => err.push(part));
    child.on("error", reject);
    child.on("close", (code) => {
      resolve({ code, out: Buffer.concat(out).toString(), err: Buffer.concat(err).toString() });
    });
  });
}

/** What a test has started, so that all of it ends with the test. */
export class World {
  readonly #apps: ElectronApplication[] = [];
  readonly #servers: StandIn[] = [];

  async server(kind: Kind = "zettel", untrusted?: Untrusted): Promise<StandIn> {
    const server = await standIn(kind, untrusted);
    this.#servers.push(server);
    return server;
  }

  /** Starts the app on a folder of data, and keeps what would leave it. */
  async start(data: string, more: readonly string[] = []): Promise<ElectronApplication> {
    // Playwright starts Electron on Linux without Chromium's sandbox unless it is told otherwise, and
    // the app refuses to start like that.
    const app = await _electron.launch({ args: argumentsFor(data, more), chromiumSandbox: true });
    this.#apps.push(app);
    await app.evaluate(({ app: electron, shell, Notification }) => {
      const kept: Kept = { opened: [], shown: [], closed: [], badges: [] };
      shell.openExternal = (address) => {
        kept.opened.push(address);
        return Promise.resolve();
      };
      Notification.prototype.show = function show() {
        kept.shown.push(this);
      };
      Notification.prototype.close = function close() {
        kept.closed.push(this.body);
      };
      electron.setBadgeCount = (count) => {
        kept.badges.push(count ?? 0);
        return true;
      };
      globalThis.zettelKept = kept;
    });
    return app;
  }

  async end(): Promise<void> {
    await Promise.all(this.#apps.map((app) => app.close()));
    await Promise.all(this.#servers.map((server) => server.close()));
  }
}

/** The addresses that the app has handed to the system's browser. */
export function opened(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelKept?.opened ?? []);
}

/** The notifications that the app has shown, as their title and text. */
export function shown(app: ElectronApplication): Promise<{ title: string; body: string }[]> {
  return app.evaluate(() =>
    (globalThis.zettelKept?.shown ?? []).map(({ title, body }) => ({ title, body })),
  );
}

/** The texts of the notifications that the app took away again. */
export function closed(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelKept?.closed ?? []);
}

/** Presses a notification, as a person would. */
export async function press(app: ElectronApplication, at: number): Promise<void> {
  await app.evaluate((_electron, index) => {
    globalThis.zettelKept?.shown[index]?.emit("click");
  }, at);
}

export function badges(app: ElectronApplication): Promise<number[]> {
  return app.evaluate(() => globalThis.zettelKept?.badges ?? []);
}

/** The addresses of the windows that are open. */
export function addresses(app: ElectronApplication): string[] {
  return app.windows().map((window) => window.url());
}

/** What each window shows, as the main process sees it: its address and its title. */
export function showing(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map(
      ({ webContents }) => `${webContents.getTitle()} at ${webContents.getURL()}`,
    ),
  );
}

/** The window whose address begins with this, once there is one. */
export async function windowAt(app: ElectronApplication, begins: string): Promise<Page> {
  const find = (): Page | undefined =>
    app.windows().find((window) => window.url().startsWith(begins));
  await expect.poll(() => find()?.url() ?? addresses(app).join(" ")).toContain(begins);
  const window = find();
  if (window === undefined) throw new Error(`no window at ${begins}`);
  await window.waitForLoadState();
  return window;
}

/** The screen that chooses a server. */
export function picker(app: ElectronApplication): Promise<Page> {
  return windowAt(app, PICKER_PAGE);
}

/** Chooses an item of the app's menu by what it says. */
export async function choose(app: ElectronApplication, label: string): Promise<void> {
  const found = await app.evaluate(({ Menu }, wanted) => {
    const items = Menu.getApplicationMenu()?.items.flatMap((menu) => menu.submenu?.items ?? []);
    const item = items?.find((candidate) => candidate.label === wanted);
    item?.click();
    return item !== undefined;
  }, label);
  if (!found) throw new Error(`the menu has no "${label}"`);
}

/** Puts a link on the page and presses it. */
export async function follow(page: Page, address: string, target = ""): Promise<void> {
  await page.evaluate(
    ([href, where]) => {
      const link = document.createElement("a");
      link.href = href ?? "";
      link.target = where ?? "";
      link.textContent = "a link";
      document.body.append(link);
      link.click();
    },
    [address, target],
  );
}
