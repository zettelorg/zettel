/**
 * A press has two witnesses, the main process and the script before the page, and each has code of its
 * own. This goes over every way to press in the one table of them, and asks both: for the press, and for
 * what takes it back.
 */
import { describe, expect, it } from "vitest";

import { Inputs, isPress } from "../src/main/inputs.ts";
import { pressedOn, takenBackOn, type Pressing } from "../src/preload/presses.ts";
import { ExternalLink } from "../src/shared/links.ts";
import { HEARD, TAKEN_BACK, WAYS, type Heard, type Way } from "../src/shared/presses.ts";

const ROWS: readonly (readonly [string, Way])[] = Object.entries(WAYS);

/** An event of a document for a way to press, as the browser makes it: the press, or another of its kind. */
function eventOf(heard: Heard, type: string = heard.event): Pressing {
  const event = { isTrusted: true, type, composedPath: () => [] };
  return heard.event === "keydown"
    ? { ...event, key: "Enter" }
    : { ...event, button: 0, pointerType: heard.pointer };
}

/** Whether a new window still opens at the link of a press, once the page has said what `event` says. */
function linkIsLeft(event: Pressing): boolean {
  const link = ExternalLink.read("https://example.org/pressed");
  if (link === null) throw new Error("no link");
  const inputs = new Inputs();
  inputs.saw();
  inputs.onPage(link);
  if (takenBackOn(event)) inputs.tookBack();
  return inputs.lets(link, "unknown");
}

describe("each way to press something", () => {
  it.each(ROWS)("%s: the main process counts each input that tells of it", (_name, way) => {
    for (const type of way.seen) expect(isPress({ type, repeated: false })).toBe(true);
  });

  it.each(ROWS)("%s: the page listens for it, and says that it was pressed", (_name, way) => {
    expect(HEARD).toContain(way.heard.event);
    expect(pressedOn(eventOf(way.heard))).toEqual({ link: null });
    expect(linkIsLeft(eventOf(way.heard))).toBe(true);
  });

  it.each(ROWS)(
    "%s: what takes its press back is heard by the page, and the main process forgets the link",
    (_name, way) => {
      const back = TAKEN_BACK[way.heard.event];
      // A key is not taken back: the row has no event for that, and a pointer's event is none of its own.
      if (back === null) {
        expect(linkIsLeft(eventOf(way.heard, TAKEN_BACK.pointerdown))).toBe(true);
        return;
      }
      expect(HEARD).toContain(back);
      expect(takenBackOn(eventOf(way.heard, back))).toBe(true);
      expect(linkIsLeft(eventOf(way.heard, back))).toBe(false);
    },
  );
});
