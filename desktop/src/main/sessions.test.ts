import type * as Electron from "electron";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ServerAddress } from "./server.ts";
import { sessionOf } from "./sessions.ts";
import { NONE, remember, type Remembered } from "./store.ts";
import { openServer, whatIs, type ServerWindow } from "./windows.ts";

/** Anything that the app gives a session to call later. */
type Handler = (...given: unknown[]) => unknown;

/** A session of the stand-in: what the app has put on it. */
interface Place {
  readonly handlers: Map<string, Handler>;
  readonly cleared: unknown[];
}

const made = vi.hoisted((): { places: Map<string, Place>; windows: number } => ({
  places: new Map(),
  windows: 0,
}));

vi.mock("electron", () => {
  const place = (name: string): object => {
    const handlers = new Map<string, Handler>();
    const cleared: unknown[] = [];
    made.places.set(name, { handlers, cleared });
    const keep = (what: string) => (handler: Handler) => handlers.set(what, handler);
    return {
      setPermissionRequestHandler: keep("request"),
      setPermissionCheckHandler: keep("check"),
      setDevicePermissionHandler: keep("device"),
      on: (event: string, handler: Handler) => handlers.set(event, handler),
      webRequest: {
        onCompleted: (_which: unknown, handler: Handler) => handlers.set("completed", handler),
      },
      clearStorageData: (what: unknown) => {
        cleared.push(what);
        return Promise.resolve();
      },
    };
  };
  const known = new Map<string, object>();
  return {
    app: { on: () => undefined },
    protocol: {},
    session: {
      fromPartition: (name: string) => {
        const before = known.get(name);
        if (before !== undefined) return before;
        const next = place(name);
        known.set(name, next);
        return next;
      },
    },
    BrowserWindow: class {
      readonly webContents = { id: (made.windows += 1), once: () => undefined };
      on(): void {
        // Nothing of a window is asked for here.
      }
    },
  };
});

const electron = await vi.importMock<typeof Electron>("electron");

const ORIGIN = "https://notes.example.org";
const START = `${ORIGIN}/api/auth/sso/test/start`;

function server(origin: string): Remembered {
  const address = ServerAddress.remembered(origin);
  if (address === null) throw new Error("no address");
  return remember(NONE, address)[1];
}

/** A server with its session, and a window of it that is on the server. */
function world(): { place: Place; window: ServerWindow; contents: Electron.WebContents } {
  const chosen = server(ORIGIN);
  const session = sessionOf(chosen);
  const place = made.places.get(`persist:server-${chosen.id.text}`);
  const { webContents } = openServer({ server: chosen, session, version: "1.2.3" });
  const window = whatIs(webContents);
  if (place === undefined || window === null || window.kind === "picker")
    throw new Error("no world");
  window.journey = "home";
  return { place, window, contents: webContents };
}

function call(place: Place, what: string, ...given: unknown[]): unknown {
  const handler = place.handlers.get(what);
  if (handler === undefined) throw new Error(`nothing was put on the session for "${what}"`);
  return handler(...given);
}

beforeEach(() => {
  made.places.clear();
});

