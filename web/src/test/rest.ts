/**
 * What makes a test end at rest: nothing that it started goes on after it. Without this, a timer or
 * a request of one test runs in the next one, or after the last one, when the page it reaches for
 * is gone. `setup.ts` uses it around every test.
 */

import { vi } from "vitest";

import { allFetched } from "../lib/fetched-code";
import { answersSoFar, requestsSoFar } from "./api-mock";

/** The timers of the system, as they were before `watchTimers` and before any test faked them. */
const system = {
  setTimeout: globalThis.setTimeout,
  setInterval: globalThis.setInterval,
  clearTimeout: globalThis.clearTimeout,
};

const timeouts = new Set<Parameters<typeof clearTimeout>[0]>();
const intervals = new Set<ReturnType<typeof setInterval>>();
/** Those of `timeouts` that wait for no time: what they set off is due at once, and is not there yet. */
const soon = new Set<Parameters<typeof clearTimeout>[0]>();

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
      soon.delete(timer);
      callback(...rest);
    }, ms);
    timeouts.add(timer);
    if (ms === undefined || ms <= 0) soon.add(timer);
    return timer;
  });
  define("clearTimeout", (timer: Parameters<typeof clearTimeout>[0]) => {
    timeouts.delete(timer);
    soon.delete(timer);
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
  soon.clear();
  intervals.clear();
}

/** A moment of real time, which no test's fake clock holds up and `clearTimers` does not end. */
export function pause(ms: number): Promise<void> {
  return new Promise((resolve) => {
    system.setTimeout(resolve, ms);
  });
}

/**
 * How many turns of the event loop in a row nothing may move in, for `settle` to call it rest. Code
 * that passes something on without a request, a drawing or a timer takes a turn or two for it, as
 * React does between two drawings: this is several times that.
 */
const QUIET_TURNS = 12;

/** After so many turns something goes on for ever, and `settle` says so instead of waiting for it. */
const MOST_TURNS = 1000;

/** One turn of the event loop: every promise that is ready has been followed to its end by then. */
function aTurn(): Promise<void> {
  return new Promise((resolve) => {
    system.setTimeout(resolve, 0);
  });
}

/**
 * Waits until the code of a test that has ended asks nothing more. Its server refuses everything by
 * then, so each chain of requests ends at its next link: this is how many turns that takes.
 */
export async function askNothingMore(): Promise<void> {
  let quiet = 0;
  for (let turn = 0; quiet < QUIET_TURNS && turn < MOST_TURNS; turn += 1) {
    const before = requestsSoFar();
    await aTurn();
    quiet = requestsSoFar() === before ? quiet + 1 : 0;
  }
}

/** What of a test is seen to move: its requests, what it draws, and its timers of no length. */
function watchMoves(): { moved: () => string | null; end: () => void } {
  let drawn = 0;
  const page = new MutationObserver((changes) => {
    drawn += changes.length;
  });
  page.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  let requests = requestsSoFar() + answersSoFar();
  return {
    /** What has moved since the last look, or `null`. */
    moved: () => {
      const now = requestsSoFar() + answersSoFar();
      const seen = [
        now === requests ? null : "a request was made or answered",
        drawn + page.takeRecords().length === 0 ? null : "the page was drawn",
        soon.size === 0 ? null : "a timer of no length waits",
      ].find((one) => one !== null);
      requests = now;
      drawn = 0;
      return seen ?? null;
    },
    end: () => page.disconnect(),
  };
}

/**
 * Waits until what the test has set off is at rest, for a test that looks afterwards whether something
 * did *not* happen. It follows what would bring that thing: code that is being fetched is waited for,
 * and then the event loop turns until no request was made or answered, nothing was drawn and no timer
 * of no length waits, for `QUIET_TURNS` turns in a row. A chain of those is followed however long it
 * is, and a busy machine changes nothing about what is let through.
 *
 * It follows nothing else. A timer of some length has not run afterwards, and neither has what comes
 * from outside by another way: wait for that by name.
 */
export async function settle(): Promise<void> {
  const moves = watchMoves();
  try {
    let last = "nothing";
    let quiet = 0;
    for (let turn = 0; quiet < QUIET_TURNS; turn += 1) {
      if (turn === MOST_TURNS) {
        throw new Error(`it did not come to rest in ${MOST_TURNS} turns. Seen last: ${last}`);
      }
      await allFetched();
      await aTurn();
      const moved = moves.moved();
      quiet = moved === null ? quiet + 1 : 0;
      last = moved ?? last;
    }
  } finally {
    moves.end();
  }
}

/**
 * From here on the test has the clock of the page: `passes` puts it forward. The clock also goes by
 * itself as ever, so whatever waits for a moment in the meantime gets it and nothing has to be told.
 * Call it before the code that is to wait starts to: a timer that is there already is not held.
 */
export function holdClock(): void {
  vi.useFakeTimers({ shouldAdvanceTime: true });
}

/**
 * So much time passes at once on the clock that `holdClock` holds, and what that sets off comes to
 * rest, with what it leaves for the next moment.
 */
export async function passes(ms: number): Promise<void> {
  await vi.advanceTimersByTimeAsync(ms);
  await settle();
  await vi.advanceTimersByTimeAsync(0);
  await settle();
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
