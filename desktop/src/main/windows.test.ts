import type * as Electron from "electron";
import type { BrowserWindowConstructorOptions, Session } from "electron";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ARGUMENTS } from "../shared/bridge.ts";

import { ServerAddress } from "./server.ts";
import { NONE, remember } from "./store.ts";
import {
  openCapture,
  openPicker,
  openServer,
  sayWhere,
  whatIs,
  type ServerSeat,
} from "./windows.ts";

/** A window of the stand-in: where its page is, what its title is, and what hears the page name itself. */
interface Stood {
  at: string;
  title: string;
  /** Whether it fills the screen, as a person may have it. */
  full: boolean;
  named: ((event: { preventDefault: () => void }) => void) | null;
  /** What hears that the window has begun to fill the screen. */
  filled: (() => void) | null;
}

/** What every window was made with, and what was asked of its contents. */
const made = vi.hoisted(
  (): { options: object[]; gone: Map<number, () => void>; windows: Map<number, Stood> } => ({
    options: [],
    gone: new Map(),
    windows: new Map(),
  }),
);

vi.mock("electron", () => ({
  BrowserWindow: class Window {
    static readonly all = new Map<number, Window>();

    static fromWebContents(contents: { id: number }): Window | null {
      return Window.all.get(contents.id) ?? null;
    }

    readonly webContents: {
      id: number;
      once: (event: string, then: () => void) => void;
      getURL: () => string;
    };

    readonly #stood: Stood = { at: "", title: "", full: false, named: null, filled: null };

    constructor(options: object) {
      const id = made.options.push(options);
      made.windows.set(id, this.#stood);
      Window.all.set(id, this);
      this.webContents = {
        id,
        once: (event, then) => {
          if (event === "destroyed") made.gone.set(id, then);
        },
        getURL: () => this.#stood.at,
      };
    }

    on(event: string, then: NonNullable<Stood["named"]> & NonNullable<Stood["filled"]>): void {
      if (event === "page-title-updated") this.#stood.named = then;
      if (event === "enter-full-screen") this.#stood.filled = then;
    }

    setTitle(title: string): void {
      this.#stood.title = title;
    }

    isFullScreen(): boolean {
      return this.#stood.full;
    }

    setFullScreen(full: boolean): void {
      this.#stood.full = full;
    }
  },
  // A session is only handed on to the window, so anything stands for one here.
  session: { fromPartition: (name: string) => ({ name }) },
}));

/** The stand-in above, as what it stands for. */
const electron = await vi.importMock<typeof Electron>("electron");
const session = (name: string): Session => electron.session.fromPartition(name);

function seat(): ServerSeat {
  const address = ServerAddress.remembered("https://notes.example.org");
  if (address === null) throw new Error("no address");
  const [, server] = remember(NONE, address);
  return { server, session: session("server"), version: "1.2.3" };
}

function last(): BrowserWindowConstructorOptions {
  const options = made.options.at(-1);
  if (options === undefined) throw new Error("no window was made");
  return options;
}

const OPENED = [
  ["the screen that chooses a server", () => openPicker(session("picker"))],
  ["the window of a server", () => openServer(seat())],
  ["quick capture", () => openCapture(seat())],
] as const;

beforeEach(() => {
  made.options.length = 0;
  made.gone.clear();
  made.windows.clear();
});

/** The window of these contents in the stand-in. */
function stood(contents: { readonly id: number }): Stood {
  const window = made.windows.get(contents.id);
  if (window === undefined) throw new Error("no such window");
  return window;
}

/** The page names itself, as a browser does it: the window takes the name unless something stops it. */
function names(window: Stood, title: string): void {
  const name = { taken: true };
  window.named?.({
    preventDefault: () => {
      name.taken = false;
    },
  });
  if (name.taken) window.title = title;
}

describe("every window", () => {
  it.each(OPENED)("keeps its page away from the computer: %s", (_what, open) => {
    open();
    expect(last().webPreferences).toMatchObject({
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
    });
  });

  it.each(OPENED)("is not shown before somebody asks for it: %s", (_what, open) => {
    open();
    expect(last().show).toBe(false);
  });

  it("is remembered for what it is, as long as it is there", () => {
    const picker = openPicker(session("picker")).webContents;
    const server = openServer(seat()).webContents;
    const capture = openCapture(seat()).webContents;
    expect(whatIs(picker)).toEqual({ kind: "picker" });
    expect(whatIs(server)).toMatchObject({ kind: "server", journey: "nowhere" });
    expect(whatIs(capture)).toMatchObject({ kind: "capture", journey: "nowhere" });

    made.gone.get(server.id)?.();
    expect(whatIs(server)).toBeNull();
    expect(whatIs(capture)).not.toBeNull();
    // Contents that this module did not make a window for.
    expect(whatIs(new electron.BrowserWindow().webContents)).toBeNull();
  });
});

describe("the script before a page", () => {
  it("is the bridge for a server, which is told the server and the version and nothing else", () => {
    for (const open of [openServer, openCapture]) {
      const given = seat();
      open(given);
      const { preload, additionalArguments, session: place } = last().webPreferences ?? {};
      expect(preload).toMatch(/[/\\]bridge\.cjs$/);
      expect(additionalArguments).toEqual([
        `${ARGUMENTS.server}https://notes.example.org`,
        `${ARGUMENTS.version}1.2.3`,
      ]);
      expect(place).toBe(given.session);
    }
  });

  it("is another one for the screen that chooses a server, which is told nothing", () => {
    const place = session("picker");
    openPicker(place);
    const preferences = last().webPreferences ?? {};
    expect(preferences.preload).toMatch(/[/\\]picker-preload\.cjs$/);
    expect(preferences.additionalArguments).toBeUndefined();
    expect(preferences.session).toBe(place);
  });
});

describe("the title of a window", () => {
  it.each([
    ["the window of a server", openServer],
    ["quick capture", openCapture],
  ] as const)("is the shell's own while it is at another place: %s", (_what, open) => {
    const { webContents } = open(seat());
    const [window, what] = [stood(webContents), whatIs(webContents)];
    if (what === null || what.kind === "picker") throw new Error("no window of a server");

    window.at = "https://notes.example.org/w/family";
    what.journey = "home";
    sayWhere(webContents);
    names(window, "Family · Zettel");
    expect(window.title).toBe("Family · Zettel");

    window.at = "https://login.example.com/authorize?x=1";
    what.journey = "away";
    sayWhere(webContents);
    expect(window.title).toBe("Not your Zettel server · login.example.com");
    // Whatever the page calls itself there, and however often.
    names(window, "Zettel · notes.example.org");
    names(window, "Sign in to Zettel");
    expect(window.title).toBe("Not your Zettel server · login.example.com");

    window.at = "https://notes.example.org/";
    what.journey = "home";
    names(window, "Zettel");
    expect(window.title).toBe("Zettel");
  });

  it("is not hidden by a window that fills the screen: such a window stops doing so there", () => {
    const { webContents } = openServer(seat());
    const [window, what] = [stood(webContents), whatIs(webContents)];
    if (what === null || what.kind === "picker") throw new Error("no window of a server");

    window.at = "https://notes.example.org/w/family";
    what.journey = "home";
    window.full = true;
    sayWhere(webContents);
    expect(window.full).toBe(true);

    window.at = "https://login.example.com/authorize";
    what.journey = "away";
    sayWhere(webContents);
    expect(window.full).toBe(false);

    // A person asks for it there, with the menu or a key of the system.
    window.full = true;
    window.filled?.();
    expect(window.full).toBe(false);
    // At the server it is theirs to have.
    window.at = "https://notes.example.org/";
    what.journey = "home";
    window.full = true;
    window.filled?.();
    expect(window.full).toBe(true);
  });

  it("is the screen's own where a server is chosen", () => {
    const { webContents } = openPicker(session("picker"));
    const window = stood(webContents);
    window.at = "zettel-app://picker/index.html";
    sayWhere(webContents);
    names(window, "Zettel");
    expect(window.title).toBe("Zettel");
  });

  it("is nobody's for contents that have no window of ours", () => {
    const contents = new electron.BrowserWindow().webContents;
    made.gone.get(contents.id)?.();
    expect(() => {
      sayWhere(contents);
    }).not.toThrow();
  });
});
