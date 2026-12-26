import { describe, expect, it } from "vitest";

import type { EditRefusal } from "@/api/types";

import {
  BUDGET_WAIT,
  CLOSES,
  initial,
  step,
  type Effect,
  type Event,
  type PageAnswer,
  type Phase,
  type State,
} from "./machine";

const files = import.meta.glob<{ closes: { name: string; code: number; after: string }[] }>(
  "../contract/generated/frames.json",
  { eager: true, import: "default" },
);
const closes = Object.values(files)[0]?.closes ?? [];

const REFUSALS: readonly EditRefusal[] = [
  "not_allowed",
  "update_too_large",
  "document_full",
  "invalid",
  "paused",
];

const PHASES: readonly Phase[] = [
  { is: "connecting" },
  { is: "joining" },
  { is: "live", writing: { is: "open" } },
  ...REFUSALS.map((reason): Phase => ({ is: "live", writing: { is: "refused", reason } })),
  { is: "offline", waiting: "retry" },
  { is: "offline", waiting: "sign_in" },
  { is: "offline", waiting: "answer" },
  { is: "stopped", why: "invalid" },
  { is: "stopped", why: "gone" },
];

const ANSWERS: readonly PageAnswer[] = ["there", "signed_out", "missing", "damaged", "unknown"];
/** Every code of ours, and some that say nothing. */
const CODES = [...Object.keys(CLOSES).map(Number), 1000, 1005, 1006, 1011, 4999];

const EVENTS: readonly Event[] = [
  { type: "opened" },
  { type: "ready" },
  ...REFUSALS.map((reason): Event => ({ type: "refused", reason })),
  { type: "restored" },
  { type: "unusable" },
  ...CODES.flatMap((code): Event[] => [
    { type: "closed", code, held: false },
    { type: "closed", code, held: true },
  ]),
  { type: "lost" },
  { type: "retry" },
  { type: "wake" },
  { type: "signed_in" },
  ...ANSWERS.map((answer): Event => ({ type: "answered", answer })),
];

const STATES: readonly State[] = PHASES.flatMap((phase) =>
  [0, 1, 3].flatMap((failures) => [0, 1].map((unexplained) => ({ phase, failures, unexplained }))),
);

const names = (effects: readonly Effect[]) => effects.map((effect) => effect.do);
const at = (phase: Phase, more: Partial<State> = {}): State => ({ ...initial, phase, ...more });
const live: Phase = { is: "live", writing: { is: "open" } };
const close = (code: number, held = false): Event => ({ type: "closed", code, held });
const some = { unsent: true };
const none = { unsent: false };

/** Every way through the machine in one step: each state, each event, with and without unsent changes. */
const ways = STATES.flatMap((state) =>
  EVENTS.flatMap((event) => [some, none].map((having) => ({ state, event, having }))),
);

