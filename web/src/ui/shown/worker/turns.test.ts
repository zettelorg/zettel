import { beforeEach, describe, expect, it, vi } from "vitest";

import type { FromWorker, Port, ToWorker } from "./port";
import { BEAT_MS, type Told, Turns } from "./turns";

/** The work of these tests is a word, and what comes of it is another. */
type ToFake = ToWorker<string>;
type FromFake = FromWorker<string>;

/** The patience of the line that is tested: some beats, as every line has. */
const PATIENCE_MS = 3 * BEAT_MS;

/** A worker of the test's own making: it says what the test has it say, and nothing by itself. */
class Fake implements Port<string, string> {
  readonly posted: ToFake[] = [];
  isClosed = false;
  /** Whether it answers when it is asked whether it is there, as a worker that only waits does. */
  isIdle = false;
  private hear: (said: FromFake) => void = () => undefined;
  private fail: () => void = () => undefined;

  post = (message: ToFake): void => {
    this.posted.push(message);
    if (message.is === "ping" && this.isIdle) this.say({ is: "here" });
  };

  listen = (on: (said: FromFake) => void, failed: () => void): void => {
    this.hear = on;
    this.fail = failed;
  };

  close = (): void => {
    this.isClosed = true;
  };

  say(said: FromFake): void {
    this.hear(said);
  }

  breaks(): void {
    this.fail();
  }

  /** The work that it was given, in its order. */
  get work(): string[] {
    return this.posted.flatMap((message) => (message.is === "work" ? [message.wanted] : []));
  }
}

const DONE: FromFake = { is: "done", done: "made" };
const MADE: Told<string> = { is: "done", done: "made" };

/** Two pieces of work are the same one when they begin with the same word. */
const keyOf = (wanted: string): string => wanted.split(" ")[0] ?? "";

function door() {
  const made: Fake[] = [];
  const turns = new Turns<string, string>({
    spawn: () => {
      const fake = new Fake();
      made.push(fake);
      return fake;
    },
    keyOf,
    patience: PATIENCE_MS,
  });
  /** Asks, and says what has come of it so far. */
  const ask = (wanted: string) => {
    const asking = turns.ask(wanted);
    const got: { answer: Told<string> | null } = { answer: null };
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
  return { ask, line: turns, made, worker };
}

/** Lets what a promise was answered with reach whoever waits for it. */
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
});

