/**
 * The app while it runs: which servers it remembers, which window shows what, and what each thing that a
 * person or a page asks for leads to.
 *
 * There is one main window. It shows the chosen server, or the screen that chooses one, never both. Closing
 * it hides it, because the app stays in the tray for quick capture: "Quit" ends it. A page that closes its
 * own window (`window.close()`, as quick capture does when it is done) is not asked: that window is gone,
 * and the app makes a new one the next time it is shown.
 *
 * A window with a page of a server is never taken away under what somebody has written there and not
 * saved. It is closed as a person closes a window, the page says if it holds something, and the app asks
 * (`#askBeforeLeaving`). Only a page that cannot be shown any more goes without a question.
 */
import { join } from "node:path";

import { app, type BrowserWindow } from "electron";

import type { Notice, ServerPath } from "../shared/bridge.ts";
import { ExternalLink } from "../shared/links.ts";
import { PICKER_PAGE, type ShortcutState } from "../shared/picker.ts";

import { askToLeave, tell, type Leaving } from "./asking.ts";
import type { Start } from "./cli.ts";
import type { ForPages } from "./ipc.ts";
import { setAppMenu, setTray, type Asks, type Facts } from "./menus.ts";
import { dropNotices, showNotice, showUnread } from "./notices.ts";
import { openOutside } from "./outside.ts";
import { OwnScreen } from "./own-screen.ts";
import { failedAt, problemOf, sendsOn, STOPPED, stoppedWorking } from "./problems.ts";
import { complain, safely } from "./safely.ts";
import { pickerSession, sessionOf } from "./sessions.ts";
import { keysShown } from "./keys.ts";
import { takeShortcut } from "./shortcut.ts";
import { tripsOf } from "./sign-in/means.ts";
import { goWithin } from "./within.ts";
import { chosen, load, save, STORE_FILE, type Remembered, type Servers } from "./store.ts";
import {
  openCapture,
  openPicker,
  openServer,
  type ServerSeat,
  type ServerWindow,
} from "./windows.ts";

/** Where the newest version is. The app only shows the way there: it fetches nothing itself. */
export const RELEASES = "https://github.com/zettelorg/zettel/releases/latest";
/** The page of a server that quick capture shows. */
const CAPTURE = "/capture";

/** What the main window shows. */
type Main =
  | { readonly kind: "picker"; readonly window: BrowserWindow; readonly screen: OwnScreen }
  | { readonly kind: "server"; readonly window: BrowserWindow; readonly server: Remembered };

