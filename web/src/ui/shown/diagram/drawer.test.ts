import { beforeEach, describe, expect, it, vi } from "vitest";

import { type Answer, BEAT_MS, Drawer, PATIENCE_MS } from "./drawer";
import type { DrawerPort, FromDrawer, Raw, ToDrawer, Wanted } from "./protocol";

/** A worker of the test's own making: it says what the test has it say, and nothing by itself. */
class Fake implements DrawerPort {
  readonly posted: ToDrawer[] = [];
  isClosed = false;
  /** Whether it answers when it is asked whether it is there, as a worker that only waits does. */
  isIdle = false;
  private hear: (said: FromDrawer) => void = () => undefined;
  private fail: () => void = () => undefined;

  post = (message: ToDrawer): void => {
    this.posted.push(message);
    if (message.is === "ping" && this.isIdle) this.say({ is: "here" });
  };

  listen = (on: (said: FromDrawer) => void, failed: () => void): void => {
    this.hear = on;
    this.fail = failed;
  };

  close = (): void => {
    this.isClosed = true;
  };

  say(said: FromDrawer): void {
    this.hear(said);
  }

  breaks(): void {
    this.fail();
  }

  /** The sources that it was given, in their order. */
  get sources(): string[] {
    return this.posted.flatMap((message) => (message.is === "draw" ? [message.source] : []));
  }
}

const RAW: Raw = { svg: "<svg/>", width: 1, height: 1, kind: "flowchart" };
const wanted = (source: string): Wanted => ({ source, variables: {} });

function door() {
  const made: Fake[] = [];
  const drawer = new Drawer(() => {
    const fake = new Fake();
    made.push(fake);
    return fake;
  });
  /** Asks, and says what has come of it so far. */
  const ask = (source: string) => {
    const asking = drawer.ask(wanted(source));
    const got: { answer: Answer | null } = { answer: null };
    void asking.answer.then((answer) => {
      got.answer = answer;
    });
    return { got, drop: asking.drop };
  };
  const worker = (at: number): Fake => {
    const fake = made[at];
    if (!fake) throw new Error(`There is no worker ${at}`);
    return fake;
  };
  return { ask, made, worker };
}

/** Lets what a promise was answered with reach whoever waits for it. */
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
});

describe("the door to the worker that draws", () => {
  it("gives it one source at a time, and the next when that has its answer", async () => {
    const { ask, made, worker } = door();
    const first = ask("one");
    const second = ask("two");
    expect(made).toHaveLength(1);
    expect(worker(0).sources).toEqual(["one"]);

    worker(0).say({ is: "begun" });
    worker(0).say({ is: "drawn", raw: RAW });
    await settle();
    expect(first.got.answer).toEqual({ is: "drawn", raw: RAW });
    expect(second.got.answer).toBeNull();
    // The same worker goes on.
    expect(made).toHaveLength(1);
    expect(worker(0).sources).toEqual(["one", "two"]);

    worker(0).say({ is: "mistaken", mistake: { is: "source", words: "Line 2" } });
    await settle();
    expect(second.got.answer).toEqual({
      is: "mistaken",
      mistake: { is: "source", words: "Line 2" },
    });
  });

  it("ends a worker that says nothing for too long, tells that the diagram takes too long, and gives the next source a new one", async () => {
    const { ask, made, worker } = door();
    const stuck = ask("stuck");
    const after = ask("after");
    worker(0).say({ is: "begun" });

    await vi.advanceTimersByTimeAsync(PATIENCE_MS - BEAT_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(stuck.got.answer).toBeNull();

    await vi.advanceTimersByTimeAsync(BEAT_MS);
    expect(worker(0).isClosed).toBe(true);
    expect(stuck.got.answer).toEqual({ is: "mistaken", mistake: { is: "slow" } });
    expect(made).toHaveLength(2);
    expect(worker(1).sources).toEqual(["after"]);

    // What the ended one still says is not heard.
    worker(0).say({ is: "drawn", raw: RAW });
    await settle();
    expect(after.got.answer).toBeNull();
    worker(1).say({ is: "drawn", raw: RAW });
    await settle();
    expect(after.got.answer).toEqual({ is: "drawn", raw: RAW });
  });

  it("does not draw a source again that was ended once: whoever asks is told at once", async () => {
    const { ask, made, worker } = door();
    ask("stuck");
    worker(0).say({ is: "begun" });
    await vi.advanceTimersByTimeAsync(PATIENCE_MS);
    expect(made).toHaveLength(1);

    const again = ask("stuck");
    await settle();
    expect(again.got.answer).toEqual({ is: "mistaken", mistake: { is: "slow" } });
    // No worker was started for it, and none was kept busy.
    expect(made).toHaveLength(1);

    // Another source is drawn as ever.
    const other = ask("other");
    expect(worker(1).sources).toEqual(["other"]);
    worker(1).say({ is: "drawn", raw: RAW });
    await settle();
    expect(other.got.answer).toEqual({ is: "drawn", raw: RAW });
  });

  it("is patient with a worker that waits for a file, however long: one that is there says so", async () => {
    const { ask, worker } = door();
    const slowLine = ask("on a slow line");
    worker(0).say({ is: "begun" });
    worker(0).isIdle = true;
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(slowLine.got.answer).toBeNull();

    // From the moment it is busy, it has the time that every source has.
    worker(0).isIdle = false;
    await vi.advanceTimersByTimeAsync(PATIENCE_MS - BEAT_MS);
    expect(worker(0).isClosed).toBe(false);
    await vi.advanceTimersByTimeAsync(BEAT_MS);
    expect(worker(0).isClosed).toBe(true);
    expect(slowLine.got.answer).toEqual({ is: "mistaken", mistake: { is: "slow" } });
  });

  it("does not count the time in which the worker's own file is still on its way", async () => {
    const { ask, worker } = door();
    const first = ask("first");
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(worker(0).posted).toEqual([{ is: "draw", source: "first", variables: {} }]);
    expect(first.got.answer).toBeNull();
  });

  it("asks nothing of the worker once it has no source", async () => {
    const { ask, worker } = door();
    ask("one");
    worker(0).say({ is: "begun" });
    worker(0).say({ is: "drawn", raw: RAW });
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).posted).toHaveLength(1);
    expect(worker(0).isClosed).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("tells that what draws is lost when the worker breaks, and starts a new one for the next source", async () => {
    const { ask, made, worker } = door();
    const first = ask("first");
    const second = ask("second");
    worker(0).breaks();
    await settle();
    expect(first.got.answer).toEqual({ is: "mistaken", mistake: { is: "lost" } });
    expect(worker(0).isClosed).toBe(true);
    expect(made).toHaveLength(2);
    expect(worker(1).sources).toEqual(["second"]);
    expect(second.got.answer).toBeNull();

    // A source that was lost is asked for again like any other.
    const again = ask("first");
    worker(1).say({ is: "drawn", raw: RAW });
    await settle();
    expect(worker(1).sources).toEqual(["second", "first"]);
    expect(again.got.answer).toBeNull();
  });

  it("tells the same where there are no workers", async () => {
    const drawer = new Drawer(() => {
      throw new Error("No workers here");
    });
    expect(await drawer.ask(wanted("any")).answer).toEqual({
      is: "mistaken",
      mistake: { is: "lost" },
    });
  });

  it("never gives the worker a source that was taken back while it waited its turn", async () => {
    const { ask, worker } = door();
    ask("one");
    const gone = ask("gone");
    ask("three");
    gone.drop();
    worker(0).say({ is: "drawn", raw: RAW });
    await settle();
    expect(worker(0).sources).toEqual(["one", "three"]);
  });
});
