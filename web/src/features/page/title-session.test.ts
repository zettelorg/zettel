import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { UnsavedTitle } from "@/features/tree";

import { Kept } from "./kept";
import { SAVE_AFTER_MS } from "./title-state";
import { TitleSession, type Told } from "./title-session";

interface Asked {
  title: string;
  signal: AbortSignal;
  answer: () => void;
  refuse: (error: Error) => void;
}

/** A server that answers when the test says so, with the title as it was sent. */
function serve(title = "Plan") {
  const asked: Asked[] = [];
  const told: Told[] = [];
  const kept: (UnsavedTitle | null)[] = [];
  const session = new TitleSession(title, {
    send: ({ title: sent }, signal) =>
      new Promise<string>((answer, refuse) => {
        asked.push({ title: sent, signal, answer: () => answer(sent), refuse });
      }),
    failure: (error) => {
      if (error instanceof TypeError) return { kind: "lost" };
      if (error instanceof RangeError) return { kind: "taken", theirs: error.message };
      return { kind: "refused", why: error instanceof Error ? error.message : "" };
    },
    tell: (one) => told.push(one),
    keep: (one) => kept.push(one),
  });
  return { session, asked, told, kept, titles: () => asked.map((one) => one.title) };
}

/** Lets what follows an answer happen. */
const settled = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("a title that is typed", () => {
  it("is sent 300 ms after the last key, once", async () => {
    const { session, titles } = serve();
    session.typed("Plan B");
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS - 1);
    session.typed("Plan Bee");
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS - 1);
    expect(titles()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(titles()).toEqual(["Plan Bee"]);
    await vi.advanceTimersByTimeAsync(5000);
    expect(titles()).toEqual(["Plan Bee"]);
  });

  it("is sent when its timer rings a moment early by the clock", async () => {
    const { session, titles } = serve();
    session.typed("Plan B");
    // Timers and the clock are two things: the timer is due, the clock says not quite.
    const early = Date.now() + SAVE_AFTER_MS - 1;
    vi.spyOn(Date, "now").mockReturnValue(early);
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS);
    expect(titles()).toEqual(["Plan B"]);
  });

  it.each([
    ["the field is left", (session: TitleSession) => session.flush()],
    ["the screen is left", (session: TitleSession) => session.leave()],
    ["the window goes", (session: TitleSession) => session.hide()],
  ])("is sent in the same moment when %s, and tells whoever watches", (_when, go) => {
    const { session, titles } = serve();
    const seen = vi.fn();
    session.subscribe(seen);
    session.typed("Plan B");
    go(session);
    // No timer has run: it did not wait for the 300 ms.
    expect(titles()).toEqual(["Plan B"]);
    expect(seen).toHaveBeenCalledTimes(2);
  });

  it("is settled only once it is saved, and shows what the server made of it", async () => {
    const { session, asked } = serve();
    expect(session.settled()).toBe(true);
    session.typed("Plan B");
    session.flush();
    expect(session.settled()).toBe(false);
    asked[0]?.answer();
    await settled();
    session.flush();
    expect(session.settled()).toBe(true);
    expect(session.shown()).toBe("Plan B");
  });

  it("says whose title it replaced, once it is saved", async () => {
    const { session, asked, told } = serve();
    session.typed("Plan B");
    session.serverChanged("Roadmap");
    session.flush();
    expect(told).toEqual([]);
    asked[0]?.answer();
    await settled();
    expect(told).toEqual([{ what: "replaced", theirs: "Roadmap" }]);
  });

  it("waits for an input method, and goes out after it", async () => {
    const { session, titles } = serve();
    session.composing(true);
    session.typed("プラン");
    await vi.advanceTimersByTimeAsync(1000);
    session.flush();
    expect(titles()).toEqual([]);
    session.composing(false);
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS);
    expect(titles()).toEqual(["プラン"]);
  });
});

describe("a title that cannot be saved", () => {
  it("stays in the field, and a lost answer is told from a refusal", async () => {
    const refused = serve();
    refused.session.typed("Plan B");
    refused.session.flush();
    refused.asked[0]?.refuse(new Error("This page is in the trash."));
    await settled();
    expect(refused.session.state().title).toMatchObject({
      status: "failed",
      lost: false,
      why: "This page is in the trash.",
    });
    expect(refused.session.shown()).toBe("Plan B");
    expect(refused.told).toEqual([]);

    const lost = serve();
    lost.session.typed("Plan B");
    lost.session.flush();
    lost.asked[0]?.refuse(new TypeError("Failed to fetch"));
    await settled();
    expect(lost.session.state().title).toMatchObject({ status: "failed", lost: true });
  });

  it("is handed back when the screen was left before the refusal came", async () => {
    const { session, asked, told } = serve();
    session.typed("Plan B");
    session.leave();
    asked[0]?.refuse(new Error("This page is in the trash."));
    await settled();
    expect(told).toEqual([
      {
        what: "unsaved",
        title: "Plan B",
        lost: false,
        why: "This page is in the trash.",
        theirs: null,
      },
    ]);
    expect(session.settled()).toBe(true);
  });

  it("is handed back when the screen is left after it failed", async () => {
    const { session, asked, told } = serve();
    session.typed("Plan B");
    session.flush();
    asked[0]?.refuse(new Error("Your access does not allow this."));
    await settled();
    session.leave();
    expect(told).toEqual([
      {
        what: "unsaved",
        title: "Plan B",
        lost: false,
        why: "Your access does not allow this.",
        theirs: null,
      },
    ]);
  });
});

