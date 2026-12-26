import { Editor } from "@tiptap/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import { moveUp } from "../flat/moving";
import { onLocalUpdate, select, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, runAt } from "../fuzz/pair";
import { block, seedPage } from "../fuzz/seed";
import { openBody, pageBodyOptions } from "./body";
import { CompositionGate, LONGEST_WAIT } from "./composition";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());
closeClientsAfterEach();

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

  it("arrives when the editor is closed in the middle of a word, and so does what comes later", () => {
    const gate = new CompositionGate();
    const done: string[] = [];
    gate.begin();
    gate.whenIdle(() => done.push("first"));
    gate.close();
    gate.whenIdle(() => done.push("second"));
    expect(done).toEqual(["first", "second"]);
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

it("a block that somebody moves in the middle of a word gets the word and not its reading", () => {
  const outcome = [false, true].map((isHeld) => {
    const page = seedPage([block("x", "one"), block("y", "two")]);
    const ana = openClient(page, { clientId: 100 });
    const bob = openClient(page, { index: 1, clientId: 200 });
    const toBob: Uint8Array[] = [];
    const toAna: Uint8Array[] = [];
    const send = () => bob.receive(toBob.splice(0));
    onLocalUpdate(ana, (update) => toBob.push(update));
    onLocalUpdate(bob, (update) => toAna.push(update));
    const say = (step: () => void) => (isHeld ? ana.gate.whenIdle(step) : step());
    ana.gate.begin();
    type(ana, 0, 3, "に");
    say(send);
    runAt(bob, 1, 0, moveUp);
    ana.gate.whenIdle(() => ana.receive(toAna.splice(0)));
    select(ana, 0, 3, 4);
    ana.editor.view.dispatch(ana.editor.state.tr.insertText("日本"));
    say(send);
    ana.gate.end();
    vi.runAllTimers();
    send();
    ana.receive(toAna.splice(0));
    expect(outline(bob)).toBe(outline(ana));
    return outline(ana);
  });
  expect(outcome).toEqual(["two | one日本に", "two | one日本"]);
});
