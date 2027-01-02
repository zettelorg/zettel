import { afterEach, describe, expect, it } from "vitest";

import { guard } from "./guard";

afterEach(() => document.body.replaceChildren());

const made = <Name extends keyof HTMLElementTagNameMap>(name: Name, into: HTMLElement) => {
  const element = document.createElement(name);
  into.append(element);
  return element;
};

/** A page with a field, its text, and the room of a frame with a button of ours in it. */
function page() {
  const field = made("input", document.body);
  const text = made("textarea", document.body);
  const room = made("div", document.body);
  const [inRoom, shield, frame] = [
    made("button", room),
    made("button", room),
    made("iframe", room),
  ];
  return { field, text, room, inRoom, shield, frame };
}

/** Watches the frame of the page. Tells what got the keyboard back each time the frame was closed for taking it. */
function watch({ frame, room, shield, text }: ReturnType<typeof page>) {
  const gotBack: HTMLElement[] = [];
  const parts = {
    frame,
    room,
    shield,
    text,
    onTaken: () => frame.remove(),
    giveBack: (to: HTMLElement) => gotBack.push(to),
  };
  return { watch: guard(parts), gotBack };
}

/** The frame has the keyboard, as the page learns of it: the window loses it. */
async function takes(frame: HTMLIFrameElement) {
  frame.focus();
  window.dispatchEvent(new Event("blur"));
  await Promise.resolve();
}

describe("where the keyboard goes when a frame that took it is closed", () => {
  it("is what had it when the watch began, of which nothing told: a frame is drawn anew while somebody types", async () => {
    const on = page();
    on.field.focus();
    const { gotBack } = watch(on);
    await takes(on.frame);
    expect(on.frame).not.toBeInTheDocument();
    expect(gotBack).toEqual([on.field]);
  });

  it("is what got it last since then", async () => {
    const on = page();
    on.text.focus();
    const { gotBack } = watch(on);
    on.field.focus();
    await takes(on.frame);
    expect(gotBack).toEqual([on.field]);
  });

  it("is the text of the page when nothing had it", async () => {
    const on = page();
    expect(document.body).toHaveFocus();
    const { gotBack } = watch(on);
    await takes(on.frame);
    expect(gotBack).toEqual([on.text]);
  });

  it("is the text when the room of the frame had it, which is nothing of the page that lasts", async () => {
    const on = page();
    on.inRoom.focus();
    const { gotBack } = watch(on);
    await takes(on.frame);
    expect(gotBack).toEqual([on.text]);
  });

  it("is the text when what had it is gone", async () => {
    const on = page();
    on.field.focus();
    const { gotBack } = watch(on);
    on.field.remove();
    await takes(on.frame);
    expect(gotBack).toEqual([on.text]);
  });

  it("is nothing for a reader who went into the frame: it stays, and so does the keyboard", async () => {
    const on = page();
    on.field.focus();
    const { watch: over, gotBack } = watch(on);
    over.enter();
    await takes(on.frame);
    expect(on.frame).toBeInTheDocument();
    expect(gotBack).toEqual([]);
  });
});