describe("the door to a worker that takes work in turns", () => {
  it("gives it one piece of work at a time, and the next when that has its answer", async () => {
    const { ask, made, worker } = door();
    const first = ask("one");
    const second = ask("two");
    expect(made).toHaveLength(1);
    expect(worker(0).work).toEqual(["one"]);

    worker(0).say({ is: "begun" });
    worker(0).say(DONE);
    await settle();
    expect(first.got.answer).toEqual(MADE);
    expect(second.got.answer).toBeNull();
    // The same worker goes on.
    expect(made).toHaveLength(1);
    expect(worker(0).work).toEqual(["one", "two"]);

    worker(0).say({ is: "done", done: "another" });
    await settle();
    expect(second.got.answer).toEqual({ is: "done", done: "another" });
  });

  it("ends a worker that says nothing for too long, tells that the work takes too long, and gives the next piece a new one", async () => {
    const { ask, made, worker } = door();
    const stuck = ask("stuck");
    const after = ask("after");
    worker(0).say({ is: "begun" });

    await vi.advanceTimersByTimeAsync(PATIENCE_MS - BEAT_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(stuck.got.answer).toBeNull();

    await vi.advanceTimersByTimeAsync(BEAT_MS);
    expect(worker(0).isClosed).toBe(true);
    expect(stuck.got.answer).toEqual({ is: "slow" });
    expect(made).toHaveLength(2);
    expect(worker(1).work).toEqual(["after"]);

    // What the ended one still says is not heard.
    worker(0).say(DONE);
    await settle();
    expect(after.got.answer).toBeNull();
    worker(1).say(DONE);
    await settle();
    expect(after.got.answer).toEqual(MADE);
  });

  it("does not do a piece of work again that was ended once, whatever else is asked with it: whoever asks is told at once", async () => {
    const { ask, line, made, worker } = door();
    ask("stuck");
    worker(0).say({ is: "begun" });
    await vi.advanceTimersByTimeAsync(PATIENCE_MS);
    expect(made).toHaveLength(1);

    // The same piece by its key, as a diagram is the same one in other colours.
    const again = ask("stuck otherwise");
    await settle();
    expect(again.got.answer).toEqual({ is: "slow" });
    // No worker was started for it, and none was kept busy.
    expect(made).toHaveLength(1);

    // Until somebody has it tried once more, and only that one time.
    line.forgive("stuck otherwise");
    ask("stuck");
    expect(worker(1).work).toEqual(["stuck"]);
    worker(1).say({ is: "begun" });
    await vi.advanceTimersByTimeAsync(PATIENCE_MS);
    const third = ask("stuck");
    await settle();
    expect(third.got.answer).toEqual({ is: "slow" });

    // Another piece is done as ever.
    const other = ask("other");
    expect(worker(2).work).toEqual(["other"]);
    worker(2).say(DONE);
    await settle();
    expect(other.got.answer).toEqual(MADE);
  });

  it("is patient with a worker that waits for a file, however long: one that is there says so", async () => {
    const { ask, worker } = door();
    const slowLine = ask("on a slow line");
    worker(0).say({ is: "begun" });
    worker(0).isIdle = true;
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(slowLine.got.answer).toBeNull();

    // From the moment it is busy, it has the time that every piece has.
    worker(0).isIdle = false;
    await vi.advanceTimersByTimeAsync(PATIENCE_MS - BEAT_MS);
    expect(worker(0).isClosed).toBe(false);
    await vi.advanceTimersByTimeAsync(BEAT_MS);
    expect(worker(0).isClosed).toBe(true);
    expect(slowLine.got.answer).toEqual({ is: "slow" });
  });

  it("does not count the time in which the worker's own file is still on its way", async () => {
    const { ask, worker } = door();
    const first = ask("first");
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).isClosed).toBe(false);
    expect(worker(0).posted).toEqual([{ is: "work", wanted: "first" }]);
    expect(first.got.answer).toBeNull();
  });

  it("asks nothing of the worker once it has no work", async () => {
    const { ask, worker } = door();
    ask("one");
    worker(0).say({ is: "begun" });
    worker(0).say(DONE);
    await vi.advanceTimersByTimeAsync(20 * PATIENCE_MS);
    expect(worker(0).posted).toHaveLength(1);
    expect(worker(0).isClosed).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("tells that the worker is lost when it breaks, and starts a new one for the next piece", async () => {
    const { ask, made, worker } = door();
    const first = ask("first");
    const second = ask("second");
    worker(0).breaks();
    await settle();
    expect(first.got.answer).toEqual({ is: "lost" });
    expect(worker(0).isClosed).toBe(true);
    expect(made).toHaveLength(2);
    expect(worker(1).work).toEqual(["second"]);
    expect(second.got.answer).toBeNull();

    // A piece that was lost is asked for again like any other.
    const again = ask("first");
    worker(1).say(DONE);
    await settle();
    expect(worker(1).work).toEqual(["second", "first"]);
    expect(again.got.answer).toBeNull();
  });

  it("tells the same where there are no workers", async () => {
    const turns = new Turns<string, string>({
      spawn: () => {
        throw new Error("No workers here");
      },
      keyOf,
      patience: PATIENCE_MS,
    });
    expect(await turns.ask("any").answer).toEqual({ is: "lost" });
  });

  it("never gives the worker a piece that was taken back while it waited its turn", async () => {
    const { ask, worker } = door();
    ask("one");
    const gone = ask("gone");
    ask("three");
    gone.drop();
    worker(0).say(DONE);
    await settle();
    expect(worker(0).work).toEqual(["one", "three"]);
  });
});
