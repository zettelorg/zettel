import { afterEach, expect, it, vi } from "vitest";

import { setClientHeight } from "../test/dom";
import { PlaceKeeper } from "./keep-place";

const ROOM = 100;

/** A text whose blocks are as high as `heights` says, in something that scrolls and shows 100 pixels of it. */
function page(heights: number[]) {
  const scroller = document.createElement("main");
  scroller.style.overflowY = "auto";
  const text = document.createElement("div");
  text.append(...heights.map(() => document.createElement("p")));
  scroller.append(text);
  document.body.append(scroller);
  const high = new Map([...text.children].map((block, n) => [block, heights[n] ?? 0]));
  const topIn = (block: Element) => {
    let top = 0 - scroller.scrollTop;
    for (const one of text.children) {
      if (one === block) break;
      top += high.get(one) ?? 0;
    }
    return top;
  };
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return new DOMRect(0, high.has(this) ? topIn(this) : 0, 10, high.get(this) ?? ROOM);
  });
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
    const rects = high.get(this) === 0 ? [] : [this.getBoundingClientRect()];
    return Object.assign(rects, { item: (at: number) => rects[at] ?? null });
  });
  const all = () => [...text.children].reduce((sum, one) => sum + (high.get(one) ?? 0), 0);
  Object.defineProperty(scroller, "scrollHeight", { get: all });
  const place = new PlaceKeeper(text);
  const block = (n: number): Element => {
    const found = text.children[n];
    if (found === undefined) throw new Error(`there is no block ${n}`);
    return found;
  };
  setClientHeight(scroller, ROOM);
  return {
    scroller,
    place,
    block,
    at: (n: number) => topIn(block(n)),
    scroll: (top: number) => scroller.scrollTo({ top }),
    /** Gives blocks another height, as one thing that happens before the next picture of the page. */
    resize: (...now: [number, number][]) => {
      for (const [n, height] of now) high.set(block(n), height);
    },
    drawn: () => setClientHeight(scroller, ROOM),
  };
}

afterEach(() => {
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

const TEN = Array.from({ length: 10 }, () => 50);

it("keeps the first block that begins in the window where it is, whatever grows or shrinks above it", () => {
  const { at, scroll, resize, drawn, place } = page(TEN);
  scroll(210);
  expect(at(5)).toBe(40);
  // The one that is cut by the edge, and one that nobody sees.
  resize([4, 90], [1, 10]);
  drawn();
  expect(at(5)).toBe(40);
  resize([4, 50], [1, 50]);
  drawn();
  expect(at(5)).toBe(40);
  place.stop();
});

it("leaves what somebody has scrolled meanwhile", () => {
  const { at, scroll, resize, drawn } = page(TEN);
  scroll(210);
  resize([0, 80]);
  scroll(220);
  expect(at(5)).toBe(30);
  drawn();
  expect(at(5)).toBe(30);
});

it("holds on to the next one when that block is gone, or is in a toggle that was closed", () => {
  const { at, block, scroll, resize, drawn } = page(TEN);
  scroll(210);
  expect(at(6)).toBe(90);
  resize([5, 0]);
  drawn();
  expect(at(6)).toBe(90);
  // By now the one before those is the first that begins in the window.
  expect(at(4)).toBe(40);
  block(4).remove();
  drawn();
  expect(at(5)).toBe(90);
});

it("moves nothing while the beginning of the text is seen, or once somebody is led elsewhere", async () => {
  const { at, place, scroll, resize, drawn } = page(TEN);
  scroll(0);
  resize([0, 80]);
  drawn();
  expect(at(0)).toBe(0);
  scroll(210);
  const before = at(6);
  resize([0, 50]);
  place.isLed();
  await Promise.resolve();
  drawn();
  expect(at(6)).toBe(before - 30);
  // Further than the window is high, with a block above that has become higher at the same time.
  resize([0, 90]);
  scroll(400);
  expect(at(8)).toBe(40);
});

it("keeps the place of somebody who has typed a letter, and nobody has scrolled since", async () => {
  const { at, place, scroll, resize, drawn, scroller } = page(TEN);
  scroll(210);
  place.isLed();
  // Also for what comes before the turn is over.
  resize([0, 80]);
  drawn();
  expect(at(5)).toBe(40);
  await Promise.resolve();
  resize([1, 80]);
  drawn();
  expect(at(5)).toBe(40);
  expect(scroller.style.getPropertyValue("overflow-anchor")).toBe("none");
});

it("leaves the place to the browser whenever it holds none itself", async () => {
  const { place, scroll, scroller } = page(TEN);
  const own = () => scroller.style.getPropertyValue("overflow-anchor");
  scroll(210);
  expect(own()).toBe("none");
  scroll(0);
  expect(own()).toBe("");
  scroll(210);
  place.isLed();
  place.stop();
  await Promise.resolve();
  expect(own()).toBe("");
});

it("keeps a block that fills the window, and not the one below it", () => {
  const { at, scroll, resize, drawn } = page([50, 50, 400, 50]);
  scroll(200);
  resize([2, 450]);
  drawn();
  expect(at(2)).toBe(-100);
  resize([0, 80]);
  drawn();
  expect(at(2)).toBe(-100);
});

it("takes it for nobody's scrolling when the page has become too short for where it was", () => {
  const { at, scroll, resize, drawn } = page(TEN);
  scroll(390);
  expect(at(8)).toBe(10);
  resize([0, 20]);
  // The browser goes to the new end by itself, and says so.
  scroll(370);
  drawn();
  expect(at(8)).toBe(10);
});