describe("every way through", () => {
  it("is a few thousand, with every close code among them", () => {
    expect(ways.length).toBeGreaterThan(5000);
    expect(closes.map(({ code }) => code).sort()).toEqual(Object.keys(CLOSES).map(Number).sort());
  });

  it("never gives a document with unsent changes up before they were offered", () => {
    const wrong = ways.filter(({ state, event, having }) => {
      const done = names(step(state, event, having).effects);
      const givenUp = done.findIndex((name) => name === "fresh" || name === "hide");
      const offered = done.indexOf("offer");
      return having.unsent && givenUp !== -1 && (offered === -1 || offered > givenUp);
    });
    expect(wrong).toEqual([]);
  });

  it("offers nothing when nothing is unsent, but all of a page that was restored", () => {
    const wrong = ways.filter(({ state, event, having }) => {
      const offers = step(state, event, having).effects.filter((effect) => effect.do === "offer");
      const isRestored = event.type === "restored" && offers.every(({ why }) => why === "restored");
      return !having.unsent && offers.length > 0 && !isRestored;
    });
    expect(wrong).toEqual([]);
  });

  it("offers before it asks anybody to sign in, and never after", () => {
    const wrong = ways.filter(({ state, event, having }) => {
      const done = names(step(state, event, having).effects);
      const asked = done.indexOf("sign_in");
      return asked !== -1 && done.lastIndexOf("offer") > asked;
    });
    expect(wrong).toEqual([]);
    const asking = ways.filter(({ state, event, having }) =>
      names(step(state, event, having).effects).includes("sign_in"),
    );
    expect(asking.length).toBeGreaterThan(0);
    for (const { state, event, having } of asking) {
      const done = names(step(state, event, having).effects);
      expect(done.includes("offer")).toBe(having.unsent);
    }
  });

  it("sends changes only when the server has said ready, and joins only on a socket that opened", () => {
    for (const { state, event, having } of ways) {
      const done = names(step(state, event, having).effects);
      if (done.includes("send")) expect([state.phase.is, event.type]).toEqual(["joining", "ready"]);
      if (done.includes("join"))
        expect([state.phase.is, event.type]).toEqual(["connecting", "opened"]);
    }
  });

  it("does nothing more once it has stopped", () => {
    for (const { state, event, having } of ways) {
      if (state.phase.is !== "stopped") continue;
      expect(step(state, event, having)).toEqual({ state, effects: [] });
    }
  });

  it("opens no second socket next to one that is open, and none without closing a broken one", () => {
    for (const { state, event, having } of ways) {
      const done = names(step(state, event, having).effects);
      const hasSocket = ["connecting", "joining", "live"].includes(state.phase.is);
      const closedIt = event.type === "closed" || done.includes("disconnect");
      if (done.includes("connect") && hasSocket) expect(closedIt).toBe(true);
    }
  });
});

describe("joining", () => {
  it("sends the Join when the socket is open, and nothing else", () => {
    const { state, effects } = step(initial, { type: "opened" }, some);
    expect(state.phase).toEqual({ is: "joining" });
    expect(effects).toEqual([{ do: "join" }]);
  });

  it("sends what is unsent only after ready", () => {
    const { state, effects } = step(at({ is: "joining" }), { type: "ready" }, some);
    expect(state.phase).toEqual(live);
    expect(effects).toEqual([{ do: "send" }]);
  });

  it("offers the whole page of a restored server and starts with a fresh document", () => {
    const { state, effects } = step(at({ is: "joining" }), { type: "restored" }, none);
    expect(effects).toEqual([
      { do: "offer", why: "restored" },
      { do: "disconnect" },
      { do: "fresh" },
      { do: "connect" },
    ]);
    expect(state.phase).toEqual({ is: "connecting" });
  });

  it("asks for the page when its socket closed twice before ready without a reason", () => {
    const first = step(initial, close(1006), none);
    expect(names(first.effects)).toEqual(["wait"]);
    const again = step(first.state, { type: "retry" }, none);
    const second = step(again.state, close(1006), none);
    expect(second.effects).toEqual([{ do: "ask" }]);
    expect(second.state.phase).toEqual({ is: "offline", waiting: "answer" });
  });

  it("does not ask when the socket had been ready", () => {
    const { effects, state } = step(at(live, { unexplained: 1 }), close(1006), none);
    expect(names(effects)).toEqual(["wait"]);
    expect(state.unexplained).toBe(0);
  });

  it.each([
    ["there", ["wait"], { is: "offline", waiting: "retry" }],
    ["unknown", ["wait"], { is: "offline", waiting: "retry" }],
    ["signed_out", ["offer", "sign_in"], { is: "offline", waiting: "sign_in" }],
    ["missing", ["offer", "hide"], { is: "stopped", why: "gone" }],
    ["damaged", ["offer"], { is: "stopped", why: "unreadable" }],
  ] as const)("does what the answer says: %s", (answer, done, phase) => {
    const asked = at({ is: "offline", waiting: "answer" });
    const { state, effects } = step(asked, { type: "answered", answer }, some);
    expect(names(effects)).toEqual(done);
    expect(state.phase).toEqual(phase);
  });
});

