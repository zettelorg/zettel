import { describe, expect, it } from "vitest";

import { ExternalLink } from "../shared/links.ts";

import { Inputs, isPress } from "./inputs.ts";

/** A link as a page hands it over, read as the app reads it. */
function link(address: string): ExternalLink {
  const read = ExternalLink.read(address);
  if (read === null) throw new Error(`${address} is no link`);
  return read;
}

const ANY = link("https://example.org/any");
const PRESSED = link("https://example.org/pressed");

/** A person presses something on the page: the app sees the press, and the page says what it was on. */
function pressOnPage(inputs: Inputs, on: ExternalLink | null = null): void {
  inputs.saw();
  inputs.onPage(on);
}

describe("the inputs of a window", () => {
  it("let nothing out before somebody has pressed something", () => {
    const inputs = new Inputs();
    for (const asked of ["page", "frame", "unknown"] as const) {
      expect(inputs.lets(ANY, asked)).toBe(false);
    }
  });

  it("let one address out for one press on the page, however often the page asks", () => {
    const inputs = new Inputs();
    pressOnPage(inputs);
    const went = Array.from({ length: 501 }, () => inputs.lets(ANY, "page"));
    expect(went.filter(Boolean)).toHaveLength(1);
    expect(went[0]).toBe(true);
  });

  it("let the page begin one thing for one press, in the place of an address", () => {
    const inputs = new Inputs();
    expect(inputs.letsPage()).toBe(false);
    inputs.saw();
    expect(inputs.letsPage(), "a press inside a frame").toBe(false);
    inputs.onPage(null);
    expect(inputs.letsPage()).toBe(true);
    expect(inputs.letsPage()).toBe(false);
    expect(inputs.lets(ANY, "page")).toBe(false);
    // And the other way round.
    pressOnPage(inputs);
    expect(inputs.lets(ANY, "page")).toBe(true);
    expect(inputs.letsPage()).toBe(false);
    // Not for a press on the page before this one.
    pressOnPage(inputs);
    inputs.left();
    expect(inputs.letsPage()).toBe(false);
  });

  it("let nothing out for a press that the page did not say was on it, as one inside a frame", () => {
    const inputs = new Inputs();
    inputs.saw();
    inputs.saw();
    for (const asked of ["page", "frame", "unknown"] as const) {
      expect(inputs.lets(ANY, asked)).toBe(false);
    }
  });

  it("do not believe a page that says it was pressed when this process saw no press", () => {
    const inputs = new Inputs();
    inputs.onPage(PRESSED);
    expect(inputs.lets(PRESSED, "page")).toBe(false);
    // One press is one word of the page: a second word for the same press is not heard either.
    pressOnPage(inputs);
    expect(inputs.lets(ANY, "page")).toBe(true);
    inputs.onPage(PRESSED);
    expect(inputs.lets(PRESSED, "page")).toBe(false);
  });

  it("count what the browser tells twice of one press as one", () => {
    const inputs = new Inputs();
    inputs.saw();
    inputs.saw();
    inputs.onPage(null);
    expect([inputs.lets(ANY, "page"), inputs.lets(ANY, "page")]).toEqual([true, false]);
  });

  it("let the next one out for the next press, and for no press that was used", () => {
    const inputs = new Inputs();
    pressOnPage(inputs);
    expect(inputs.lets(ANY, "page")).toBe(true);
    expect(inputs.lets(ANY, "page")).toBe(false);
    pressOnPage(inputs);
    expect([inputs.lets(ANY, "page"), inputs.lets(ANY, "page")]).toEqual([true, false]);
  });

  it("let a frame send nothing, whatever was pressed, and leave the press to the page", () => {
    const inputs = new Inputs();
    pressOnPage(inputs, PRESSED);
    expect(inputs.lets(ANY, "frame")).toBe(false);
    expect(inputs.lets(PRESSED, "frame")).toBe(false);
    expect(inputs.lets(ANY, "page")).toBe(true);
  });

  it("let a new window out only at the link that was pressed, since nobody knows who asks for one", () => {
    const inputs = new Inputs();
    // The person pressed something that is no link: a frame that asks then gets nothing.
    pressOnPage(inputs);
    expect(inputs.lets(ANY, "unknown")).toBe(false);
    // The person pressed a link, and a frame asks first, for an address of its own.
    pressOnPage(inputs, PRESSED);
    expect(inputs.lets(ANY, "unknown")).toBe(false);
    expect(inputs.lets(link("https://example.org/pressed?more"), "unknown")).toBe(false);
    // The press is still there for what the person chose, once.
    expect(inputs.lets(link("https://example.org/pressed"), "unknown")).toBe(true);
    expect(inputs.lets(PRESSED, "unknown")).toBe(false);
  });

  it("keep one press: a later one takes the place of one that nothing used", () => {
    const inputs = new Inputs();
    pressOnPage(inputs, PRESSED);
    pressOnPage(inputs);
    expect(inputs.lets(PRESSED, "unknown")).toBe(false);
    expect([inputs.lets(ANY, "page"), inputs.lets(ANY, "page")]).toEqual([true, false]);
  });

  it("end a press that nothing used at the next press, also one that is not on the page", () => {
    const inputs = new Inputs();
    // The pointer went down on a link and was taken away. Then somebody presses inside a frame.
    pressOnPage(inputs, PRESSED);
    inputs.saw();
    for (const asked of ["page", "frame", "unknown"] as const) {
      expect(inputs.lets(PRESSED, asked)).toBe(false);
    }
  });

  it("forget the link of a press that the browser took back, and leave the press to the page", () => {
    const inputs = new Inputs();
    // A finger went down on a link and scrolled the page: nobody follows that link.
    pressOnPage(inputs, PRESSED);
    inputs.tookBack();
    expect(inputs.lets(PRESSED, "unknown")).toBe(false);
    expect(inputs.lets(PRESSED, "frame")).toBe(false);
    expect([inputs.lets(ANY, "page"), inputs.lets(ANY, "page")]).toEqual([true, false]);
  });

  it("make no press of the word that one was taken back", () => {
    const none = new Inputs();
    none.tookBack();
    expect(none.lets(ANY, "page")).toBe(false);
    // A press that no page has spoken for is not the page's by this word either.
    const seen = new Inputs();
    seen.saw();
    seen.tookBack();
    expect(seen.lets(ANY, "page")).toBe(false);
    seen.onPage(PRESSED);
    expect(seen.lets(PRESSED, "unknown")).toBe(true);
  });

  it("end a press that nothing used when the window shows another page", () => {
    const inputs = new Inputs();
    pressOnPage(inputs, PRESSED);
    inputs.left();
    for (const asked of ["page", "frame", "unknown"] as const) {
      expect(inputs.lets(PRESSED, asked)).toBe(false);
    }
    // And the page that is there now cannot speak for a press that the one before it was given.
    inputs.saw();
    inputs.left();
    inputs.onPage(PRESSED);
    expect(inputs.lets(PRESSED, "page")).toBe(false);
  });
});

describe("a press", () => {
  // Which inputs are one is the table of `shared/presses.ts`, whose own test goes over each row.
  it("is not a key that is held down", () => {
    expect(isPress({ type: "keyDown", repeated: false })).toBe(true);
    expect(isPress({ type: "keyDown", repeated: true })).toBe(false);
    expect(isPress({ type: "rawKeyDown", repeated: true })).toBe(false);
  });
});
