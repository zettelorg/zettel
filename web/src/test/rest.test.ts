import { describe, expect, it } from "vitest";

import { heldTimers, pause, restTimers, settle } from "./rest";

import { request } from "../api/request";
import { fetched } from "../lib/fetched-code";
import { mockApi, takeUnmockedCalls } from "./api-mock";
import { deferred } from "./deferred";

/**
 * What a test leaves behind here is due a second after it was set. That is far longer than a test
 * takes to end, also on a busy machine, so none of it can run before it is cleared.
 */
const DUE = 1000;

/** Longer than that: time for anything that was left behind to show itself. */
const later = (ms = DUE + 300) => new Promise((resolve) => setTimeout(resolve, ms));

/** What one test leaves for the next to find. The tests of a group run in order. */
const left: { timers: number; requests: string[]; outcomes: string[]; code: string[] } = {
  timers: 0,
  requests: [],
  outcomes: [],
  code: [],
};

describe("a timer that a test leaves behind", () => {
  it("is set by this test, which ends before it is due", () => {
    setTimeout(() => (left.timers += 1), DUE);
    setInterval(() => (left.timers += 1), DUE);
    // As the router does while a page loads: it reaches for the window when it is due.
    setTimeout(() => window.document.title.length, DUE);
    expect(left.timers).toBe(0);
  });

  it("never runs: not in the next test, and not after the last one", async () => {
    await later();
    expect(left.timers).toBe(0);
  });
});

describe("a timer that has run or was cleared", () => {
  it("is forgotten, with all that its callback holds", async () => {
    const before = heldTimers();
    const said: string[] = [];
    setTimeout((word: string) => said.push(word), 0, "ran");
    const cleared = setTimeout(() => said.push("cleared"), 0);
    expect(heldTimers()).toBe(before + 2);
    clearTimeout(cleared);
    expect(heldTimers()).toBe(before + 1);
    await pause(20);
    expect(said).toEqual(["ran"]);
    expect(heldTimers()).toBe(before);
  });
});

describe("a timer that is set between two tests", () => {
  it("never runs, and those of a test do again", async () => {
    let between = false;
    let within = false;
    restTimers(true);
    setTimeout(() => (between = true), 0);
    clearInterval(setInterval(() => (between = true), 0));
    restTimers(false);
    setTimeout(() => (within = true), 0);
    await pause(20);
    expect({ between, within }).toEqual({ between: false, within: true });
  });
});

describe("a request that a test leaves behind", () => {
  it("is still waiting for its answer when this test ends, and has more to ask afterwards", async () => {
    const never = deferred();
    const api = mockApi({
      "GET /api/session": async () => {
        await never.promise;
        return { state: "anonymous" };
      },
      "GET /api/auth/methods": () => {
        left.requests.push("asked the server of the test that made it");
        return { password: "everyone", new_accounts: "invited", providers: [], redirect_to: null };
      },
    });
    // Code that goes on asking whatever becomes of its first question, as a retry does.
    const ask = () => request("GET /api/auth/methods", {});
    void request("GET /api/session", {})
      .then(ask, ask)
      .then(
        () => left.outcomes.push("answered"),
        () => left.outcomes.push("refused"),
      );
    // And code that asks later by itself.
    setTimeout(() => void ask().catch(() => left.outcomes.push("late and refused")), DUE);
    await later(5);
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("does not reach the next test: the one waiting was let go, and what followed was refused", async () => {
    const api = mockApi({
      "GET /api/auth/methods": () => {
        left.requests.push("asked the server of the next test");
        return { password: "everyone", new_accounts: "invited", providers: [], redirect_to: null };
      },
    });
    await later();
    expect(api.calls("GET /api/auth/methods")).toEqual([]);
    expect(left.requests).toEqual([]);
    // Over before the first test had ended, and without a word: no failure of either test.
    expect(left.outcomes).toEqual(["refused"]);
  });
});

describe("the code of a screen that a test has asked for", () => {
  it("is not there yet when this test ends", () => {
    // Far longer than a test takes to end otherwise.
    const screen = fetched(() => pause(300).then(() => left.code.push("arrived")));
    void screen();
    expect(left.code).toEqual([]);
  });

  it("has arrived before the next test begins: the end of the first one waited for it", () => {
    expect(left.code).toEqual(["arrived"]);
  });
});

describe("a request that no handler expects", () => {
  it("names the test that made it", async () => {
    mockApi({});
    await expect(request("GET /api/session", {})).rejects.toThrow("GET /api/session");
    expect(takeUnmockedCalls()).toEqual([
      "GET /api/session, asked by: a request that no handler expects > names the test that made it",
    ]);
  });

  it("is refused also in a test that plays no server at all", async () => {
    await expect(request("GET /api/session", {})).rejects.toThrow("GET /api/session");
    expect(takeUnmockedCalls()).toHaveLength(1);
  });
});

describe("what a test has set off, when it waits for that to come to rest", () => {
  /** So many turns of the event loop in which nothing is seen to move. */
  const unseen = async (turns: number) => {
    for (let turn = 0; turn < turns; turn += 1) await pause(0);
  };

  it("is followed through timers of no length, however many come one after the other", async () => {
    let arrived = false;
    const pass = (left: number) => {
      if (left === 0) arrived = true;
      else setTimeout(pass, 0, left - 1);
    };
    pass(60);
    await settle();
    expect(arrived).toBe(true);
  });

  it("is followed from one request to the next, with turns between them in which nothing shows", async () => {
    const api = mockApi({ "GET /api/session": () => ({ state: "anonymous" }) });
    const ask = async (left: number): Promise<void> => {
      await request("GET /api/session", {});
      await unseen(5);
      if (left > 1) await ask(left - 1);
    };
    void ask(8);
    await settle();
    expect(api.calls("GET /api/session")).toHaveLength(8);
  });

  it("is followed through code that is still being fetched, which shows nothing until it is there", async () => {
    let arrived = false;
    const code = fetched(() => unseen(40));
    void code().then(() => {
      arrived = true;
    });
    await settle();
    expect(arrived).toBe(true);
  });

  it("is followed to what the page draws last", async () => {
    const drawn = document.createElement("p");
    document.body.append(drawn);
    const draw = async (left: number): Promise<void> => {
      drawn.textContent = `${left} to go`;
      await unseen(5);
      if (left > 0) await draw(left - 1);
    };
    void draw(8);
    await settle();
    expect(drawn).toHaveTextContent("0 to go");
  });

  it("leaves a timer of some length alone", async () => {
    let ran = false;
    setTimeout(() => (ran = true), DUE);
    await settle();
    expect(ran).toBe(false);
  });

  it("is given up when it never comes to rest, with what moved last", async () => {
    let going = true;
    const again = () => {
      if (going) setTimeout(again, 0);
    };
    again();
    await expect(settle()).rejects.toThrow(
      /^it did not come to rest in 1000 turns\. Seen last: a timer of no length waits$/,
    );
    going = false;
  });
});