/** What the app says when its own screen did not come, after "Choose a server…" as the menu names it. */
const NO_SCREEN = "Zettel could not show the screen that chooses a server.";
const TRY_AGAIN =
  "“Choose a server…” in the menu of Zettel, or of its icon in the tray, tries again.";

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
  /** The window that is being closed for the screen that chooses a server, which comes once it is gone. */
  #leaving: BrowserWindow | null = null;

  /** Who signs in in the browser of the system. The window goes on when that is over. */
  readonly signIns = tripsOf((from) => this.#windowOf(from), bringUp);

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
    const before = chosen(this.#servers);
    save(this.#file, servers);
    this.#servers = servers;
    // Quick capture is a page of the chosen server, so it goes when another one is chosen, or none: its
    // next note would be the old server's, and a server that is forgotten leaves nothing running.
    const now = chosen(servers);
    if (before !== null && now?.id.is(before.id) !== true) this.#capture?.destroy();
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
    const main = this.#main;
    if (main !== null) {
      bringUp(main.window);
      if (main.kind === "picker") main.screen.wanted();
      return;
    }
    const server = chosen(this.#servers);
    if (server === null) this.#showPicker();
    else this.showServer(server);
  };

  readonly capture = (): void => {
    const server = chosen(this.#servers);
    if (server === null) {
      // The screen that chooses one, as it is: somebody may be typing an address there.
      this.show();
    } else if (this.#capture === null) {
      this.#openCapture(server);
    } else {
      bringUp(this.#capture);
    }
  };

  readonly chooseServer = (): void => {
    const main = this.#main;
    if (main?.kind === "picker") {
      // It is there already, as it is: somebody may be typing an address in it. One that did not load is
      // loaded now.
      bringUp(main.window);
      main.screen.wanted();
      return;
    }
    this.#problem = null;
    if (main === null) {
      this.#showPicker();
      return;
    }
    // Its page may hold what is not saved, and says so only to a window that is closed, not to one that
    // is taken away. The screen that chooses a server comes when this one is gone (`#setMain`).
    this.#leaving = main.window;
    main.window.close();
  };

  readonly showReleases = (): void => {
    const link = ExternalLink.read(RELEASES);
    if (link !== null) openOutside(link);
  };

  readonly quit = (): void => {
    this.#quitting = true;
    app.quit();
  };

  /**
   * Shows a page of a server in its main window, if that is still the window of this server. The page that
   * is there goes to it, as for a link on it: the path is one that a page gave (`goWithin`).
   */
  readonly openAt = (server: Remembered, at: ServerPath): void => {
    if (this.#main?.kind !== "server" || !this.#main.server.id.is(server.id)) return;
    const { window } = this.#main;
    bringUp(window);
    goWithin(window.webContents.mainFrame, server.address, at);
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
    this.#watch(window, server, (problem) => {
      this.#mainFailed(window, problem);
    });
    window.show();
    go(window, `${server.address.origin}/`);
  }

  /** The window that the guard speaks of, if it is still there. */
  #windowOf(from: ServerWindow): BrowserWindow | null {
    if (from.kind === "capture") return this.#capture;
    const main = this.#main;
    return main?.kind === "server" && main.server.id.is(from.server.id) ? main.window : null;
  }

  /** A server that sends its first page to another place has nothing that the app may show. */
  readonly lost = (from: ServerWindow): void => {
    const window = this.#windowOf(from);
    if (window === null) return;
    const problem = sendsOn(from.server.address.origin);
    if (from.kind === "capture") this.#captureFailed(window, problem);
    else this.#mainFailed(window, problem);
  };

  /** A window that is where nothing let it go shows the page that it is for again: an address of the shell's own. */
  readonly astray = (from: ServerWindow): void => {
    const window = this.#windowOf(from);
    const path = from.kind === "capture" ? CAPTURE : "/";
    if (window !== null) go(window, `${from.server.address.origin}${path}`);
  };

  /** The main window cannot show its page: the screen that chooses a server takes its place, and says why. */
  #mainFailed(window: BrowserWindow, problem: string): void {
    if (this.#main?.window !== window) return;
    this.#problem = problem;
    this.#showPicker();
  }

  /**
   * Quick capture cannot show its page. Only its own window goes: the main window may be well, with
   * something in it that is not saved, most of all while the server cannot be reached.
   */
  #captureFailed(window: BrowserWindow, problem: string): void {
    window.destroy();
    if (this.#main?.kind === "server") {
      tell("Quick capture could not be opened.", problem);
      return;
    }
    this.#problem = problem;
    this.#showPicker();
  }

  #seat(server: Remembered): ServerSeat {
    return { server, session: sessionOf(server), version: app.getVersion() };
  }

  /** A page that cannot be shown leaves no empty window behind: `failed` is told why. */
  #watch(window: BrowserWindow, server: Remembered, failed: (problem: string) => void): void {
    const { origin } = server.address;
    window.webContents.on(
      "did-fail-load",
      safely("a failed load", (_event, code, said, address, topFrame) => {
        if (!topFrame || code === STOPPED) return;
        failed(problemOf(code, said, failedAt(address, origin)));
      }),
    );
    window.webContents.on(
      "render-process-gone",
      safely("a page that ended", (_event, { reason }) => {
        if (reason === "clean-exit") return;
        failed(stoppedWorking(origin));
      }),
    );
    this.#askBeforeLeaving(window);
  }

  /**
   * A page that holds something unsaved holds back whoever closes it or leaves it (`beforeunload`), and a
   * browser asks the person then. Electron asks nobody and stays, so that "Quit" would do nothing, without
   * a word. So the app asks.
   */
  #askBeforeLeaving(window: BrowserWindow): void {
    window.webContents.on("will-prevent-unload", (event) => {
      let answer: Leaving = "stay";
      try {
        bringUp(window);
        answer = askToLeave(window);
      } catch (error) {
        complain("the question about what is not saved", error);
      }
      if (answer === "leave") {
        event.preventDefault();
        return;
      }
      // Whatever was to end with this window does not: the app is not ending, and nobody is leaving.
      this.#quitting = false;
      this.#leaving = null;
    });
  }

  #openCapture(server: Remembered): void {
    const window = openCapture(this.#seat(server));
    this.#capture = window;
    window.on("closed", () => {
      if (this.#capture === window) this.#capture = null;
    });
    this.#watch(window, server, (problem) => {
      this.#captureFailed(window, problem);
    });
    window.show();
    go(window, `${server.address.origin}${CAPTURE}`);
  }

  /**
   * The screen in a window of its own. A load of it that fails is answered by the screen itself
   * (`OwnScreen`): once more, and then with words for the person.
   */
  #showPicker(): void {
    this.#capture?.destroy();
    const window = openPicker(pickerSession());
    const screen = new OwnScreen({
      load: () => {
        // Not from inside the event of the load that this follows.
        setImmediate(() => {
          if (!window.isDestroyed()) go(window, PICKER_PAGE);
        });
      },
      gaveUp: (said) => {
        tell(NO_SCREEN, `${TRY_AGAIN} (${said})`);
      },
    });
    this.#setMain({ kind: "picker", window, screen });
    window.webContents.on(
      "did-fail-load",
      safely("a failed load of the app's own screen", (_event, code, said, _address, topFrame) => {
        if (!topFrame || code === STOPPED) return;
        complain("the screen that chooses a server was not loaded", said);
        screen.failed(said);
      }),
    );
    window.show();
    go(window, PICKER_PAGE);
  }

  /** Puts a window in the place of the main one. What the one before it asked for goes with it. */
  #setMain(next: Main): void {
    const before = this.#main;
    this.#main = next;
    next.window.on("close", (event) => {
      if (this.#quitting || this.#leaving === next.window) return;
      if (this.#main?.window !== next.window) return;
      event.preventDefault();
      next.window.hide();
    });
    next.window.on(
      "closed",
      safely("a window that went", () => {
        if (this.#main?.window !== next.window) return;
        // Somebody left it for the screen that chooses a server, or its page closed it, which nothing
        // here can hold back. Either way it is gone, and is never asked for again.
        const left = this.#leaving === next.window;
        this.#leaving = null;
        this.#main = null;
        if (this.#quitting) return;
        this.#left(next);
        if (left) this.#showPicker();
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
