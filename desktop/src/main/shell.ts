/**
 * The app while it runs: which servers it remembers, which window shows what, and what each thing that a
 * person or a page asks for leads to.
 *
 * There is one main window. It shows the chosen server, or the screen that chooses one, never both. Closing
 * it hides it, because the app stays in the tray for quick capture: "Quit" ends it. A page that closes its
 * own window (`window.close()`, as quick capture does when it is done) is not asked: that window is gone,
 * and the app makes a new one the next time it is shown.
 */
import { join } from "node:path";

import { app, type BrowserWindow } from "electron";

import type { Notice, ServerPath } from "../shared/bridge.ts";
import { ExternalLink } from "../shared/links.ts";
import { PICKER_PAGE, type ShortcutState } from "../shared/picker.ts";

import type { Start } from "./cli.ts";
import type { ForPages } from "./ipc.ts";
import { setAppMenu, setTray, type Asks, type Facts } from "./menus.ts";
import { dropNotices, showNotice, showUnread } from "./notices.ts";
import { openOutside } from "./outside.ts";
import { problemOf, STOPPED, stoppedWorking } from "./problems.ts";
import { complain, safely } from "./safely.ts";
import { pickerSession, sessionOf } from "./sessions.ts";
import { keysShown } from "./keys.ts";
import { takeShortcut } from "./shortcut.ts";
import { chosen, load, save, STORE_FILE, type Remembered, type Servers } from "./store.ts";
import { openCapture, openPicker, openServer, type ServerSeat } from "./windows.ts";

/** Where the newest version is. The app only shows the way there: it fetches nothing itself. */
export const RELEASES = "https://github.com/zettelorg/zettel/releases/latest";
/** The page of a server that quick capture shows. */
const CAPTURE = "/capture";

/** What the main window shows. */
type Main =
  | { readonly kind: "picker"; readonly window: BrowserWindow }
  | { readonly kind: "server"; readonly window: BrowserWindow; readonly server: Remembered };

function bringUp(window: BrowserWindow): void {
  if (window.isMinimized()) window.restore();
  window.show();
  window.focus();
}

function go(window: BrowserWindow, address: string): void {
  // A load that fails is told by `did-fail-load`, which is where it is answered.
  window.loadURL(address).catch((error: unknown) => {
    complain("a page was not loaded", error);
  });
}

export class Shell implements ForPages, Asks {
  readonly #file = join(app.getPath("userData"), STORE_FILE);
  #servers: Servers = load(this.#file);
  #main: Main | null = null;
  #capture: BrowserWindow | null = null;
  #problem: string | null = null;
  #shortcut: ShortcutState = "taken";
  #unread = 0;
  #quitting = false;

  get servers(): Servers {
    return this.#servers;
  }

  get problem(): string | null {
    return this.#problem;
  }

  get shortcut(): ShortcutState {
    return this.#shortcut;
  }

  /** Writes the list down first, and only then goes by it. */
  keep(servers: Servers): void {
    save(this.#file, servers);
    this.#servers = servers;
    this.#refresh();
  }

  begin(first: Start): void {
    this.#shortcut = takeShortcut(
      { platform: process.platform, env: process.env },
      safely("the shortcut", this.capture),
    );
    this.#refresh();
    this.show();
    if (first === "capture") this.capture();
  }

  /** The app is ending, so a window that is closed is closed. */
  ending(): void {
    this.#quitting = true;
  }

