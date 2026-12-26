import { describe, expect, it } from "vitest";

import { step, type Effect } from "./machine";
import { at, close, live, names, none, some } from "./testing/machine";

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

describe("a socket that was refused and is closed to come back", () => {
  it.each(["not_allowed", "paused"] as const)(
    "%s: joins again at once, however often that has happened",
    (reason) => {
      const refused = at(
        { is: "live", writing: { is: "refused", reason } },
        { flaps: 5, failures: 0 },
      );
      const { state, effects } = step(refused, close(1012), some);
      expect(effects).toEqual([{ do: "connect" }]);
      expect(state).toMatchObject({ phase: { is: "connecting" }, flaps: 5, failures: 0 });
    },
  );

  it("waits as any other when the socket was not refused", () => {
    const flapping = at(live, { flaps: 5 });
    expect(step(flapping, close(1012), some).effects).toEqual([
      { do: "wait", failures: 5, atLeast: 0 },
    ]);
  });
});

describe("trying again", () => {
  it("counts the tries in a row that never got to ready, and forgets them once one did", () => {
    let state = at({ is: "connecting" });
    const waits: Effect[] = [];
    for (let n = 0; n < 3; n += 1) {
      const next = step({ ...state, phase: { is: "connecting" } }, close(1001), none);
      waits.push(...next.effects);
      state = next.state;
    }
    expect(waits).toEqual([
      { do: "wait", failures: 0, atLeast: 0 },
      { do: "wait", failures: 1, atLeast: 0 },
      { do: "wait", failures: 2, atLeast: 0 },
    ]);
    const opened = step({ ...state, phase: { is: "connecting" } }, { type: "opened" }, none);
    const ready = step(opened.state, { type: "ready" }, none);
    expect(step(ready.state, close(1001), none).effects).toEqual([
      { do: "wait", failures: 0, atLeast: 0 },
    ]);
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
