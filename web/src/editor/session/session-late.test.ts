import { afterEach, describe, expect, it, vi } from "vitest";

import { HOLD_MS, type Key } from "./late";
import { FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";

afterEach(() => vi.useRealTimers());

const key = (letter: string): Key => ({ key: letter, code: "", shiftKey: false, altKey: false });

/** Ana's page has started over, and the server takes its time with the new document. */
async function givenUp() {
  vi.useFakeTimers();
  const server = new FakeServer();
  const ana = openView(server);
  await server.quiet(false);
  server.isAnswering = false;
  server.startOver();
  await server.quiet(false);
  const { late } = ana.session;
  /** Types into the document on screen, as the browser does after telling of the key. */
  const press = (letter: string) => {
    late.key(key(letter));
    ana.type(0, 5, letter);
  };
  const answer = async () => {
    server.answer();
    await server.quiet(false);
  };
  return { server, ana, late, press, answer };
}

describe("a document that was given up a moment ago", () => {
  it("takes typing, which counts as words that are not saved", async () => {
    const { ana, late, press } = await givenUp();
    expect(ana.session.view.typing).toBe("held");
    expect(late.unsent).toBeNull();
    press("x");
    expect(ana.lines()).toEqual(["firstx", "second"]);
    expect(late.unsent).toEqual({ text: "x", others: 0 });
    // Nothing of it is sent: this document has no server any more.
    expect(ana.session.hasUnsent).toBe(false);
    expect(ana.offers).toEqual([]);
  });

  it("gives its keys to the next document, and shows nothing when that reads the same after them", async () => {
    const { ana, late, press, answer } = await givenUp();
    press("x");
    await answer();
    expect(ana.session.view.typing).toBe("open");
    expect(late.take()?.map((pressed) => pressed.key)).toEqual(["x"]);
    // Still not anywhere that is safe.
    expect(late.unsent).toEqual({ text: "x", others: 0 });
    ana.type(0, 5, "x");
    late.typed();
    expect(late.unsent).toBeNull();
    expect(late.take()).toBeNull();
    expect(ana.offers).toEqual([]);
  });

  it("shows the words for copying when the next document does not read the same after the keys", async () => {
    const { ana, late, press, answer } = await givenUp();
    press("x");
    await answer();
    ana.type(0, 5, "y");
    late.typed();
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["started_over", "x"]]);
  });

  it("shows the words when nobody types the keys again in time", async () => {
    const { ana, press, answer } = await givenUp();
    press("x");
    await answer();
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(ana.offers.map(({ text }) => text)).toEqual(["x"]);
    expect(ana.session.late.unsent).toBeNull();
  });

  it("takes typing for a second, and then shows what it took", async () => {
    const { ana, late, press } = await givenUp();
    press("x");
    await vi.advanceTimersByTimeAsync(HOLD_MS - 1);
    expect(ana.session.view.typing).toBe("held");
    await vi.advanceTimersByTimeAsync(1);
    expect(ana.session.view.typing).toBe("closed");
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["started_over", "x"]]);
    expect(late.unsent).toBeNull();
  });

  it("shows the words, and gives no keys on, after something that cannot be typed again", async () => {
    const { ana, late, press, answer } = await givenUp();
    press("x");
    late.unclear();
    press("y");
    await answer();
    expect(late.take()).toBeNull();
    expect(ana.offers.map(({ text }) => text)).toEqual(["yx"]);
  });

  it("shows what is typed late together with what was on offer of it before", async () => {
    vi.useFakeTimers();
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet(false);
    ana.type(1, 6, " before");
    await server.quiet(false);
    server.isAnswering = false;
    server.startOver();
    await server.quiet(false);
    expect(ana.offers.map(({ text }) => text)).toEqual([" before"]);
    ana.type(0, 5, " after");
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(ana.offers.at(-1)).toMatchObject({ why: "started_over", text: " after\n before" });
  });

  it("is still the one on screen when the page starts over a second time", async () => {
    const { server, ana, late, press } = await givenUp();
    press("x");
    server.isAnswering = true;
    server.startOver();
    server.isAnswering = false;
    ana.session.wake();
    await server.quiet(false);
    expect(ana.lines()).toEqual(["firstx", "second"]);
    expect(late.unsent).toEqual({ text: "x", others: 0 });
  });

  it("takes nothing from somebody who may only read", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    const reader = openView(server, { level: "view" });
    await server.quiet(false);
    server.isAnswering = false;
    server.startOver();
    await server.quiet(false);
    expect(reader.session.view.typing).toBe("closed");
  });
});
