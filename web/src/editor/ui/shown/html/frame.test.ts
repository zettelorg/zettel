import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { stopFrames } from "../../format/testing";
import { lastFrame, ready, says, strays, stubLines } from "../testing";
import { Frame, type FrameNews, MOST_SAID, MOST_STRAYS } from "./frame";
import { readSaid } from "./said";

const source = { html: "<p>a", runs: true, libraries: ["lib"] };

let news: FrameNews[] = [];
let frame: Frame;
let screen_: ReturnType<typeof stopFrames>;

const open = (what = source) => {
  const room = document.createElement("div");
  document.body.append(room);
  return new Frame(room, what, (one) => news.push(one));
};

beforeEach(() => {
  stubLines();
  screen_ = stopFrames();
  news = [];
  frame = open();
});
afterEach(() => frame.close());

describe("the frame that a source is shown in", () => {
  it("may run scripts and nothing else, and has nothing of the source in its address", () => {
    const { element } = frame;
    expect(element.getAttribute("sandbox")).toBe("allow-scripts");
    expect(element.getAttribute("src")).toBe("/sandbox/html");
    expect(element.getAttribute("allow")).toBeNull();
    expect(element.srcdoc).toBe("");
    const still = open({ ...source, runs: false });
    expect(still.element.getAttribute("src")).toBe("/sandbox/still");
    expect(still.element.getAttribute("sandbox")).toBe("allow-scripts");
    still.close();
  });

  it("is given the source once, with a line of its own", () => {
    expect(ready(lastFrame()).source).toEqual(source);
    const again = vi.spyOn(lastFrame().contentWindow ?? window, "postMessage");
    strays(lastFrame(), { is: "ready" });
    expect(again).not.toHaveBeenCalled();
  });

  it("is believed only on that line", () => {
    ready(lastFrame());
    for (const data of [
      { is: "drawn", hasScript: true },
      { is: "leave" },
      { is: "height", height: 9 },
    ]) {
      strays(lastFrame(), data);
    }
    screen_.next();
    expect(news).toEqual([]);
    says(lastFrame(), { is: "drawn", hasScript: true });
    expect(news).toEqual([{ is: "drawn", waits: true }]);
  });

  // The one place where it is decided what a frame may say: three small things, and each exactly.
  it("can say three things on it, and nothing beside them", () => {
    const ours = [
      { is: "drawn", hasScript: false },
      { is: "height", height: 9.5 },
      { is: "leave" },
    ];
    for (const said of ours) expect(readSaid(said)).toEqual(said);
    for (const data of [
      null,
      undefined,
      "drawn",
      7,
      [],
      {},
      { is: "ended", why: "greedy" },
      { is: "toString" },
      { is: "drawn" },
      { is: "drawn", hasScript: 1 },
      { is: "height" },
      { is: "height", height: "9" },
      { is: "height", height: Number.NaN },
      { is: "height", height: Infinity },
      { is: "height", height: 9, more: [1, 2, 3] },
      { is: "leave", height: 9 },
      { is: "drawn", hasScript: true, html: "x".repeat(100) },
    ]) {
      expect(readSaid(data), JSON.stringify(data)).toBeNull();
    }
  });

  it.each([{ is: "ended", why: "greedy" }, { is: "height", height: 9, more: [1] }, null])(
    "is ended by %j on that line, which the empty page would not say",
    (data) => {
      says(lastFrame(), data);
      expect(news).toEqual([{ is: "ended", why: "flooded" }]);
      expect(frame.element.isConnected).toBe(false);
    },
  );

  it("is ended when it is said twice that the source stands", () => {
    says(lastFrame(), { is: "drawn", hasScript: false });
    says(lastFrame(), { is: "drawn", hasScript: false });
    expect(news).toEqual([
      { is: "drawn", waits: false },
      { is: "ended", why: "flooded" },
    ]);
  });

  it("is ended when more is said on that line than the empty page says, and not for the same over time", () => {
    const now = vi.spyOn(performance, "now").mockReturnValue(5000);
    const height = () => says(lastFrame(), { is: "height", height: 9 });
    for (let n = 0; n < MOST_SAID; n++) height();
    now.mockReturnValue(6000);
    for (let n = 0; n < MOST_SAID; n++) height();
    expect(frame.element.isConnected).toBe(true);
    height();
    expect(news).toEqual([{ is: "ended", why: "flooded" }]);
    expect(frame.element.isConnected).toBe(false);
  });

  it("has its last height read once for each picture of the screen", () => {
    for (const height of [10, 20, 30]) says(lastFrame(), { is: "height", height });
    expect(news).toEqual([]);
    screen_.next();
    expect(news).toEqual([{ is: "height", height: 30 }]);
  });

  it("is ended when its source says too much, however slowly, and nobody looks at what", () => {
    ready(lastFrame());
    const look = vi.fn();
    const event = () => {
      const stray = new MessageEvent("message", { source: frame.element.contentWindow });
      Object.defineProperty(stray, "data", { get: look });
      window.dispatchEvent(stray);
      screen_.next();
    };
    for (let n = 0; n < MOST_STRAYS; n++) event();
    expect(frame.element.isConnected).toBe(true);
    event();
    expect(frame.element.isConnected).toBe(false);
    expect(news).toEqual([{ is: "ended", why: "flooded" }]);
    expect(look).not.toHaveBeenCalled();
  });

  it("says so when the empty page does not come, and takes it when it comes late", () => {
    vi.useFakeTimers();
    lastFrame().dispatchEvent(new Event("load"));
    vi.runAllTimers();
    expect(news).toEqual([{ is: "lost" }]);
    expect(ready(lastFrame()).source).toEqual(source);
  });
});

