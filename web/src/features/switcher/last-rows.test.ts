import { describe, expect, it } from "vitest";

import { initialRows, lastRows, REST_MS, type LastRows, type RowsEvent } from "./last-rows";

type State = LastRows<string>;
const run = (events: RowsEvent<string>[], from: State = initialRows()) =>
  events.reduce(lastRows, from);

describe("the rows on screen while somebody types", () => {
  it("shows what was found", () => {
    expect(run([{ type: "found", rows: ["a", "b"] }])).toMatchObject({
      rows: ["a", "b"],
      dimmed: false,
      nothing: false,
    });
  });

  it("keeps the last rows, dimmed, after a key that finds nothing", () => {
    const state = run([
      { type: "found", rows: ["a", "b"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1004 },
    ]);
    expect(state).toMatchObject({ rows: ["a", "b"], dimmed: true, nothing: false });
  });

  it.each([
    [REST_MS - 1, false],
    [REST_MS, true],
    [REST_MS + 500, true],
  ])("says that nothing was found %i ms after the last key: %o", (rested, nothing) => {
    const state = run([
      { type: "found", rows: ["a"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1004 },
      { type: "tick", at: 1000 + rested },
    ]);
    expect(state.nothing).toBe(nothing);
    expect(state.dimmed).toBe(true);
  });

  it("counts the rest from the last key, not from the first that found nothing", () => {
    const state = run([
      { type: "found", rows: ["a"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1004 },
      { type: "typed", at: 1200 },
      { type: "none", at: 1203 },
      { type: "tick", at: 1000 + REST_MS },
    ]);
    expect(state).toMatchObject({ rows: ["a"], dimmed: true, nothing: false });
    expect(lastRows(state, { type: "tick", at: 1200 + REST_MS }).nothing).toBe(true);
  });

  it("says it at once when the answer itself comes after the rest", () => {
    const state = run([
      { type: "found", rows: ["a"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1000 + REST_MS + 20 },
    ]);
    expect(state.nothing).toBe(true);
  });

  it("takes the sentence and the old rows away with the next key, and shows the next rows plain", () => {
    const nothing = run([
      { type: "found", rows: ["a"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1004 },
      { type: "tick", at: 2000 },
    ]);
    // The old rows do not come back for the moment until the answer: they would only flash.
    const typing = lastRows(nothing, { type: "typed", at: 2100 });
    expect(typing).toMatchObject({ rows: [], dimmed: false, nothing: false });
    const found = lastRows(typing, { type: "found", rows: ["c"] });
    expect(found).toMatchObject({ rows: ["c"], dimmed: false, nothing: false });
  });

  it("never dims an empty list that was not asked for with text", () => {
    expect(run([{ type: "found", rows: [] }])).toMatchObject({
      rows: [],
      dimmed: false,
      nothing: false,
    });
  });

  it("does not mind a tick while nothing is dimmed", () => {
    const state = run([{ type: "found", rows: ["a"] }]);
    expect(lastRows(state, { type: "tick", at: 99_999 })).toBe(state);
  });

  it("tells when to look at the clock again, and only while it waits", () => {
    const waiting = run([
      { type: "found", rows: ["a"] },
      { type: "typed", at: 1000 },
      { type: "none", at: 1004 },
    ]);
    expect(waiting.wakeAt).toBe(1000 + REST_MS);
    expect(lastRows(waiting, { type: "tick", at: 1000 + REST_MS }).wakeAt).toBeNull();
    expect(lastRows(waiting, { type: "found", rows: ["b"] }).wakeAt).toBeNull();
  });

  it("starts over when the switcher is closed", () => {
    const state = run([{ type: "found", rows: ["a"] }, { type: "closed" }]);
    expect(state).toEqual(initialRows());
  });
});
