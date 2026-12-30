import { createHash } from "node:crypto";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Inputs } from "../inputs.ts";
import { ServerAddress } from "../server.ts";
import { NONE, remember } from "../store.ts";
import type { ServerWindow } from "../windows.ts";

import type { Claim } from "./claim.ts";
import type { Told } from "./listener.ts";
import { SignInRequest, type End } from "./request.ts";
import { PATIENCE_MS, Trips } from "./trips.ts";

const ORIGIN = "https://notes.example.org";
const CODE = "cd".repeat(32);

function window(): ServerWindow {
  const address = ServerAddress.remembered(ORIGIN);
  if (address === null) throw new Error("no address");
  const [{ list }] = remember(NONE, address);
  const [server] = list;
  if (server === undefined) throw new Error("no server");
  return { kind: "server", server, journey: "home", inputs: new Inputs() };
}

function asks(purpose = "sign_in", next = "/w/family"): SignInRequest {
  const search = new URLSearchParams({ provider: "oidc", purpose, next });
  const address = ServerAddress.remembered(ORIGIN);
  const target = `${ORIGIN}/app-sign-in?${search.toString()}`;
  const request = address === null ? null : SignInRequest.read(target, address);
  if (request === null) throw new Error("it asks for nothing");
  return request;
}

/** The person presses something on the page of a window. */
function press({ inputs }: ServerWindow): void {
  inputs.saw();
  inputs.onPage(null);
}

/** A listener that a test brings the answer to. */
interface Listening {
  readonly state: string;
  readonly bring: (told: Told) => void;
  closed: boolean;
}

/** The app and the system around the sign-ins, as far as they are asked for something. */
function setUp(end: End = { kind: "signed_in" }) {
  const listening: Listening[] = [];
  const opened: URL[] = [];
  const claims: { claim: Claim; signal: AbortSignal }[] = [];
  const went: string[] = [];
  const complain = vi.fn();
  const claim = vi.fn(() => Promise.resolve(end));
  const listen = vi.fn((state: string, bring: (told: Told) => void) => {
    const one: Listening = { state, bring, closed: false };
    listening.push(one);
    const close = (): void => {
      one.closed = true;
    };
    return Promise.resolve({ port: 40_000 + listening.length, close });
  });
  const trips = new Trips({
    listen,
    open: (link) => opened.push(new URL(link.href)),
    claim: (_window, given, signal) => {
      claims.push({ claim: given, signal });
      return claim();
    },
    goOn: (_window, { path }) => went.push(path),
    complain,
  });
  /** Everything that was promised so far has come true. */
  const settled = () => vi.advanceTimersByTimeAsync(0);
  return { trips, listen, listening, opened, claims, claim, went, complain, settled };
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a sign-in in the browser of the system", () => {
  it("opens the server's own page for a press, and exchanges the code that comes back", async () => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    const [address] = app.opened;
    const [listener] = app.listening;
    expect(app.opened).toHaveLength(1);
    expect(address?.origin).toBe(ORIGIN);
    expect(address?.searchParams.get("state")).toBe(listener?.state);
    expect(address?.searchParams.get("port")).toBe("40001");
    expect(app.went).toEqual([]);

    listener?.bring({ kind: "code", code: CODE });
    await app.settled();
    const [{ claim } = { claim: null }] = app.claims;
    expect(claim).toMatchObject({ purpose: "sign_in", code: CODE });
    // The browser has the hash of the secret, and the secret goes to the server alone.
    const { verifier } = claim ?? { verifier: "" };
    const hash = createHash("sha256").update(verifier).digest("hex");
    expect(address?.searchParams.get("challenge")).toBe(hash);
    expect(address?.href).not.toContain(verifier);
    expect(app.went).toEqual(["/w/family"]);
  });

  it("begins for nobody who has not pressed anything on the page", async () => {
    const app = setUp();
    const shown = window();
    app.trips.begin(shown, asks());
    // A press inside a frame is not the page's.
    shown.inputs.saw();
    app.trips.begin(shown, asks());
    await app.settled();
    expect(app.listen).not.toHaveBeenCalled();
    expect(app.opened).toEqual([]);
  });

  it("opens the browser at the same address once more, for one press each", async () => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    // Before there is a port, the browser is not opened twice.
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    expect(app.opened).toHaveLength(1);
    press(shown);
    for (let asked = 0; asked < 5; asked += 1) app.trips.begin(shown, asks());
    await app.settled();
    expect(app.opened).toHaveLength(2);
    expect(app.opened[1]?.href).toBe(app.opened[0]?.href);
    expect(app.listen).toHaveBeenCalledOnce();
  });

  it("is over when another one begins in the same window, and not for one in another window", async () => {
    const app = setUp();
    const [one, two] = [window(), window()];
    for (const [shown, purpose] of [
      [one, "sign_in"],
      [two, "sign_in"],
      [one, "again"],
    ] as const) {
      press(shown);
      app.trips.begin(shown, asks(purpose));
    }
    await app.settled();
    expect(app.listening.map(({ closed }) => closed)).toEqual([true, false, false]);
    app.listening[0]?.bring({ kind: "code", code: CODE });
    await app.settled();
    expect(app.claims).toEqual([]);
    expect(app.went).toEqual([]);
  });

  it.each([
    [
      "the word of the server",
      "account_disabled",
      "/login?sso=account_disabled&next=%2Fw%2Ffamily",
    ],
    ["a word that is none", "<b>", "/login?sso=unknown&next=%2Fw%2Ffamily"],
  ])("says on the sign-in page why nobody comes: %s", async (_what, why, path) => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    app.listening[0]?.bring({ kind: "error", why });
    await app.settled();
    expect(app.claims).toEqual([]);
    expect(app.went).toEqual([path]);
  });

  it("says so when the server refuses the code", async () => {
    const app = setUp({ kind: "refused", why: "expired" });
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    app.listening[0]?.bring({ kind: "code", code: CODE });
    await app.settled();
    expect(app.went).toEqual(["/login?sso=expired&next=%2Fw%2Ffamily"]);
  });

  it("is given up after eleven minutes without an answer, counted from when the browser was opened", async () => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    await vi.advanceTimersByTimeAsync(PATIENCE_MS - 1);
    press(shown);
    app.trips.begin(shown, asks());
    await vi.advanceTimersByTimeAsync(PATIENCE_MS - 1);
    expect(app.went).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(app.went).toEqual(["/login?sso=expired&next=%2Fw%2Ffamily"]);
    expect(app.listening[0]?.closed).toBe(true);
    // It is over: nothing comes of a late answer.
    app.listening[0]?.bring({ kind: "code", code: CODE });
    await app.settled();
    expect(app.went).toHaveLength(1);
    // And the same can begin anew, with new secrets.
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    expect(app.listening[1]?.state).not.toBe(app.listening[0]?.state);
  });
});

