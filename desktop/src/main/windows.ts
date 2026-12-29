/**
 * Every window of the app is made here, and nowhere else, so that the settings which keep a page away
 * from the computer are written once. What a window is for is remembered beside it: whoever gets a message
 * or a navigation from a page asks here what kind of window that is, and for which server.
 */
import { join } from "node:path";

import {
  BrowserWindow,
  type BrowserWindowConstructorOptions,
  type Session,
  type WebContents,
  type WebPreferences,
} from "electron";

import { ARGUMENTS } from "../shared/bridge.ts";

import { Inputs } from "./inputs.ts";
import { titleAt, type Journey } from "./navigation.ts";
import type { Remembered } from "./store.ts";

/** The folder of the built files: this script, the two scripts that run before a page, and the icons. */
const HERE = __dirname;
const PRELOAD = { server: join(HERE, "bridge.cjs"), picker: join(HERE, "picker-preload.cjs") };
export const ICONS = {
  window: join(HERE, "icons", "icon.png"),
  /** A Mac colours the icon in its bar itself, from a picture that is only black: a "template". */
  tray: join(HERE, "icons", process.platform === "darwin" ? "trayTemplate.png" : "tray.png"),
};

/** A window that shows a server: its page may leave for a sign-in and come back. */
export interface ServerWindow {
  readonly kind: "server" | "capture";
  readonly server: Remembered;
  journey: Journey;
  /** What a person has pressed in it: an address goes to the system's browser for that alone. */
  readonly inputs: Inputs;
}

/** What a window is for. */
export type Shown = { readonly kind: "picker" } | ServerWindow;

const shown = new Map<number, Shown>();

/** What the window of these contents is for. `null`: nothing of ours, which may do nothing. */
export function whatIs(contents: WebContents): Shown | null {
  return shown.get(contents.id) ?? null;
}

/**
 * The same for every window: its page runs in the sandbox of the browser, in a world of its own that the
 * preload script does not share, without Node, without `<webview>`, and without anything that loosens the
 * rules of the web.
 */
function sealed(preload: string, more: WebPreferences): WebPreferences {
  return {
    ...more,
    preload,
    contextIsolation: true,
    sandbox: true,
    nodeIntegration: false,
    nodeIntegrationInSubFrames: false,
    nodeIntegrationInWorker: false,
    webviewTag: false,
    webSecurity: true,
    allowRunningInsecureContent: false,
    experimentalFeatures: false,
    navigateOnDragDrop: false,
    // Only where the system checks spelling itself. Elsewhere Chromium would fetch a dictionary from
    // Google, and this app asks nobody but the chosen server.
    spellcheck: process.platform === "darwin",
  };
}

/**
 * While a window is at another place, for a sign-in, its title is the shell's: whose page that is, and
 * never what the page calls itself (`titleAt`). Nothing else in the window says where a person is.
 */
function ownTitle(window: BrowserWindow, what: Shown): string | null {
  if (what.kind === "picker") return null;
  const own = titleAt(what.journey, window.webContents.getURL());
  if (own !== null) window.setTitle(own);
  return own;
}

/**
 * A window that fills the screen shows no title. So one that is at another place does not fill it,
 * whoever asked for that: it stops when it arrives there, and when a person asks for it there.
 */
function keepTitleInSight(window: BrowserWindow, what: Shown): void {
  if (ownTitle(window, what) !== null && window.isFullScreen()) window.setFullScreen(false);
}

/** Says where a window is as soon as it has arrived there, before the page has named itself. */
export function sayWhere(contents: WebContents): void {
  const [window, what] = [BrowserWindow.fromWebContents(contents), whatIs(contents)];
  if (window !== null && what !== null) keepTitleInSight(window, what);
}

function open(options: BrowserWindowConstructorOptions, what: Shown): BrowserWindow {
  const window = new BrowserWindow({
    ...options,
    show: false,
    icon: ICONS.window,
    autoHideMenuBar: true,
  });
  const { id } = window.webContents;
  shown.set(id, what);
  window.webContents.once("destroyed", () => shown.delete(id));
  window.on("page-title-updated", (event) => {
    // The page has named itself, and that name is not taken while the window is away.
    if (ownTitle(window, what) !== null) event.preventDefault();
  });
  window.on("enter-full-screen", () => {
    keepTitleInSight(window, what);
  });
  return window;
}

/** `session` is the one that serves the screen and keeps nothing: `pickerSession`. */
export function openPicker(session: Session): BrowserWindow {
  return open(
    {
      width: 560,
      height: 640,
      minWidth: 420,
      minHeight: 480,
      title: "Zettel",
      webPreferences: sealed(PRELOAD.picker, { session }),
    },
    { kind: "picker" },
  );
}

/** What a window of a server is given: whose it is, and where its cookies and storage are. */
export interface ServerSeat {
  readonly server: Remembered;
  readonly session: Session;
  readonly version: string;
}

function ofServer({ server, session, version }: ServerSeat): WebPreferences {
  return sealed(PRELOAD.server, {
    session,
    additionalArguments: [
      `${ARGUMENTS.server}${server.address.origin}`,
      `${ARGUMENTS.version}${version}`,
    ],
  });
}

export function openServer(seat: ServerSeat): BrowserWindow {
  return open(
    { width: 1280, height: 860, minWidth: 480, minHeight: 360, webPreferences: ofServer(seat) },
    { kind: "server", server: seat.server, journey: "nowhere", inputs: new Inputs() },
  );
}

export function openCapture(seat: ServerSeat): BrowserWindow {
  return open(
    {
      width: 520,
      height: 420,
      minWidth: 360,
      minHeight: 280,
      title: "Quick capture",
      alwaysOnTop: true,
      skipTaskbar: true,
      fullscreenable: false,
      webPreferences: ofServer(seat),
    },
    { kind: "capture", server: seat.server, journey: "nowhere", inputs: new Inputs() },
  );
}