describe("a close code", () => {
  it.each(closes)("$code ($name) leads where the server expects: $after", ({ code, after }) => {
    const { state, effects } = step(at(live), close(code), none);
    const done = names(effects);
    const led = done.includes("fresh")
      ? "start_fresh"
      : state.phase.is === "stopped" || done.includes("sign_in")
        ? "stop"
        : "reconnect";
    expect(led).toBe(after);
  });

  it("1001: tries again after a wait", () => {
    const { state, effects } = step(at(live), close(1001), some);
    expect(effects).toEqual([{ do: "wait", failures: 0, atLeast: 0 }]);
    expect(state.phase).toEqual({ is: "offline", waiting: "retry" });
  });

  it("1012: tries again at once the first time, and after a wait from then on", () => {
    const first = step(at(live), close(1012), some);
    expect(first.effects).toEqual([{ do: "connect" }]);
    const second = step({ ...first.state, phase: live }, close(1012), some);
    expect(second.effects).toEqual([{ do: "wait", failures: 1, atLeast: 0 }]);
  });

  it("1013: waits as usual, and half a minute when a budget is used up", () => {
    expect(step(at(live), close(1013), some).effects).toEqual([
      { do: "wait", failures: 0, atLeast: 0 },
    ]);
    const paused: Phase = { is: "live", writing: { is: "refused", reason: "paused" } };
    expect(step(at(paused), close(1013), some).effects).toEqual([
      { do: "wait", failures: 0, atLeast: BUDGET_WAIT },
    ]);
  });

  it("4400: stops, with the offer", () => {
    const { state, effects } = step(at(live), close(4400), some);
    expect(effects).toEqual([{ do: "offer", why: "invalid" }]);
    expect(state.phase).toEqual({ is: "stopped", why: "invalid" });
    expect(step(at(live), close(4400), none).effects).toEqual([]);
  });

  it("4401: keeps the page, offers, and only then asks to sign in", () => {
    const { state, effects } = step(at(live), close(4401), some);
    expect(effects).toEqual([{ do: "offer", why: "signed_out" }, { do: "sign_in" }]);
    expect(state.phase).toEqual({ is: "offline", waiting: "sign_in" });
    expect(step(at(live), close(4401), none).effects).toEqual([{ do: "sign_in" }]);
    // The same person is back.
    expect(step(state, { type: "signed_in" }, some).effects).toEqual([{ do: "connect" }]);
  });

  it.each([
    [4403, "forbidden"],
    [4404, "gone"],
  ] as const)("%i: offers what is unsent, then hides the page", (code, why) => {
    const { state, effects } = step(at(live), close(code), some);
    expect(effects).toEqual([{ do: "offer", why }, { do: "hide" }]);
    expect(state.phase).toEqual({ is: "stopped", why });
    expect(step(at(live), close(code), none).effects).toEqual([{ do: "hide" }]);
  });

  it.each([
    [4409, "id_taken"],
    [4412, "started_over"],
  ] as const)("%i: a fresh document, unseen without unsent changes", (code, why) => {
    const unseen = step(at(live), close(code), none);
    expect(unseen.effects).toEqual([{ do: "fresh" }, { do: "connect" }]);
    expect(step(at(live), close(code), some).effects).toEqual([
      { do: "offer", why },
      { do: "fresh" },
      { do: "connect" },
    ]);
    // A server that says it again and again is not asked without a pause.
    const repeated = step({ ...unseen.state, phase: { is: "joining" } }, close(code), none);
    expect(names(repeated.effects)).toEqual(["fresh", "wait"]);
  });

  it("4410: offers, and stops for the recovery", () => {
    const { state, effects } = step(at(live), close(4410), some);
    expect(effects).toEqual([{ do: "offer", why: "unreadable" }]);
    expect(state.phase).toEqual({ is: "stopped", why: "unreadable" });
  });

  it("4413 and 4400: stop with the reason that was said before", () => {
    const told = (reason: EditRefusal): Phase => ({
      is: "live",
      writing: { is: "refused", reason },
    });
    expect(step(at(live), close(4413), none).state.phase).toEqual({
      is: "stopped",
      why: "too_large",
    });
    expect(step(at(told("update_too_large")), close(4413), none).state.phase).toEqual({
      is: "stopped",
      why: "update_too_large",
    });
    expect(step(at(told("document_full")), close(4400), none).state.phase).toEqual({
      is: "stopped",
      why: "document_full",
    });
    expect(step(at(told("invalid")), close(4400), none).state.phase).toEqual({
      is: "stopped",
      why: "invalid",
    });
  });

  it("4426: offers, and stops for a reload", () => {
    const { state, effects } = step(at(live), close(4426), some);
    expect(effects).toEqual([{ do: "offer", why: "other_schema" }]);
    expect(state.phase).toEqual({ is: "stopped", why: "other_schema" });
  });

  it("is ignored when it comes for a socket that is gone already", () => {
    const waiting = at({ is: "offline", waiting: "retry" }, { failures: 2 });
    expect(step(waiting, close(4404), some)).toEqual({ state: waiting, effects: [] });
  });
});

