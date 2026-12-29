import { describe, expect, it } from "vitest";

import { HEARD, isHeard, isSeen, isTakenBack, TAKEN_BACK, WAYS, type Way } from "./presses.ts";

const ROWS: readonly (readonly [string, Way])[] = Object.entries(WAYS);

describe("the ways to press something", () => {
  it("are the mouse, a finger, a pen and a key", () => {
    expect(Object.keys(WAYS)).toEqual(["mouse", "finger", "pen", "key"]);
  });

  it.each(ROWS)("%s: is seen by each of its inputs, and heard as its event", (_name, way) => {
    for (const type of way.seen) expect(isSeen(type)).toBe(true);
    const { heard } = way;
    expect(isHeard(heard.event, heard.event === "keydown" ? undefined : heard.pointer)).toBe(true);
  });

  it("are heard as two events of a document, and a third takes a pointer's press back", () => {
    expect(HEARD).toEqual(["pointerdown", "pointercancel", "keydown"]);
    expect(TAKEN_BACK).toEqual({ pointerdown: "pointercancel", keydown: null });
  });

  it.each(ROWS)("%s: its press is taken back by the event of its row, if by any", (_name, way) => {
    const { heard } = way;
    if (heard.event === "keydown") {
      expect(isTakenBack("keydown", undefined)).toBe(false);
      return;
    }
    expect(isTakenBack("pointercancel", heard.pointer)).toBe(true);
    // The press itself takes nothing back.
    expect(isTakenBack(heard.event, heard.pointer)).toBe(false);
  });

  it.each<[string, string | undefined]>([
    ["pointercancel", "wand"],
    ["pointercancel", undefined],
    ["pointerup", "touch"],
    ["pointerleave", "mouse"],
    ["touchcancel", undefined],
    ["keyup", undefined],
  ])("have no press taken back by %s of %s", (event, pointer) => {
    expect(isTakenBack(event, pointer)).toBe(false);
  });

  it.each([
    "mouseUp",
    "mouseMove",
    "mouseEnter",
    "mouseLeave",
    "mouseWheel",
    "keyUp",
    "char",
    "touchEnd",
    "touchMove",
    // What the browser makes of a finger once it is lifted: the page heard of the finger long before.
    "gestureTapDown",
    "gestureTap",
    "gestureScrollBegin",
    "",
  ])("are not %s, as the main process sees it", (type) => {
    expect(isSeen(type)).toBe(false);
  });

  it.each<[string, string | undefined]>([
    ["pointerup", "mouse"],
    ["click", undefined],
    ["keyup", undefined],
    ["touchstart", undefined],
    // A pointer of a kind that no row has.
    ["pointerdown", "wand"],
    ["pointerdown", undefined],
  ])("are not %s of %s, as a page hears it", (event, pointer) => {
    expect(isHeard(event, pointer)).toBe(false);
  });
});
