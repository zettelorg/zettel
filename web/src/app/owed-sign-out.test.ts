import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { NoAnswer } from "@/api/errors";
import { request } from "@/api/request";
import { markSignOutOwed, signOutOwed } from "@/lib/signed-out";
import { aPerson } from "@/test/people";

import { settleSignOut, startSettlingSignOut } from "./owed-sign-out";

/**
 * The server answers every sign-out by taking the browser's cookie away, whoever it belongs to by
 * then. These tests watch the requests themselves: when each is sent, how, and when it is given up.
 */

interface Sent {
  route: string;
  init: RequestInit;
  answered: boolean;
  answer: (response: Response) => void;
}

/** A server that answers each request when the test says so. */
function server() {
  const sent: Sent[] = [];
  vi.stubGlobal("fetch", (url: string, init: RequestInit) => {
    const route = `${init.method ?? "GET"} ${new URL(url, window.location.href).pathname}`;
    return new Promise<Response>((resolve, reject) => {
      const request: Sent = {
        route,
        init,
        answered: false,
        answer: (response) => {
          request.answered = true;
          resolve(response);
        },
      };
      sent.push(request);
      init.signal?.addEventListener("abort", () => {
        reject(new DOMException("given up", "AbortError"));
      });
    });
  });
  const routes = () => sent.map(({ route }) => route);
  /** The tries that are neither answered nor given up. */
  const underWay = () =>
    sent
      .filter(({ init, answered }) => !answered && init.signal?.aborted !== true)
      .map(({ route }) => route);
  return { sent, routes, underWay };
}

const ended = () => new Response(null, { status: 204 });
const signedIn = () => Response.json(aPerson());
const LOGOUT = "POST /api/auth/logout";
const LOGIN = "POST /api/auth/login";
const signIn = () =>
  request(LOGIN, {
    body: { email: "bob@example.org", password: "tidy otter marmalade", kind: "browser" },
  });
/** Lets everything that waits for nothing but its turn go on. */
const turn = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  markSignOutOwed();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("telling the server of a sign-out", () => {
  it("is never kept alive beyond its page: its answer would act on whoever has signed in by then", async () => {
    const { sent } = server();
    const told = settleSignOut();
    await turn();
    expect(sent).toHaveLength(1);
    expect(sent[0]?.init.keepalive).not.toBe(true);
    sent[0]?.answer(ended());
    await told;
    expect(signOutOwed()).toBe(false);
  });

  it("is given up when its page goes, and the note stays for the next page", async () => {
    const { sent } = server();
    const told = settleSignOut();
    await turn();
    window.dispatchEvent(new Event("pagehide"));
    await expect(told).rejects.toBeInstanceOf(NoAnswer);
    expect(sent[0]?.init.signal?.aborted).toBe(true);
    expect(signOutOwed()).toBe(true);
  });

  it("is given up after five seconds, before another try begins", async () => {
    vi.useFakeTimers();
    const { sent, underWay } = server();
    const first = settleSignOut().catch((error: unknown) => error);
    const second = settleSignOut().catch((error: unknown) => error);
    await vi.advanceTimersByTimeAsync(4999);
    // The second waits for its turn: one request, and never two at a time.
    expect(underWay()).toEqual([LOGOUT]);
    expect(sent).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(await first).toBeInstanceOf(NoAnswer);
    expect(sent[0]?.init.signal?.aborted).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(underWay()).toEqual([LOGOUT]);
    expect(sent).toHaveLength(2);
    sent[1]?.answer(ended());
    await vi.advanceTimersByTimeAsync(0);
    expect(await second).toBeUndefined();
  });

  it("is not asked twice by a page that only goes on: one try waits or runs at a time", async () => {
    const { sent } = server();
    startSettlingSignOut();
    startSettlingSignOut();
    startSettlingSignOut();
    await turn();
    expect(sent).toHaveLength(1);
    sent[0]?.answer(new Response(null, { status: 503 }));
    await turn();
    await turn();
    // Its try has failed, and nothing was queued behind it.
    expect(sent).toHaveLength(1);
    expect(signOutOwed()).toBe(true);
  });

  it("asks nothing when another tab has told the server meanwhile", async () => {
    const { sent } = server();
    const first = settleSignOut();
    const second = settleSignOut();
    await turn();
    sent[0]?.answer(ended());
    await Promise.all([first, second]);
    expect(sent).toHaveLength(1);
  });
});

