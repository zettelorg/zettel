import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Frame, type FrameNews } from "@/ui/shown/html/frame";
import { readSaid } from "@/ui/shown/html/said";

import { stopFrames } from "../../format/testing";
import { lastFrame, ready, says } from "../testing";

const SOURCE = "<p>a";

let news: FrameNews[] = [];
let frame: Frame;
let screen_: ReturnType<typeof stopFrames>;

const open = () => {
  const room = document.createElement("div");
  document.body.append(room);
  return new Frame(room, SOURCE, (one) => news.push(one));
};

beforeEach(() => {
  screen_ = stopFrames();
  news = [];
  frame = open();
});
afterEach(() => frame.close());

describe("the frame that a source is shown in", () => {
  it("is the page that runs nothing of a source, and has nothing of the source in its address", () => {
    const { element } = frame;
    expect(element.getAttribute("sandbox")).toBe("allow-scripts");
    expect(element.getAttribute("src")).toBe("/sandbox/still");
    expect(element.getAttribute("allow")).toBeNull();
    expect(element.srcdoc).toBe("");
    expect(element.inert).toBe(true);
  });

  it("is given the source once, and nothing else, ever", () => {
    const given = ready(lastFrame());
    expect(given).toEqual([[{ html: SOURCE }, "*"]]);
    says(lastFrame(), { is: "ready" });
    frame.enter();
    says(lastFrame(), { is: "leave" });
    expect(given).toHaveLength(1);
  });

  it("is heard only from its own window", () => {
    ready(lastFrame());
    const other = document.createElement("iframe");
    document.body.append(other);
    for (const source of [other.contentWindow, window, null]) {
      const data = { is: "drawn", hasScript: true };
      window.dispatchEvent(new MessageEvent("message", { data, source }));
    }
    other.remove();
    expect(news).toEqual([]);
    says(lastFrame(), { is: "drawn", hasScript: true });
    expect(news).toEqual([{ is: "drawn", hasScript: true }]);
  });

  // The one place where it is decided what a frame may say: four small things, and each exactly.
  it("can say four things, and nothing beside them", () => {
    const ours = [
      { is: "ready" },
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
      { is: "ready", html: "<p>" },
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
    "drops %j, which the empty page would not say",
    (data) => {
      ready(lastFrame());
      says(lastFrame(), data);
      screen_.next();
      expect(news).toEqual([]);
      expect(frame.element.isConnected).toBe(true);
    },
  );

  it("has its last height read once for each picture of the screen", () => {
    for (const height of [10, 20, 30]) says(lastFrame(), { is: "height", height });
    expect(news).toEqual([]);
    screen_.next();
    expect(news).toEqual([{ is: "height", height: 30 }]);
  });

  it("says so when the empty page does not come, and takes it when it comes late", () => {
    vi.useFakeTimers();
    lastFrame().dispatchEvent(new Event("load"));
    vi.runAllTimers();
    expect(news).toEqual([{ is: "lost" }]);
    expect(ready(lastFrame())).toEqual([[{ html: SOURCE }, "*"]]);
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
    ready(frame.element);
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
      out();
      expect(frame.element.inert).toBe(true);
      expect(news).toEqual([{ is: "left", byKey }]);
      out();
      expect(news).toHaveLength(1);
    }
  });
});