describe("the session of a server", () => {
  it("is made once, with its limits on it", () => {
    const chosen = server(ORIGIN);
    expect(sessionOf(chosen)).toBe(sessionOf(chosen));
    expect(sessionOf(chosen)).toBe(
      electron.session.fromPartition(`persist:server-${chosen.id.text}`),
    );
    expect(made.places.size).toBe(1);
  });

  it("gives no device to anybody, whoever asks and whatever for", () => {
    const { place } = world();
    for (const deviceType of ["hid", "serial", "usb"]) {
      for (const origin of [ORIGIN, "https://example.com", "null"]) {
        expect(call(place, "device", { deviceType, origin, device: {} })).toBe(false);
      }
    }
  });

  it("saves a file of the server, and none of anybody else", () => {
    const { place } = world();
    const offered = (address: string | null): string => {
      const said = { app: "taken" };
      const event = {
        preventDefault: () => {
          said.app = "refused";
        },
      };
      const item = {
        getURL: (): string => {
          if (address === null) throw new Error("no address");
          return address;
        },
      };
      call(place, "will-download", event, item);
      return said.app;
    };
    expect(offered(`${ORIGIN}/api/files/1`)).toBe("taken");
    expect(offered(`blob:${ORIGIN}/1`)).toBe("taken");
    expect(offered("https://example.com/setup.exe")).toBe("refused");
    expect(offered("data:text/plain,x")).toBe("refused");
    expect(offered(`blob:${ORIGIN}.example.com/1`)).toBe("refused");
    // A file that cannot be judged is not saved.
    expect(offered(null)).toBe("refused");
  });

  it("answers what a page asks the browser for, and says no when it cannot tell", () => {
    const { place } = world();
    const asked = (permission: string, details: unknown): unknown => {
      const said: unknown[] = [];
      call(place, "request", {}, permission, (may: unknown) => said.push(may), details);
      return said;
    };
    const page = { requestingUrl: `${ORIGIN}/w/family`, isMainFrame: true };
    expect(asked("clipboard-sanitized-write", page)).toEqual([true]);
    expect(asked("clipboard-sanitized-write", { ...page, isMainFrame: false })).toEqual([false]);
    expect(asked("media", page)).toEqual([false]);
    expect(asked("openExternal", page)).toEqual([false]);
    // Exactly one answer, also for a request that cannot be read.
    expect(() => asked("media", null)).toThrow();
  });

  it("gives the whole screen in a window that shows its server, and in no other", () => {
    const { place, window, contents } = world();
    const page = { requestingUrl: `${ORIGIN}/w/family`, isMainFrame: true };
    const frame = { requestingUrl: "https://player.example.com/", isMainFrame: false };
    const asked = (from: unknown, details: unknown): unknown => {
      const said: unknown[] = [];
      call(place, "request", from, "fullscreen", (may: unknown) => said.push(may), details);
      return said[0];
    };
    const checked = (from: unknown): unknown =>
      call(place, "check", from, "fullscreen", ORIGIN, { isMainFrame: true });

    for (const journey of ["home", "armed", "leaving"] as const) {
      window.journey = journey;
      expect([asked(contents, page), asked(contents, frame), checked(contents)]).toEqual([
        true,
        true,
        true,
      ]);
    }
    // At a provider the title of the window says whose page it is, and a full screen has no title.
    for (const journey of ["away", "nowhere"] as const) {
      window.journey = journey;
      const provider = { requestingUrl: "https://login.example.com/", isMainFrame: true };
      expect([asked(contents, provider), asked(contents, frame), checked(contents)]).toEqual([
        false,
        false,
        false,
      ]);
    }
    // Contents that are no window of ours, or none that the browser names: not known is no.
    window.journey = "home";
    expect([asked({ id: -1 }, page), asked(null, page), checked(null)]).toEqual([
      false,
      false,
      false,
    ]);
  });

  it("refuses what it cannot judge when it is only asked whether, too", () => {
    const { place } = world();
    expect(call(place, "check", {}, "media", ORIGIN, { isMainFrame: true })).toBe(false);
    expect(call(place, "check", {}, "media", ORIGIN, null)).toBe(false);
  });
});

describe("the word of the server that a sign-in begins", () => {
  /** A request that has ended, as the browser tells of it. */
  const ended = (contents: Electron.WebContents, more: object = {}): object => ({
    method: "POST",
    statusCode: 200,
    url: START,
    resourceType: "xhr",
    webContents: contents,
    frame: { url: `${ORIGIN}/login`, origin: ORIGIN, parent: null },
    ...more,
  });

  it("is heard from the server's own page", () => {
    const { place, window, contents } = world();
    call(place, "completed", ended(contents));
    expect(window.journey).toBe("armed");
  });

  it.each([
    ["a frame in the page", { frame: { url: `${ORIGIN}/inner`, origin: ORIGIN, parent: {} } }],
    [
      "a document that the server keeps in an origin of its own",
      { frame: { url: `${ORIGIN}/files/1`, origin: "null", parent: null } },
    ],
    [
      "a page of another place",
      {
        frame: {
          url: "https://login.example.com/",
          origin: "https://login.example.com",
          parent: null,
        },
      },
    ],
    ["a frame that is gone", { frame: undefined }],
    ["a frame that is gone, said otherwise", { frame: null }],
    ["a form that a frame sent, which is a navigation of it", { resourceType: "subFrame" }],
    ["a form that the page sent, which is a navigation of it", { resourceType: "mainFrame" }],
    ["a refusal", { statusCode: 403 }],
    ["a question that only looks", { method: "GET" }],
    ["another path of the server", { url: `${ORIGIN}/api/auth/sso/test/callback` }],
    ["the same path at another place", { url: "https://example.com/api/auth/sso/test/start" }],
    ["contents that are no window of ours", { webContents: { id: -1 } }],
    ["no contents at all", { webContents: undefined }],
  ])("is not heard from %s", (_what, more) => {
    const { place, window, contents } = world();
    call(place, "completed", ended(contents, more));
    expect(window.journey).toBe("home");
  });

  it("is not heard where the window is at another place, nor before it has a page", () => {
    const { place, window, contents } = world();
    for (const journey of ["away", "nowhere"] as const) {
      window.journey = journey;
      call(place, "completed", ended(contents));
      expect(window.journey).toBe(journey);
    }
  });

  it("takes the cookies away when the server has signed somebody out, and for nothing else", () => {
    const { place, contents } = world();
    const out = { statusCode: 204, url: `${ORIGIN}/api/auth/logout` };
    call(place, "completed", ended(contents, { ...out, method: "GET" }));
    call(place, "completed", ended(contents, { ...out, statusCode: 401 }));
    call(place, "completed", ended(contents));
    expect(place.cleared).toEqual([]);
    call(place, "completed", ended(contents, out));
    expect(place.cleared).toEqual([{ storages: ["cookies"] }]);
  });
});
