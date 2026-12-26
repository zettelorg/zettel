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

  it("hears the key before a field that keeps its keys to itself", () => {
    const stop = listenForSwitcherKey(() => true);
    const field = document.body.appendChild(document.createElement("input"));
    field.addEventListener("keydown", (event) => event.stopPropagation());
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true }));
    stop();
    field.remove();
    expect(quickOpen.get().open).toBe(true);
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
