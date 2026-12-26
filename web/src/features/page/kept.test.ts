import { describe, expect, it } from "vitest";

import { Kept, type Settles } from "./kept";

/** Something that is unsettled until the test says otherwise. */
class Work implements Settles {
  busy = false;
  readonly #listeners = new Set<() => void>();
  settled = () => !this.busy;
  subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };
  set(busy: boolean) {
    this.busy = busy;
    for (const listener of [...this.#listeners]) listener();
  }
  get watched() {
    return this.#listeners.size;
  }
}

describe("what is kept until it has settled", () => {
  it("is one session for a key, whoever asks", () => {
    const kept = new Kept<Work>();
    const first = kept.get("a", () => new Work());
    const release = kept.hold("a", first);
    expect(kept.get("a", () => new Work())).toBe(first);
    expect(kept.get("b", () => new Work())).not.toBe(first);
    release();
  });

  it("is dropped when nobody shows it and it has come to rest", () => {
    const kept = new Kept<Work>();
    const work = kept.get("a", () => new Work());
    kept.hold("a", work)();
    expect(kept.size).toBe(0);
    expect(kept.get("a", () => new Work())).not.toBe(work);
  });

  it("outlives its screen while it has something to finish, and is found by the screen that comes back", () => {
    const kept = new Kept<Work>();
    const work = kept.get("a", () => new Work());
    const release = kept.hold("a", work);
    work.set(true);
    release();
    expect(kept.size).toBe(1);
    // Back before it is done: the same session, and it is kept on.
    const again = kept.get("a", () => new Work());
    expect(again).toBe(work);
    const releaseAgain = kept.hold("a", again);
    work.set(false);
    expect(kept.size).toBe(1);
    releaseAgain();
    expect(kept.size).toBe(0);
  });

  it("is dropped in the moment it settles, and is watched no longer", () => {
    const kept = new Kept<Work>();
    const work = kept.get("a", () => new Work());
    const release = kept.hold("a", work);
    work.set(true);
    release();
    release();
    expect(work.watched).toBe(1);
    work.set(false);
    expect(kept.size).toBe(0);
    expect(work.watched).toBe(0);
  });

  it("forgets a session that was made for a screen which never showed it", () => {
    const kept = new Kept<Work>();
    kept.get("a", () => new Work());
    kept.get("b", () => new Work());
    expect(kept.size).toBe(1);
  });

  it("keeps the session a screen holds, also when it was dropped in between", () => {
    const kept = new Kept<Work>();
    const work = kept.get("a", () => new Work());
    // A screen is shown, taken away and shown again in one go, as React does in development.
    kept.hold("a", work)();
    const release = kept.hold("a", work);
    expect(kept.get("a", () => new Work())).toBe(work);
    release();
  });

  it("lists what it keeps, shown or not, and keeps nothing once it is cleared", () => {
    const kept = new Kept<Work>();
    const shown = kept.get("a", () => new Work());
    const release = kept.hold("a", shown);
    const left = kept.get("b", () => new Work());
    left.set(true);
    kept.hold("b", left)();
    expect(kept.all()).toEqual([shown, left]);
    kept.clear();
    expect(kept.all()).toEqual([]);
    // Whoever still held one lets go of nothing.
    release();
    left.set(false);
    expect(kept.size).toBe(0);
  });
});
