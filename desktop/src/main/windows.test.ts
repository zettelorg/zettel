import type * as Electron from "electron";
import type { BrowserWindowConstructorOptions, Session } from "electron";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ARGUMENTS } from "../shared/bridge.ts";

import { ServerAddress } from "./server.ts";
import { NONE, remember } from "./store.ts";
import { openCapture, openPicker, openServer, whatIs, type ServerSeat } from "./windows.ts";

/** What every window was made with, and what was asked of its contents. */
const made = vi.hoisted((): { options: object[]; gone: Map<number, () => void> } => ({
  options: [],
  gone: new Map(),
}));

vi.mock("electron", () => ({
  BrowserWindow: class {
    readonly webContents: { id: number; once: (event: string, then: () => void) => void };

    constructor(options: object) {
      const id = made.options.push(options);
      this.webContents = {
        id,
        once: (event, then) => {
          if (event === "destroyed") made.gone.set(id, then);
        },
      };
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
});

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
