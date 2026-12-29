import { describe, expect, it } from "vitest";

import { Inputs, isPress } from "./inputs.ts";

describe("the inputs of a window", () => {
  it("let nothing out before somebody has pressed something", () => {
    const inputs = new Inputs();
    expect(inputs.take()).toBe(false);
    expect(inputs.take()).toBe(false);
  });

  it("let one address out for one press, however often a page asks", () => {
    const inputs = new Inputs();
    inputs.saw();
    const went = Array.from({ length: 501 }, () => inputs.take());
    expect(went.filter(Boolean)).toHaveLength(1);
    expect(went[0]).toBe(true);
  });

  it("count what the browser tells twice of one press as one", () => {
    const inputs = new Inputs();
    inputs.saw();
    inputs.saw();
    expect([inputs.take(), inputs.take()]).toEqual([true, false]);
  });

  it("let the next one out for the next press, and for no press that was used", () => {
    const inputs = new Inputs();
    inputs.saw();
    expect(inputs.take()).toBe(true);
    expect(inputs.take()).toBe(false);
    inputs.saw();
    expect([inputs.take(), inputs.take()]).toEqual([true, false]);
  });
});

describe("a press", () => {
  it.each(["mouseDown", "keyDown", "rawKeyDown", "gestureTap"])("is %s", (type) => {
    expect(isPress({ type, repeated: false })).toBe(true);
  });

  it.each([
    "mouseUp",
    "mouseMove",
    "mouseEnter",
    "mouseLeave",
    "mouseWheel",
    "keyUp",
    "char",
    "touchStart",
    "gestureScrollBegin",
    "",
  ])("is not %s", (type) => {
    expect(isPress({ type, repeated: false })).toBe(false);
  });

  it("is not a key that is held down", () => {
    expect(isPress({ type: "keyDown", repeated: true })).toBe(false);
    expect(isPress({ type: "rawKeyDown", repeated: true })).toBe(false);
  });
});
