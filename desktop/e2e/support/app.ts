/**
 * Starts the app for a test, on data of its own, and keeps what would leave the app: an address for the
 * system's browser, a notification, the number on the icon, a question or a message in a window of the
 * system. Nothing of that reaches the desktop the tests run on, and no question waits for a person.
 */
import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { _electron, expect, test, type ElectronApplication, type Page } from "@playwright/test";

import { ServerAddress } from "../../src/main/server.ts";
import { NONE, parse, print, remember, STORE_FILE } from "../../src/main/store.ts";
import type { ZettelDesktop } from "../../src/shared/bridge.ts";
import { PICKER_PAGE } from "../../src/shared/picker.ts";

import { windowsOf } from "./seen.ts";
import { standIn, type Kind, type StandIn, type Untrusted } from "./stand-in.ts";

/**
 * The folder of the package, which Electron is started with. Without the stroke at its end: on Windows the
 * test's tool puts each argument between quotes for a shell, where a backslash before the closing quote
 * takes the quote for itself, and everything after it would be one argument with the folder.
 */
const DESKTOP = resolve(fileURLToPath(new URL("../..", import.meta.url)));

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
  /** The questions that the app asked before it left a page, and what a person answers to the next. */
  readonly asked: string[];
  answer: "leave" | "stay";
  /** What the app said in a window of the system, as its message and what stands under it. */
  readonly told: string[];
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

/**
 * Has the program load this part of Node before the app begins. `evaluate` of the test's tool runs in the
 * middle of whatever the main process does at that moment, and reads `performance` there. If Node was just
 * loading that, for the first page that the app serves, Node keeps the half of it that it had: `performance`
 * is undefined until the program ends, and no page of the app's own can be served any more. Nobody else runs
 * code in the middle of other code, so the app without the tool cannot get there.
 *
 * Its name is without `node:`, because that looks like the scheme of an address: on Windows, Electron ends
 * at once if anything follows an argument with one (`CheckCommandLineArguments` in its source).
 */
const LOADED_FIRST = ["--require", "perf_hooks"];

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

/**
 * Ends an app, whatever its page holds: a test that answered "stay" would keep it open for good. An app
 * that has ended already has nobody to tell, which is the one thing that is let pass here.
 */
async function leaveAndClose(app: ElectronApplication): Promise<void> {
  await app
    .evaluate(() => {
      if (globalThis.zettelKept !== undefined) globalThis.zettelKept.answer = "leave";
    })
    .catch(() => undefined);
  await app.close();
}

/** What a test has started, so that all of it ends with the test. */
export class World {
  readonly #apps: ElectronApplication[] = [];
  readonly #servers: StandIn[] = [];
  /**
   * All that the apps wrote of what went wrong: their own lines, and those of Electron, which is where an
   * error is named that was thrown while Electron served a page of the app's own.
   */
  readonly #said: string[] = [];

  async server(kind: Kind = "zettel", untrusted?: Untrusted): Promise<StandIn> {
    const server = await standIn(kind, untrusted);
    this.#servers.push(server);
    return server;
  }

