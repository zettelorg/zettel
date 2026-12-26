import { describe, expect, it } from "vitest";

import { closePagesAfterEach, openPage, shown } from "../testing";
import {
  dragAbove,
  dropAbove,
  grab,
  layOutForEach,
  LEFT,
  LEVEL,
  line,
  RIGHT,
  zoneOf,
} from "./testing";

closePagesAfterEach();
layOutForEach();

/** Where the line is drawn, and from which side. */
function lineBox(): { left: number; width: number; dir: string } {
  const drawn = document.querySelector<HTMLElement>("[data-drop-line]");
  if (!drawn) throw new Error("No line is drawn");
  const { left, width } = drawn.style;
  return { left: Number.parseFloat(left), width: Number.parseFloat(width), dir: drawn.dir };
}

describe("where dragged blocks may be let go", () => {
  /** As far left of the text as the grip stands, and as far as nobody means the page any more. */
  const AT_GRIP = LEFT - 30;
  const FAR = LEFT - 200;

  it("is beside the text too: a block taken straight down by its grip lands where the line is", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    expect(zoneOf(page).hidden).toBe(true);
    await grab(page, 1);
    expect(zoneOf(page).hidden).toBe(false);
    await dragAbove(page, 4, AT_GRIP);
    expect(lineBox()).toEqual({ left: LEFT, width: RIGHT - LEFT, dir: "ltr" });
    dropAbove(page, 4, AT_GRIP);
    expect(shown(page)).toEqual(["a", "c", "d", "b"]);
    expect(zoneOf(page).hidden).toBe(true);
  });

  it("is nowhere else: far from the text there is no line, and a block let go there stays", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    await grab(page, 1);
    await dragAbove(page, 4, AT_GRIP);
    expect(line()).not.toBeNull();
    await dragAbove(page, 4, FAR);
    expect(line()).toBeNull();
    dropAbove(page, 4, FAR);
    expect(shown(page)).toEqual(["a", "b", "c", "d"]);
    await dragAbove(page, 4, RIGHT + 200);
    expect(line()).toBeNull();
  });

  it("is as deep as the pointer is far from the start of the text", async () => {
    const page = openPage(["a", "b", "c", "d"]);
    await grab(page, 3);
    await dragAbove(page, 1, LEFT + LEVEL + 1);
    expect(lineBox()).toEqual({ left: LEFT + LEVEL, width: RIGHT - LEFT - LEVEL, dir: "ltr" });
    dropAbove(page, 1, LEFT + LEVEL + 1);
    expect(shown(page)).toEqual(["a", ">d", "b", "c"]);
  });

  it("is measured, and drawn, from the right for blocks that are written from the right", async () => {
    const page = openPage(["واحد", "اثنان", "ثلاثة", "أربعة"]);
    for (const block of page.editor.view.dom.querySelectorAll<HTMLElement>(".blk")) {
      block.style.direction = "rtl";
    }
    await grab(page, 3);
    // At the beginning of the lines, which is their right end: as shallow as can be.
    await dragAbove(page, 1, RIGHT - 1);
    expect(lineBox()).toEqual({ left: LEFT, width: RIGHT - LEFT, dir: "rtl" });
    // One level in from the right is one level deep.
    await dragAbove(page, 1, RIGHT - LEVEL - 1);
    expect(lineBox()).toEqual({ left: LEFT, width: RIGHT - LEFT - LEVEL, dir: "rtl" });
    await dragAbove(page, 1, RIGHT - 1);
    dropAbove(page, 1, RIGHT - 1);
    expect(shown(page)).toEqual(["واحد", "أربعة", "اثنان", "ثلاثة"]);
  });
});