  readonly show = (): void => {
    if (this.#main !== null) {
      bringUp(this.#main.window);
      return;
    }
    const server = chosen(this.#servers);
    if (server === null) this.#showPicker();
    else this.showServer(server);
  };

  readonly capture = (): void => {
    const server = chosen(this.#servers);
    if (server === null) {
      this.#showPicker();
    } else if (this.#capture === null) {
      this.#openCapture(server);
    } else {
      bringUp(this.#capture);
    }
  };

  readonly chooseServer = (): void => {
    this.#problem = null;
    this.#showPicker();
  };

  readonly showReleases = (): void => {
    const link = ExternalLink.read(RELEASES);
    if (link !== null) openOutside(link);
  };

  readonly quit = (): void => {
    this.#quitting = true;
    app.quit();
  };

  /** Shows a page of a server in its main window, if that is still the window of this server. */
  readonly openAt = (server: Remembered, at: ServerPath): void => {
    if (this.#main?.kind !== "server" || !this.#main.server.id.is(server.id)) return;
    const { window } = this.#main;
    bringUp(window);
    if (window.webContents.getURL() !== at.href) go(window, at.href);
  };

  notify(from: { readonly server: Remembered }, notice: Notice): void {
    showNotice(from.server, notice, (at) => {
      this.openAt(from.server, at);
    });
  }

  setUnread(_from: { readonly server: Remembered }, count: number): void {
    if (count === this.#unread) return;
    this.#unread = count;
    showUnread(count);
    this.#refresh();
  }

  showServer(server: Remembered): void {
    this.#problem = null;
    const window = openServer(this.#seat(server));
    this.#setMain({ kind: "server", window, server });
    this.#watch(window, server, () => {
      this.#showPicker();
    });
    window.show();
    go(window, `${server.address.origin}/`);
  }

  #seat(server: Remembered): ServerSeat {
    return { server, session: sessionOf(server), version: app.getVersion() };
  }

  /** A page that cannot be shown leaves no empty window behind: the screen that chooses a server says why. */
  #watch(window: BrowserWindow, server: Remembered, after: () => void): void {
    const { origin } = server.address;
    window.webContents.on(
      "did-fail-load",
      safely("a failed load", (_event, code, said, _address, topFrame) => {
        if (!topFrame || code === STOPPED) return;
        this.#problem = problemOf(code, said, origin);
        after();
      }),
    );
    window.webContents.on(
      "render-process-gone",
      safely("a page that ended", (_event, { reason }) => {
        if (reason === "clean-exit") return;
        this.#problem = stoppedWorking(origin);
        after();
      }),
    );
  }

  #openCapture(server: Remembered): void {
    const window = openCapture(this.#seat(server));
    this.#capture = window;
    window.on("closed", () => {
      if (this.#capture === window) this.#capture = null;
    });
    this.#watch(window, server, () => {
      window.destroy();
      this.#showPicker();
    });
    window.show();
    go(window, `${server.address.origin}${CAPTURE}`);
  }

  #showPicker(): void {
    this.#capture?.destroy();
    const window = openPicker(pickerSession());
    this.#setMain({ kind: "picker", window });
    window.show();
    go(window, PICKER_PAGE);
  }

  /** Puts a window in the place of the main one. What the one before it asked for goes with it. */
  #setMain(next: Main): void {
    const before = this.#main;
    this.#main = next;
    next.window.on("close", (event) => {
      if (this.#quitting || this.#main?.window !== next.window) return;
      event.preventDefault();
      next.window.hide();
    });
    next.window.on(
      "closed",
      safely("a window that went", () => {
        // Its page closed it, which nothing here can hold back.
        if (this.#quitting || this.#main?.window !== next.window) return;
        this.#main = null;
        this.#left(next);
      }),
    );
    if (before === null) return;
    this.#left(before);
    before.window.destroy();
  }

  /** What the pages of a window asked for goes with the window. */
  #left(main: Main): void {
    if (main.kind !== "server") return;
    dropNotices(main.server);
    this.setUnread(main, 0);
  }

  #refresh(): void {
    const facts: Facts = {
      server: chosen(this.#servers)?.address.origin ?? null,
      unread: this.#unread,
      captureKeys: this.#shortcut === "taken" ? null : keysShown(process.platform),
    };
    setAppMenu(this, facts);
    setTray(this, facts);
  }
}