describe("the keyboard", () => {
  const field = document.createElement("input");
  let focused: Element | null = null;

  beforeEach(() => {
    focused = field;
    vi.spyOn(document, "activeElement", "get").mockImplementation(() => focused);
    document.body.append(field);
    frame.close();
    news = [];
    frame = open();
  });

  /** The keyboard goes into the frame, as a script in it makes it. */
  const taken = () => {
    focused = frame.element;
    const back = vi.spyOn(field, "focus");
    window.dispatchEvent(new Event("blur"));
    return back.mock.calls.length > 0;
  };

  it("is given back at once when a script takes it, and that ends the block", () => {
    ready(frame.element);
    expect(taken()).toBe(true);
    expect(news).toEqual([{ is: "ended", why: "greedy" }]);
    expect(frame.element.isConnected).toBe(false);
  });

  it("is not the block's because of a pointer that rests on it or a Tab in the text", () => {
    frame.element.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
    expect(taken()).toBe(true);
  });

  it("goes in once more when the browser has let go of it with our button", () => {
    ready(frame.element);
    const focus = vi.spyOn(frame.element, "focus");
    frame.enter();
    expect(focus).toHaveBeenCalledTimes(1);
    focused = document.body;
    screen_.next();
    expect(focus).toHaveBeenCalledTimes(2);
    focused = frame.element;
    frame.enter();
    screen_.next();
    expect(focus).toHaveBeenCalledTimes(3);
    // Nobody who has left meanwhile is brought back.
    frame.enter();
    says(frame.element, { is: "leave" });
    focused = field;
    screen_.next();
    expect(focus).toHaveBeenCalledTimes(4);
  });

  it("goes in with the reader, and comes out with them, by its key or by any press outside", () => {
    const { port } = ready(frame.element);
    expect(frame.element.inert).toBe(true);
    for (const [out, byKey] of [
      [() => says(frame.element, { is: "leave" }), true],
      [() => field.dispatchEvent(new Event("pointerdown", { bubbles: true })), false],
      [() => field.dispatchEvent(new Event("focusin", { bubbles: true })), false],
    ] as const) {
      news = [];
      focused = field;
      frame.enter();
      expect(frame.element.inert).toBe(false);
      expect(port.heard.at(-1)).toEqual({ isIn: true });
      expect(taken()).toBe(false);
      focused = field;
      out();
      expect(port.heard.at(-1)).toEqual({ isIn: false });
      expect(news).toEqual([{ is: "left", byKey }]);
      out();
      expect(news).toHaveLength(1);
    }
    expect(taken()).toBe(true);
  });
});
