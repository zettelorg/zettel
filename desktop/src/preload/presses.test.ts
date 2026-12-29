import { describe, expect, it } from "vitest";

import { pressedOn, takenBackOn, type Pressing } from "./presses.ts";

/** A link of HTML as the browser hands it to a script: its tag in capitals, its address resolved. */
const link = (href: string): object => ({ tagName: "A", href });
const TEXT = { tagName: "SPAN" };
const BODY = { tagName: "BODY" };

function pointer(path: readonly unknown[], more: Partial<Pressing> = {}): Pressing {
  return {
    isTrusted: true,
    type: "pointerdown",
    button: 0,
    pointerType: "mouse",
    composedPath: () => path,
    ...more,
  };
}

function key(name: string, path: readonly unknown[], more: Partial<Pressing> = {}): Pressing {
  return { isTrusted: true, type: "keydown", key: name, composedPath: () => path, ...more };
}

const ON_A_LINK = [TEXT, link("https://example.org/pressed"), BODY];

describe("what a page tells of a press", () => {
  it("is the address of the link that was pressed, with the main button or the wheel", () => {
    expect(pressedOn(pointer(ON_A_LINK))).toEqual({ link: "https://example.org/pressed" });
    expect(pressedOn(pointer(ON_A_LINK, { button: 1 }))).toEqual({
      link: "https://example.org/pressed",
    });
  });

  it("is the link under a finger or a pen as well", () => {
    for (const pointerType of ["touch", "pen"]) {
      expect(pressedOn(pointer(ON_A_LINK, { pointerType }))).toEqual({
        link: "https://example.org/pressed",
      });
    }
  });

  it("is the link that has the keys when Enter is pressed", () => {
    expect(pressedOn(key("Enter", ON_A_LINK))).toEqual({ link: "https://example.org/pressed" });
  });

  it("is the innermost link, as the browser follows it", () => {
    const path = [link("https://example.org/inner"), link("https://example.org/outer"), BODY];
    expect(pressedOn(pointer(path))).toEqual({ link: "https://example.org/inner" });
  });

  it.each<[string, Pressing]>([
    ["something that is no link", pointer([TEXT, BODY])],
    ["nothing at all", pointer([])],
    ["a link with the button that opens a menu", pointer(ON_A_LINK, { button: 2 })],
    ["a link that only has the keys, when another key is pressed", key("Tab", ON_A_LINK)],
    ["a link without an address", pointer([{ tagName: "A", href: "" }, BODY])],
    // A link of a drawing has its address as an object, and its tag in small letters.
    ["a link of a drawing", pointer([{ tagName: "a", href: { baseVal: "https://example.org" } }])],
    ["something that only has an address", pointer([{ tagName: "IMG", href: "https://x.test" }])],
    ["what is no element", pointer([null, "A", 7, {}])],
  ])("is a press on no link for %s", (_what, event) => {
    expect(pressedOn(event)).toEqual({ link: null });
  });

  it.each<[string, Pressing]>([
    ["an event that a page made itself", pointer(ON_A_LINK, { isTrusted: false })],
    ["a key that a page pressed itself", key("Enter", ON_A_LINK, { isTrusted: false })],
    ["a key that is held down", key("Enter", ON_A_LINK, { repeat: true })],
    ["an event that is no way to press", pointer(ON_A_LINK, { type: "pointerup" })],
    ["a pointer of no kind that is known", pointer(ON_A_LINK, { pointerType: "wand" })],
  ])("is nothing for %s", (_what, event) => {
    expect(pressedOn(event)).toBeNull();
  });
});

describe("what a page tells of a press that the browser took back", () => {
  it.each(["mouse", "touch", "pen"])("is that it was, for a %s", (pointerType) => {
    expect(takenBackOn(pointer(ON_A_LINK, { type: "pointercancel", pointerType }))).toBe(true);
  });

  it.each<[string, Pressing]>([
    ["an event that a page made itself", pointer([], { type: "pointercancel", isTrusted: false })],
    [
      "a pointer of no kind that is known",
      pointer([], { type: "pointercancel", pointerType: "wand" }),
    ],
    ["a pointer that goes down", pointer(ON_A_LINK)],
    ["a pointer that goes up", pointer(ON_A_LINK, { type: "pointerup" })],
    ["a key", key("Escape", ON_A_LINK)],
  ])("is nothing for %s", (_what, event) => {
    expect(takenBackOn(event)).toBe(false);
  });

  it("is no press", () => {
    expect(
      pressedOn(pointer(ON_A_LINK, { type: "pointercancel", pointerType: "touch" })),
    ).toBeNull();
  });
});