describe("a sign-in that nobody waits for any more", () => {
  it("listens to nobody, and goes nowhere", async () => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    app.trips.stop(shown);
    app.trips.stop(shown);
    expect(app.listening[0]?.closed).toBe(true);
    app.listening[0]?.bring({ kind: "code", code: CODE });
    app.listening[0]?.bring({ kind: "error", why: "cancelled" });
    expect(app.claims).toEqual([]);
    await vi.advanceTimersByTimeAsync(PATIENCE_MS * 2);
    expect(app.went).toEqual([]);
  });

  it("opens no browser when it was called off before there was a port", async () => {
    const app = setUp();
    const shown = window();
    press(shown);
    app.trips.begin(shown, asks());
    app.trips.stop(shown);
    await app.settled();
    expect(app.opened).toEqual([]);
    expect(app.listening[0]?.closed).toBe(true);
  });

  it("calls the exchange off that is on its way", async () => {
    const app = setUp();
    const shown = window();
    app.claim.mockReturnValue(new Promise(() => undefined));
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    app.listening[0]?.bring({ kind: "code", code: CODE });
    await app.settled();
    expect(app.claims[0]?.signal.aborted).toBe(false);
    app.trips.stop(shown);
    expect(app.claims[0]?.signal.aborted).toBe(true);
    expect(app.went).toEqual([]);
  });
});

describe("a sign-in that this computer or the network cannot do", () => {
  it("says that it did not work when there is no port", async () => {
    const app = setUp();
    const shown = window();
    app.listen.mockRejectedValue(new Error("EADDRNOTAVAIL"));
    press(shown);
    app.trips.begin(shown, asks("link", "/account/security"));
    await app.settled();
    expect(app.opened).toEqual([]);
    expect(app.complain).toHaveBeenCalledOnce();
    expect(app.went).toEqual(["/account/security?sso=unknown"]);
  });

  it("says that it did not work when the server does not answer", async () => {
    const app = setUp();
    const shown = window();
    app.claim.mockRejectedValue(new Error("ERR_INTERNET_DISCONNECTED"));
    press(shown);
    app.trips.begin(shown, asks());
    await app.settled();
    app.listening[0]?.bring({ kind: "code", code: CODE });
    await app.settled();
    expect(app.complain).toHaveBeenCalledOnce();
    expect(app.went).toEqual(["/login?sso=unknown&next=%2Fw%2Ffamily"]);
  });
});
