import { beforeEach, describe, expect, it, vi } from "vitest";

import { type Held, held } from "@/test/held-reader";

import { colours, PATIENCE_MS } from "./colours";
import type { Token } from "./tokens";

vi.mock("./spawn", () => import("@/test/held-reader"));

const PIECES: Token[] = [{ from: 0, to: 5, kind: "keyword" }];

function worker(at: number): Held {
  const fake = held[at];
  if (!fake) throw new Error(`There is no worker ${at}`);
  return fake;
}

/** Asks, and says what has come of it so far: `undefined` is no answer yet. */
function ask(code: string) {
  const got: { tokens: readonly Token[] | string | undefined } = { tokens: undefined };
  void colours("java", code).colours.then((tokens) => {
    got.tokens = tokens;
  });
  return got;
}

const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
});

// One line for all of these tests, as a page has one: each test goes on where the last one ended.
describe("the colours of code that is only read", () => {
  it("are the pieces that the worker read, as it gave them", async () => {
    const got = ask("class A {}");
    expect(worker(0).given).toEqual([
      { is: "work", wanted: { grammar: "java", code: "class A {}" } },
    ]);
    worker(0).say({ is: "begun" });
    worker(0).say({ is: "done", done: PIECES });
    await settle();
    expect(got.tokens).toEqual(PIECES);
  });

  it("are none for code that the grammar gave up on", async () => {
    const got = ask("class B {}");
    worker(0).say({ is: "done", done: "unread" });
    await settle();
    expect(got.tokens).toBe("unread");
  });

  it("are none for code that keeps the worker for too long: that one is ended, and the code is not read again", async () => {
    const slow = ask("$$$$");
    const after = ask("class C {}");
    worker(0).say({ is: "begun" });
    await vi.advanceTimersByTimeAsync(PATIENCE_MS - 1);
    expect(worker(0).isClosed).toBe(false);
    expect(slow.tokens).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1);
    expect(worker(0).isClosed).toBe(true);
    expect(slow.tokens).toBe("slow");

    // The next code has a new worker, and its colours.
    expect(worker(1).given).toEqual([
      { is: "work", wanted: { grammar: "java", code: "class C {}" } },
    ]);
    worker(1).say({ is: "done", done: PIECES });
    await settle();
    expect(after.tokens).toEqual(PIECES);

    const again = ask("$$$$");
    await settle();
    expect(again.tokens).toBe("slow");
    expect(worker(1).given).toHaveLength(1);
  });

  it("are none when the worker breaks", async () => {
    const got = ask("class D {}");
    worker(1).breaks();
    await settle();
    expect(got.tokens).toBe("lost");
  });
});
