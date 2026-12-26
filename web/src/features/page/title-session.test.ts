import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SAVE_AFTER_MS, shownTitle } from "./title-draft";
import { TitleSession } from "./title-session";

/** A server that answers when the test says so. */
function serve(title = "Plan") {
  const asked: { title: string; answer: () => void; refuse: (error: Error) => void }[] = [];
  const replaced: string[] = [];
  const session = new TitleSession(title, {
    rename: (sent) =>
      new Promise<void>((answer, refuse) => {
        asked.push({ title: sent, answer, refuse });
      }),
    lost: (error) => error instanceof TypeError,
    replaced: (theirs) => replaced.push(theirs),
  });
  return { session, asked, replaced };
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
    const { session, asked } = serve();
    session.typed("Plan B");
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS - 1);
    session.typed("Plan Bee");
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS - 1);
    expect(asked).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(asked.map((one) => one.title)).toEqual(["Plan Bee"]);
    await vi.advanceTimersByTimeAsync(5000);
    expect(asked).toHaveLength(1);
  });

  it("is sent when its timer rings a moment early by the clock", async () => {
    const { session, asked } = serve();
    session.typed("Plan B");
    // Timers and the clock are two things: the timer is due, the clock says not quite.
    const early = Date.now() + SAVE_AFTER_MS - 1;
    vi.spyOn(Date, "now").mockReturnValue(early);
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS);
    expect(asked.map((one) => one.title)).toEqual(["Plan B"]);
  });

  it("is sent at once when the field is left, and tells whoever watches", () => {
    const { session, asked } = serve();
    const seen = vi.fn();
    session.subscribe(seen);
    session.typed("Plan B");
    session.flush();
    expect(asked.map((one) => one.title)).toEqual(["Plan B"]);
    expect(seen).toHaveBeenCalledTimes(2);
  });

  it("is on one line", () => {
    const { session } = serve();
    session.typed("Plan\nB");
    expect(shownTitle(session.state(), "Plan")).toBe("Plan B");
  });

  it("is still sent after the page was left, with what was typed while the first went out", async () => {
    const { session, asked } = serve();
    session.typed("Plan B");
    session.flush();
    session.typed("Plan Bee");
    session.leave();
    expect(asked.map((one) => one.title)).toEqual(["Plan B"]);
    asked[0]?.answer();
    await settled();
    expect(asked.map((one) => one.title)).toEqual(["Plan B", "Plan Bee"]);
  });

  it("says whose title it replaced, once it is saved", async () => {
    const { session, asked, replaced } = serve();
    session.typed("Plan B");
    session.serverChanged("Roadmap");
    session.flush();
    expect(replaced).toEqual([]);
    asked[0]?.answer();
    await settled();
    expect(replaced).toEqual(["Roadmap"]);
    expect(session.state().title).toEqual({ status: "idle" });
  });

  it("stays in the field when it could not be saved, and tells a lost answer from a refusal", async () => {
    const refused = serve();
    refused.session.typed("Plan B");
    refused.session.flush();
    refused.asked[0]?.refuse(new Error("no"));
    await settled();
    expect(refused.session.state().title).toMatchObject({ status: "failed", lost: false });
    expect(shownTitle(refused.session.state(), "Plan")).toBe("Plan B");

    const lost = serve();
    lost.session.typed("Plan B");
    lost.session.flush();
    lost.asked[0]?.refuse(new TypeError("Failed to fetch"));
    await settled();
    expect(lost.session.state().title).toMatchObject({ status: "failed", lost: true });
    expect(lost.replaced).toEqual([]);
  });

  it("waits for an input method, and goes out after it", async () => {
    const { session, asked } = serve();
    session.composing(true);
    session.typed("プラン");
    await vi.advanceTimersByTimeAsync(1000);
    session.flush();
    expect(asked).toEqual([]);
    session.composing(false);
    await vi.advanceTimersByTimeAsync(SAVE_AFTER_MS);
    expect(asked.map((one) => one.title)).toEqual(["プラン"]);
  });
});