describe("a refusal", () => {
  it.each(["not_allowed", "paused"] as const)(
    "%s: the socket stays, and the changes are offered",
    (reason) => {
      const { state, effects } = step(at(live), { type: "refused", reason }, some);
      expect(effects).toEqual([{ do: "offer", why: "refused" }]);
      expect(state.phase).toEqual({ is: "live", writing: { is: "refused", reason } });
    },
  );

  it.each(["invalid", "update_too_large", "document_full"] as const)(
    "%s: the close that follows offers",
    (reason) => {
      expect(step(at(live), { type: "refused", reason }, some).effects).toEqual([]);
    },
  );
});

describe("trying again", () => {
  it("counts the failures in a row, and forgets them after a connection that held", () => {
    let state = at(live);
    const waits: Effect[] = [];
    for (let n = 0; n < 3; n += 1) {
      const next = step({ ...state, phase: live }, close(1001), none);
      waits.push(...next.effects);
      state = next.state;
    }
    expect(waits).toEqual([
      { do: "wait", failures: 0, atLeast: 0 },
      { do: "wait", failures: 1, atLeast: 0 },
      { do: "wait", failures: 2, atLeast: 0 },
    ]);
    const held = step({ ...state, phase: live }, close(1001, true), none);
    expect(held.effects).toEqual([{ do: "wait", failures: 0, atLeast: 0 }]);
  });

  it("connects when the wait is over, or sooner when the network is back", () => {
    const waiting = at({ is: "offline", waiting: "retry" });
    for (const type of ["retry", "wake"] as const) {
      const { state, effects } = step(waiting, { type }, none);
      expect(effects).toEqual([{ do: "connect" }]);
      expect(state.phase).toEqual({ is: "connecting" });
    }
  });

  it("does not connect because of the network while it waits for a person", () => {
    const waiting = at({ is: "offline", waiting: "sign_in" });
    expect(step(waiting, { type: "wake" }, none).effects).toEqual([]);
    expect(step(waiting, { type: "retry" }, none).effects).toEqual([]);
  });

  it("closes a socket that went silent, and counts that as a failure", () => {
    const { state, effects } = step(at(live), { type: "lost" }, some);
    expect(effects).toEqual([{ do: "disconnect" }, { do: "wait", failures: 0, atLeast: 0 }]);
    expect(state.failures).toBe(1);
  });

  it("gives a document up that the server can never take changes of", () => {
    expect(step(at(live), { type: "unusable" }, none).effects).toEqual([
      { do: "disconnect" },
      { do: "fresh" },
      { do: "connect" },
    ]);
    expect(names(step(at(live), { type: "unusable" }, some).effects)).toEqual([
      "offer",
      "disconnect",
      "fresh",
      "connect",
    ]);
  });
});
