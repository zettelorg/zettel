import { Editor } from "@tiptap/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import { block, seedPage } from "../fuzz/seed";
import { openBody, pageBodyOptions } from "./body";
import { CompositionGate, LONGEST_WAIT } from "./composition";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("what arrives while somebody composes a word", () => {
  it("waits until the word is finished, in its order", () => {
    const gate = new CompositionGate();
    const done: string[] = [];
    gate.whenIdle(() => done.push("before"));
    gate.begin();
    gate.whenIdle(() => done.push("first"));
    gate.end();
    gate.whenIdle(() => done.push("second"));
    expect(done).toEqual(["before"]);
    vi.runAllTimers();
    gate.whenIdle(() => done.push("after"));
    expect(done).toEqual(["before", "first", "second", "after"]);
  });

  it("waits on when the next word begins at once, but not for ever", () => {
    const gate = new CompositionGate();
    let isDone = false;
    gate.begin();
    gate.whenIdle(() => (isDone = true));
    for (let time = 0; time < LONGEST_WAIT - 100; time += 100) {
      gate.end();
      gate.begin();
      vi.advanceTimersByTime(100);
    }
    vi.advanceTimersByTime(200);
    expect(isDone).toBe(true);
  });

  it("arrives although something before it fails", () => {
    const gate = new CompositionGate();
    let isDone = false;
    gate.begin();
    gate.whenIdle(() => {
      throw new Error("refused");
    });
    gate.whenIdle(() => (isDone = true));
    expect(() => vi.runOnlyPendingTimers()).toThrow("refused");
    vi.runAllTimers();
    expect(isDone).toBe(true);
  });

  it("is dropped with the page", () => {
    const gate = new CompositionGate();
    gate.begin();
    gate.whenIdle(() => expect.fail("The page is gone"));
    gate.close();
    vi.runAllTimers();
  });
});

it("the editor opens the gate when the word is finished", () => {
  const doc = new Y.Doc();
  Y.applyUpdate(doc, seedPage([block("x", "one")]));
  const { gate, extensions } = openBody(doc);
  const element = document.createElement("div");
  const editor = new Editor({ ...pageBodyOptions, element, extensions });
  const compose = (name: string) =>
    editor.view.dom.dispatchEvent(new CompositionEvent(name, { bubbles: true }));
  let isDone = false;
  compose("compositionstart");
  gate.whenIdle(() => (isDone = true));
  expect(isDone).toBe(false);
  compose("compositionend");
  vi.runAllTimers();
  expect(isDone).toBe(true);
  editor.destroy();
});
