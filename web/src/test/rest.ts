/**
 * What makes a test end at rest: nothing that it started goes on after it. Without this, a timer or
 * a request of one test runs in the next one, or after the last one, when the page it reaches for
 * is gone. `setup.ts` uses it around every test.
 */

/** The timers of the system, as they were before `watchTimers` and before any test faked them. */
const system = {
  setTimeout: globalThis.setTimeout,
  setInterval: globalThis.setInterval,
  clearTimeout: globalThis.clearTimeout,
};

const timeouts = new Set<Parameters<typeof clearTimeout>[0]>();
const intervals = new Set<ReturnType<typeof setInterval>>();

/** Above zero while the page itself is setting a timer for its next frame. */
let framing = 0;

/** Whether no test is running, so that a timer set now could only run in a later one, or after all. */
let resting = false;

/**
 * Between tests, a timer that some code sets never runs its callback. Code of an ended test can still
 * get that far: a screen whose module arrives late goes on to draw itself.
 */
export function restTimers(isResting: boolean): void {
  resting = isResting;
}

const nothing = () => undefined;

/**
 * Notes every timer that is set from now on, by whatever code, so that `clearTimers` can end
 * those that a test leaves behind. Called once for a test file.
 *
 * Not the timer behind `requestAnimationFrame`: it belongs to the page, which ends it with itself.
 * Libraries keep one list of what waits for the next frame for as long as they are loaded, and a
 * frame that never came would leave that list waiting through every later test of the file.
 */
export function watchTimers(): void {
  const define = (name: string, value: unknown) => {
    Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  };
  type Callback = (...given: unknown[]) => void;
  define("setTimeout", (callback: Callback, ms?: number, ...rest: unknown[]) => {
    if (resting && framing === 0) return system.setTimeout(nothing, 0);
    if (framing > 0) return system.setTimeout(callback, ms, ...rest);
    // One that has run is forgotten, with all that its callback holds: a long test sets very many.
    const timer = system.setTimeout(() => {
      timeouts.delete(timer);
      callback(...rest);
    }, ms);
    timeouts.add(timer);
    return timer;
  });
  define("clearTimeout", (timer: Parameters<typeof clearTimeout>[0]) => {
    timeouts.delete(timer);
    system.clearTimeout(timer);
  });
  define("setInterval", (...args: Parameters<typeof setInterval>) => {
    if (resting && framing === 0) return system.setTimeout(nothing, 0);
    const timer = system.setInterval(...args);
    if (framing === 0) intervals.add(timer);
    return timer;
  });
  const nextFrame = globalThis.requestAnimationFrame;
  define("requestAnimationFrame", (callback: FrameRequestCallback) => {
    framing += 1;
    try {
      return nextFrame(callback);
    } finally {
      framing -= 1;
    }
  });
}

/** How many timers are kept in mind to be ended later. */
export function heldTimers(): number {
  return timeouts.size + intervals.size;
}

/** Ends every timer that was set since the last time and may still run. */
export function clearTimers(): void {
  for (const timer of timeouts) clearTimeout(timer);
  for (const timer of intervals) clearInterval(timer);
  timeouts.clear();
  intervals.clear();
}

/** A moment of real time, which no test's fake clock holds up and `clearTimers` does not end. */
export function pause(ms: number): Promise<void> {
  return new Promise((resolve) => {
    system.setTimeout(resolve, ms);
  });
}

/** How many turns of the event loop `settle` lets pass: more than any chain of answers in a test is long. */
const SETTLE_TURNS = 12;

/**
 * Lets everything run that is ready to run: what an answer sets off, what that draws, and whatever
 * waits for no time. For a test that looks afterwards whether something did *not* happen. It counts
 * turns of the event loop and no time, so a busy machine changes nothing about what it lets through.
 * A timer of some length has not run afterwards.
 */
export async function settle(): Promise<void> {
  for (let turn = 0; turn < SETTLE_TURNS; turn += 1) {
    await new Promise((resolve) => {
      system.setTimeout(resolve, 0);
    });
  }
}

const endings = new Set<() => unknown>();

/**
 * For a helper that starts something which outlives a component, such as the app's query cache:
 * `whenTestEnds(() => queryClient.clear())`. It runs once, after the test's server has stopped
 * answering, so whatever it sets off is refused and not carried into the next test.
 */
export function whenTestEnds(ending: () => unknown): void {
  endings.add(ending);
}

/** Runs what was registered, each once. One that fails does not keep the others from running. */
export async function runEndings(): Promise<void> {
  const all = [...endings];
  endings.clear();
  await Promise.allSettled(all.map((ending) => Promise.resolve().then(ending)));
}
