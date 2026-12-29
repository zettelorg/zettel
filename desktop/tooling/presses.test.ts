/**
 * A press has two witnesses, the main process and the script before the page, and each has code of its
 * own. This goes over every way to press in the one table of them, and asks both.
 */
import { describe, expect, it } from "vitest";

import { isPress } from "../src/main/inputs.ts";
import { pressedOn, type Pressing } from "../src/preload/presses.ts";
import { HEARD, WAYS, type Heard, type Way } from "../src/shared/presses.ts";

const ROWS: readonly (readonly [string, Way])[] = Object.entries(WAYS);

/** The event of a document that a way to press is heard as, as the browser makes it. */
function eventOf(heard: Heard): Pressing {
  const event = { isTrusted: true, type: heard.event, composedPath: () => [] };
  return heard.event === "keydown"
    ? { ...event, key: "Enter" }
    : { ...event, button: 0, pointerType: heard.pointer };
}

describe("each way to press something", () => {
  it.each(ROWS)("%s: the main process counts each input that tells of it", (_name, way) => {
    for (const type of way.seen) expect(isPress({ type, repeated: false })).toBe(true);
  });

  it.each(ROWS)("%s: the page listens for it, and says that it was pressed", (_name, way) => {
    expect(HEARD).toContain(way.heard.event);
    expect(pressedOn(eventOf(way.heard))).toEqual({ link: null });
  });
});