  /** Starts the app on a folder of data, and keeps what would leave it. */
  async start(data: string, more: readonly string[] = []): Promise<ElectronApplication> {
    // Playwright starts Electron on Linux without Chromium's sandbox unless it is told otherwise, and
    // the app refuses to start like that.
    const args = [...LOADED_FIRST, ...argumentsFor(data, more)];
    const app = await _electron.launch({ args, chromiumSandbox: true });
    this.#apps.push(app);
    app.process().stderr?.on("data", (part: Buffer) => {
      const lines = part
        .toString()
        .split("\n")
        .filter((line) => line.trim() !== "");
      this.#said.push(...lines);
    });
    await app.evaluate(({ app: electron, dialog, shell, Notification }) => {
      const kept: Kept = {
        opened: [],
        shown: [],
        closed: [],
        badges: [],
        asked: [],
        answer: "stay",
        told: [],
      };
      /** A part of what a window of the system was to show. It is given with or without a window in front. */
      const said = (name: string, first: unknown, second?: unknown): string => {
        const options = second ?? first;
        const part: unknown =
          typeof options === "object" && options !== null ? Reflect.get(options, name) : "";
        return typeof part === "string" ? part : "";
      };
      dialog.showMessageBoxSync = (first: unknown, second?: unknown): number => {
        kept.asked.push(said("message", first, second));
        // The place of each answer among the buttons: "Leave", then "Stay".
        return kept.answer === "leave" ? 0 : 1;
      };
      dialog.showMessageBox = (first: unknown, second?: unknown) => {
        kept.told.push(`${said("message", first, second)} ${said("detail", first, second)}`);
        return Promise.resolve({ response: 0, checkboxChecked: false });
      };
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
    const { status, expectedStatus } = test.info();
    if (status !== expectedStatus) {
      // Beside the failure, where whoever reads the run finds it.
      const has = await Promise.all(this.#apps.map((app) => windowsOf(app).catch(() => [])));
      process.stdout.write(`the windows at the end: ${JSON.stringify(has)}\n`);
      if (this.#said.length > 0)
        process.stdout.write(`what the app wrote:\n${this.#said.join("\n")}\n`);
    }
    await Promise.all(this.#apps.map((app) => leaveAndClose(app)));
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

/** The questions that the app has asked before it left a page with something unsaved. */
export function asked(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelKept?.asked ?? []);
}

/** What a person answers the next time the app asks whether to leave such a page. */
export async function answerWith(
  app: ElectronApplication,
  answer: "leave" | "stay",
): Promise<void> {
  await app.evaluate((_electron, given) => {
    if (globalThis.zettelKept !== undefined) globalThis.zettelKept.answer = given;
  }, answer);
}

/** What the app has said in a window of the system. */
export function told(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(() => globalThis.zettelKept?.told ?? []);
}

/** Whether each window of the app is on the screen. */
export function visible(app: ElectronApplication): Promise<boolean[]> {
  return app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map((window) => window.isVisible()),
  );
}

/** Closes every window as a person does, with the button of the window. */
export async function closeWindows(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) window.close();
  });
}

/** The places that have a cookie in the app, over all of its windows. */
export function cookiesOf(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(async ({ BrowserWindow }) => {
    const places = BrowserWindow.getAllWindows().map(({ webContents }) => webContents.session);
    const found = await Promise.all(places.map((place) => place.cookies.get({})));
    return [...new Set(found.flat().map(({ domain }) => domain ?? ""))].sort();
  });
}

export function badges(app: ElectronApplication): Promise<number[]> {
  return app.evaluate(() => globalThis.zettelKept?.badges ?? []);
}

/**
 * The addresses of the windows that are open, as the test tool knows them. It hears of a window that is gone
 * a moment after the app itself, so whoever expects one fewer waits for that (`expect.poll`).
 */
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

/** Whether a window is still loading its page, as the main process sees it. */
export function loading(app: ElectronApplication): Promise<boolean[]> {
  return app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map(({ webContents }) => webContents.isLoading()),
  );
}

/** The window whose address begins with this, once there is one. */
export async function windowAt(app: ElectronApplication, begins: string): Promise<Page> {
  const find = (): Page | undefined =>
    app.windows().find((window) => window.url().startsWith(begins));
  try {
    await expect.poll(() => find()?.url() ?? addresses(app).join(" ")).toContain(begins);
  } catch (error) {
    // What the app itself has, beside what the tool of the test has seen of it.
    const has = await windowsOf(app).catch(() => ["nothing that answers"]);
    const seen = addresses(app).join(" and ") || "no window";
    throw new Error(
      `no window at ${begins}. The tool of the test sees ${seen}. The app has ${has.join(" and ") || "no window"}`,
      { cause: error },
    );
  }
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

/**
 * Presses what a selector finds on the page as a person does, with the mouse where it is on the screen:
 * the app counts what a person presses. The tool's own click, and whatever else it does with a locator,
 * waits for the end of a navigation that was begun, and it never hears of the end of one that the app has
 * stopped. So the page itself says where the thing is.
 */
export async function pressOn(page: Page, selector: string): Promise<void> {
  const at = await placeOf(page, selector);
  await page.mouse.click(at.x, at.y);
}

/** Where the middle of something on the page is in the window, once it is in sight. */
export async function placeOf(page: Page, selector: string): Promise<{ x: number; y: number }> {
  const at = await page.evaluate((wanted) => {
    const found = document.querySelector(wanted);
    if (found === null) return null;
    found.scrollIntoView({ block: "center" });
    const { x, y, width, height } = found.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  }, selector);
  if (at === null) throw new Error(`nothing on the page is "${selector}"`);
  return at;
}

/** Puts a link on the page and presses it: an address goes to the system's browser for a press alone. */
export async function follow(page: Page, address: string, target = ""): Promise<void> {
  await pressOn(page, await linkOn(page, address, target));
}

/** Puts a link on the page, and says how to find it there. */
export async function linkOn(page: Page, address: string, target = ""): Promise<string> {
  const id = await page.evaluate(
    ([href, where]) => {
      const link = document.createElement("a");
      link.id = `link-${String(document.links.length)}`;
      link.href = href ?? "";
      link.target = where ?? "";
      link.textContent = "a link";
      document.body.append(link);
      return link.id;
    },
    [address, target],
  );
  return `#${id}`;
}