describe("a sign-in", () => {
  it("waits until no sign-out is under way, and is sent after its answer", async () => {
    const { sent, routes } = server();
    startSettlingSignOut();
    await turn();
    const bob = signIn();
    await turn();
    expect(routes()).toEqual([LOGOUT]);
    sent[0]?.answer(ended());
    await turn();
    await turn();
    expect(routes()).toEqual([LOGOUT, LOGIN]);
    sent[1]?.answer(signedIn());
    await expect(bob).resolves.toEqual(aPerson());
  });

  it("is sent only after a try that got no answer was given up", async () => {
    vi.useFakeTimers();
    const { sent, routes, underWay } = server();
    startSettlingSignOut();
    await vi.advanceTimersByTimeAsync(0);
    const bob = signIn().catch((error: unknown) => error);
    await vi.advanceTimersByTimeAsync(5000);
    // The first try is over. The sign-in tells the server itself, and waits for that answer.
    expect(sent[0]?.init.signal?.aborted).toBe(true);
    expect(routes()).toEqual([LOGOUT, LOGOUT]);
    sent[1]?.answer(ended());
    await vi.advanceTimersByTimeAsync(0);
    expect(underWay()).toEqual([LOGIN]);
    sent[2]?.answer(signedIn());
    await vi.advanceTimersByTimeAsync(0);
    expect(await bob).toEqual(aPerson());
  });

  it("keeps a sign-out from beginning while it is on its way", async () => {
    localStorage.clear();
    const { sent, routes } = server();
    const bob = signIn();
    await turn();
    expect(routes()).toEqual([LOGIN]);
    // Another page notes a sign-out and wants to tell the server.
    markSignOutOwed();
    startSettlingSignOut();
    await turn();
    expect(routes()).toEqual([LOGIN]);
    sent[0]?.answer(signedIn());
    await bob;
    await turn();
    expect(routes()).toEqual([LOGIN, LOGOUT]);
    sent[1]?.answer(ended());
    await turn();
  });
});

describe("in a browser with several tabs", () => {
  /** The browser's locks, as far as they are used: one holder of a name at a time. */
  function locks() {
    const asked: string[] = [];
    let last: Promise<unknown> = Promise.resolve();
    /** Held by another tab until the test lets go. */
    let elsewhere: Promise<void> = Promise.resolve();
    const request = (name: string, work: () => Promise<unknown>) => {
      asked.push(name);
      const next = Promise.all([last, elsewhere]).then(work, work);
      last = next.catch(() => undefined);
      return next;
    };
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { locks: { request } }));
    return {
      asked,
      heldElsewhere: () => {
        let letGo: () => void = () => undefined;
        elsewhere = new Promise<void>((resolve) => {
          letGo = resolve;
        });
        return () => {
          letGo();
        };
      },
    };
  }

  it("sends neither a sign-out nor a sign-in while another tab's sign-out is under way", async () => {
    const { asked, heldElsewhere } = locks();
    const { sent, routes } = server();
    const letGo = heldElsewhere();
    startSettlingSignOut();
    const bob = signIn();
    await turn();
    expect(asked).toEqual(["zettel:sign-out", "zettel:sign-out"]);
    expect(routes()).toEqual([]);

    // The other tab's try is over, and it was answered: there is nothing left to tell.
    localStorage.clear();
    letGo();
    await turn();
    await turn();
    expect(routes()).toEqual([LOGIN]);
    sent[0]?.answer(signedIn());
    await expect(bob).resolves.toEqual(aPerson());
  });
});
