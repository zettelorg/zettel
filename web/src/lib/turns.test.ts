import { describe, expect, it } from "vitest";

import { createTurns } from "./turns";

/** Work that goes on until it is told to end. */
function work(name: string, begun: string[]) {
  let end: () => void = () => undefined;
  const done = new Promise<void>((resolve) => {
    end = resolve;
  });
  const run = async () => {
    begun.push(name);
    await done;
    return name;
  };
  return { run, end };
}

const never = new AbortController().signal;

describe("turns", () => {
  it("lets so many run, and the others in the order in which they came", async () => {
    const inTurn = createTurns(2);
    const begun: string[] = [];
    const all = ["a", "b", "c", "d"].map((name) => work(name, begun));
    const results = all.map(({ run }) => inTurn(run, never));
    await Promise.resolve();
    expect(begun).toEqual(["a", "b"]);
    all[1]?.end();
    await expect(results[1]).resolves.toBe("b");
    expect(begun).toEqual(["a", "b", "c"]);
    for (const { end } of all) end();
    await expect(Promise.all(results)).resolves.toEqual(["a", "b", "c", "d"]);
  });

  it("goes on after work that fails", async () => {
    const inTurn = createTurns(1);
    const failed = inTurn(() => Promise.reject(new Error("no")), never);
    const next = inTurn(() => Promise.resolve("yes"), never);
    await expect(failed).rejects.toThrow("no");
    await expect(next).resolves.toBe("yes");
  });

  it("never begins what was given up, and gives its turn to nobody's loss", async () => {
    const inTurn = createTurns(1);
    const begun: string[] = [];
    const [first, second, third] = ["a", "b", "c"].map((name) => work(name, begun));
    if (!first || !second || !third) throw new Error("three");
    const stop = new AbortController();
    const running = inTurn(first.run, never);
    const givenUp = inTurn(second.run, stop.signal);
    const last = inTurn(third.run, never);
    stop.abort();
    await expect(givenUp).rejects.toBe(stop.signal.reason);
    await expect(inTurn(second.run, stop.signal)).rejects.toBe(stop.signal.reason);
    first.end();
    third.end();
    await expect(Promise.all([running, last])).resolves.toEqual(["a", "c"]);
    expect(begun).toEqual(["a", "c"]);
  });
});