describe("what the browser keeps of a title", () => {
  it("follows every key, and is forgotten once the server has it", async () => {
    const { session, asked, kept } = serve();
    session.typed("Plan B");
    expect(kept.at(-1)).toEqual({ title: "Plan B", known: ["Plan"] });
    session.flush();
    asked[0]?.answer();
    await settled();
    expect(kept.at(-1)).toBeNull();
  });

  it("stays when the title is handed back, and is sent by whoever comes back to it", async () => {
    const { session, asked, kept } = serve();
    session.typed("Plan B");
    session.leave();
    asked[0]?.refuse(new TypeError("Failed to fetch"));
    await settled();
    const left = kept.at(-1) ?? null;
    expect(left).toMatchObject({ title: "Plan B" });

    const later = serve();
    later.session.restore(left);
    expect(later.session.shown()).toBe("Plan B");
    expect(later.titles()).toEqual(["Plan B"]);
  });

  it("is forgotten without a word when the server has it already", () => {
    const { session, kept, titles } = serve("Plan B");
    session.restore({ title: "Plan B", known: ["Plan"] });
    expect(kept).toEqual([null]);
    expect(titles()).toEqual([]);
  });

  it("is written down no more once the person is gone from the tab", () => {
    const { session, kept } = serve();
    session.end();
    session.typed("Plan B");
    session.restore({ title: "Plan B", known: ["Plan"] });
    expect(kept).toEqual([]);
  });
});

describe("a title whose screen is left and shown again", () => {
  const key = "workspace/page";

  /** A screen that shows the title: it finds the kept session, or starts one. */
  function show(kept: Kept<TitleSession>, make: () => TitleSession) {
    const session = kept.get(key, make);
    const release = kept.hold(key, session);
    session.join();
    return {
      session,
      close: () => {
        session.leave();
        release();
      },
    };
  }

  it("never has an older text saved over a newer one", async () => {
    const kept = new Kept<TitleSession>();
    const { session: made, asked, titles } = serve();
    const first = show(kept, () => made);
    // A slow line: " one" is on its way, " two" is typed, and another page is opened.
    first.session.typed("Plan one");
    first.session.flush();
    first.session.typed("Plan one two");
    first.close();
    // One title at a time, also with the screen gone: nothing goes out next to " one".
    expect(titles()).toEqual(["Plan one"]);

    // Back. The same session, with the same text in the field, and " three" is typed on.
    const second = show(kept, () => serve().session);
    expect(second.session).toBe(made);
    expect(second.session.shown()).toBe("Plan one two");
    second.session.typed("Plan one two three");
    asked[0]?.answer();
    await settled();
    expect(titles()).toEqual(["Plan one", "Plan one two three"]);
    asked[1]?.answer();
    await settled();
    second.close();
    expect(kept.size).toBe(0);
  });

  it("sends what waits behind a save when the window goes, although no screen shows it", async () => {
    const kept = new Kept<TitleSession>();
    const { session: made, asked, titles } = serve();
    const screen = show(kept, () => made);
    screen.session.typed("Plan one");
    screen.session.flush();
    screen.session.typed("Plan one two");
    screen.close();
    expect(titles()).toEqual(["Plan one"]);
    // The window is closed: every title that is kept hears of it.
    for (const session of kept.all()) session.hide();
    expect(titles()).toEqual(["Plan one", "Plan one two"]);
    asked[1]?.answer();
    await settled();
    expect(kept.size).toBe(0);
  });

  it("is kept until it is saved, and no longer", async () => {
    const kept = new Kept<TitleSession>();
    const { session: made, asked } = serve();
    const screen = show(kept, () => made);
    screen.session.typed("Plan B");
    screen.close();
    expect(kept.size).toBe(1);
    asked[0]?.answer();
    await settled();
    expect(kept.size).toBe(0);
  });
});

describe("a title the server refuses for somebody else's", () => {
  it("waits in the field for the person's word, and is sent over theirs when they say so", async () => {
    const { session, asked, titles, told } = serve();
    session.typed("Plan B");
    session.flush();
    asked[0]?.refuse(new RangeError("Roadmap"));
    await settled();
    expect(session.state().title).toEqual({ status: "taken", draft: "Plan B", theirs: "Roadmap" });
    session.flush();
    session.hide();
    expect(titles()).toEqual(["Plan B"]);
    session.insist();
    expect(titles()).toEqual(["Plan B", "Plan B"]);
    asked[1]?.answer();
    await settled();
    expect(told).toEqual([]);
  });

  it("gives way when the person says so, and shows theirs", async () => {
    const { session, asked } = serve();
    session.typed("Plan B");
    session.flush();
    asked[0]?.refuse(new RangeError("Roadmap"));
    await settled();
    session.giveWay();
    expect(session.settled()).toBe(true);
    expect(session.shown()).toBe("Roadmap");
  });
});

describe("a title whose person is gone from this tab", () => {
  it("is never sent: not by the clock, not when the window goes, not after an answer", async () => {
    const { session, asked, titles, told } = serve();
    session.typed("Plan one");
    session.flush();
    session.typed("Plan one two");
    session.end();
    expect(asked[0]?.signal.aborted).toBe(true);
    session.hide();
    session.leave();
    session.flush();
    asked[0]?.answer();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(titles()).toEqual(["Plan one"]);
    expect(told).toEqual([]);
    // What was typed is still what the field holds, for as long as the page is there.
    expect(session.shown()).toBe("Plan one two");
  });
});
