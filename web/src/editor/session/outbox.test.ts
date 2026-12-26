import { afterEach, describe, expect, it, vi } from "vitest";

import { CompositionGate } from "../collab/composition";
import { Outbox } from "./outbox";
import { UNSAVED_AFTER } from "./save-state";

const clock = vi.hoisted(() => ({ now: 0 }));
vi.mock("@/lib/elapsed", () => ({ elapsed: () => clock.now }));

afterEach(() => vi.useRealTimers());

describe("the moment at which a page says that a change is not saved", () => {
  it("is not missed when the timer comes a moment early by the clock that the page reads", () => {
    vi.useFakeTimers();
    clock.now = 0;
    const gate = new CompositionGate();
    /** What the page would say each time it is asked: whether the change has waited too long. */
    const late: boolean[] = [];
    const outbox: Outbox = new Outbox({
      gate: () => gate,
      socket: () => null,
      changed: () => {
        late.push(clock.now - (outbox.since ?? clock.now) >= UNSAVED_AFTER);
        // Looking takes a moment too.
        clock.now += 1;
      },
    });
    outbox.edited(Uint8Array.of(0, 0));
    late.length = 0;
    // The timer of the browser fires, and the page's clock is half a millisecond behind it.
    clock.now = UNSAVED_AFTER - 0.5;
    vi.advanceTimersByTime(UNSAVED_AFTER);
    expect(late).not.toContain(true);
    clock.now = UNSAVED_AFTER + 0.5;
    vi.advanceTimersByTime(1);
    expect(late.at(-1)).toBe(true);
    outbox.close();
  });
});
