/**
 * For a test of what happens after an event, when a browser runs several things by itself and
 * promises no order between them. The test holds them back and runs them in the order it wants.
 */
import { act } from "@testing-library/react";
import { onTestFinished, vi } from "vitest";

export type Turn = "frame" | "timer";

/**
 * Holds back what a browser runs by itself after an event: what waits for the next frame, and
 * every timer of no length. The test runs them, in the order it wants. A browser promises no order
 * between the two, and on a busy machine either can come first.
 */
export function holdTurns() {
  const waiting = { frame: new Map<number, () => void>(), timer: new Map<number, () => void>() };
  const system = { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout };
  // Below every number of the system's own, so that one is never taken for the other.
  let last = 0;
  const hold = (turn: Turn, run: () => void) => {
    last -= 1;
    waiting[turn].set(last, run);
    return last;
  };
  vi.stubGlobal("requestAnimationFrame", (run: FrameRequestCallback) =>
    hold("frame", () => {
      run(performance.now());
    }),
  );
  vi.stubGlobal("cancelAnimationFrame", (id: number) => waiting.frame.delete(id));
  vi.stubGlobal("setTimeout", (run: (...given: unknown[]) => void, ms = 0, ...given: unknown[]) =>
    ms > 0
      ? system.setTimeout(run, ms, ...given)
      : hold("timer", () => {
          run(...given);
        }),
  );
  vi.stubGlobal("clearTimeout", (id: number) => {
    if (!waiting.timer.delete(id)) system.clearTimeout(id);
  });
  const run = (turn: Turn) => {
    const now = [...waiting[turn].values()];
    waiting[turn].clear();
    for (const one of now) one();
  };
  return {
    run,
    /** Gives the browser back, and runs what still waits, also what that sets off. */
    release: () => {
      vi.unstubAllGlobals();
      for (let round = 0; round < 20 && waiting.frame.size + waiting.timer.size > 0; round += 1) {
        run("timer");
        run("frame");
      }
    },
  };
}

/**
 * A menu that closes stays on the screen while it fades, as in a browser: jsdom knows no
 * animations, and takes it away at once. It is gone when the test says that the fading is over.
 */
export function holdClosing(): () => Promise<void> {
  let end: () => void = () => undefined;
  const finished = new Promise<void>((resolve) => {
    end = resolve;
  });
  Object.defineProperty(Element.prototype, "getAnimations", {
    configurable: true,
    value(this: Element) {
      return this.hasAttribute("data-closed") ? [{ finished }] : [];
    },
  });
  onTestFinished(() => {
    Reflect.deleteProperty(Element.prototype, "getAnimations");
  });
  return async () => {
    await act(async () => {
      end();
      await finished;
    });
  };
}

/** Both orders of a frame and a timer, for `it.each`. */
export const turnOrders: Turn[][] = [
  ["frame", "timer"],
  ["timer", "frame"],
];
