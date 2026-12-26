import { afterEach, describe, expect, it, vi } from "vitest";

import { isSwitcherKey, listenForSwitcherKey, quickOpen } from "./quick-open";

const key = (init: KeyboardEventInit) =>
  new KeyboardEvent("keydown", { cancelable: true, ...init });

afterEach(() => {
  quickOpen.close();
});

describe("the key of the quick switcher", () => {
  it.each<[string, KeyboardEventInit, boolean]>([
    ["Ctrl + K", { key: "k", ctrlKey: true }, true],
    ["Cmd + K", { key: "k", metaKey: true }, true],
    ["with the caps lock on", { key: "K", ctrlKey: true }, true],
    ["K alone", { key: "k" }, false],
    ["Ctrl + Shift + K", { key: "K", ctrlKey: true, shiftKey: true }, false],
    ["Ctrl + Alt + K", { key: "k", ctrlKey: true, altKey: true }, false],
    ["Cmd + Shift + K", { key: "k", metaKey: true, shiftKey: true }, false],
    ["Ctrl + J", { key: "j", ctrlKey: true }, false],
    ["while a word is being composed", { key: "k", ctrlKey: true, isComposing: true }, false],
  ])("is %s: %o", (_, init, expected) => {
    expect(isSwitcherKey(key(init))).toBe(expected);
  });
});

describe("listening for it from the start", () => {
  it("remembers a press that comes before anything shows the switcher", () => {
    const stop = listenForSwitcherKey(() => true);
    const press = key({ key: "k", ctrlKey: true });
    window.dispatchEvent(press);
    stop();
    expect(press.defaultPrevented).toBe(true);
    // Whoever draws the switcher later finds it asked for.
    const heard = vi.fn();
    quickOpen.subscribe(heard);
    expect(quickOpen.get().open).toBe(true);
    expect(quickOpen.get().since).not.toBe("");
  });

  it("closes it again with the same key", () => {
    const stop = listenForSwitcherKey(() => true);
    window.dispatchEvent(key({ key: "k", ctrlKey: true }));
    window.dispatchEvent(key({ key: "k", ctrlKey: true }));
    stop();
    expect(quickOpen.get().open).toBe(false);
  });

  it.each<[string, AddEventListenerOptions]>([
    ["on its way down", { capture: true }],
    ["on its way up", {}],
  ])("opens nothing for a key that something has prevented %s", (_, options) => {
    // As an editor does that makes a link of the marked text with the same key.
    const editor = document.body.appendChild(document.createElement("div"));
    editor.addEventListener("keydown", (event) => event.preventDefault(), options);
    const stop = listenForSwitcherKey(() => true);
    editor.dispatchEvent(key({ key: "k", ctrlKey: true, bubbles: true }));
    expect(quickOpen.get().open).toBe(false);
    // The same key from the same place, when nothing has a use for it.
    const text = editor.appendChild(document.createElement("p"));
    editor.replaceWith(text);
    text.dispatchEvent(key({ key: "k", ctrlKey: true, bubbles: true }));
    stop();
    text.remove();
    expect(quickOpen.get().open).toBe(true);
  });

  it("opens nothing for a prevented key when the window prevented it first", () => {
    const first = (event: KeyboardEvent) => {
      event.preventDefault();
    };
    window.addEventListener("keydown", first, { capture: true });
    const stop = listenForSwitcherKey(() => true);
    window.dispatchEvent(key({ key: "k", ctrlKey: true }));
    stop();
    window.removeEventListener("keydown", first, { capture: true });
    expect(quickOpen.get().open).toBe(false);
  });

  it("leaves the key to the browser where nobody is signed in", () => {
    const stop = listenForSwitcherKey(() => false);
    const press = key({ key: "k", ctrlKey: true });
    window.dispatchEvent(press);
    stop();
    expect(press.defaultPrevented).toBe(false);
    expect(quickOpen.get().open).toBe(false);
  });

  it("is heard once, however many listen", () => {
    const stops = [listenForSwitcherKey(() => true), listenForSwitcherKey(() => true)];
    window.dispatchEvent(key({ key: "k", ctrlKey: true }));
    expect(quickOpen.get().open).toBe(true);
    for (const stop of stops) stop();
    window.dispatchEvent(key({ key: "k", ctrlKey: true }));
    expect(quickOpen.get().open).toBe(true);
  });

  it("tells whoever watches", () => {
    const heard = vi.fn();
    const stop = quickOpen.subscribe(heard);
    quickOpen.open();
    quickOpen.open();
    quickOpen.close();
    stop();
    quickOpen.open();
    expect(heard).toHaveBeenCalledTimes(2);
  });
});
