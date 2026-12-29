import { loadavg } from "node:os";

import { expect, type Page } from "@playwright/test";

/**
 * Run in the page, as text, because these tests are compiled without the browser's types. It waits for
 * the next event of this kind, and from then on looks in every frame whether `holds`. The time ends when that
 * frame has been drawn: a timer set in a frame runs after it.
 */
const watch = (event: string, holds: string) => `
  window.timed = new Promise((resolve) => {
    addEventListener(${JSON.stringify(event)}, ({ timeStamp }) => {
      const look = () => {
        if (${holds}) setTimeout(() => resolve(performance.now() - timeStamp));
        else requestAnimationFrame(look);
      };
      requestAnimationFrame(look);
    }, { capture: true, once: true });
  });
  undefined;
`;

/** Everything there is about one thing that a person waits for. */
export interface Wait {
  /** The event in the browser from which the time counts. */
  event: "beforeinput" | "keydown" | "click";
  /** What does it. */
  act: () => Promise<void>;
  /** An expression that is true in the page once the person sees what they wait for. */
  holds: string;
}

/** How long a person waits for it, in milliseconds, without what the test itself needs. */
export async function timeOf(page: Page, { event, act, holds }: Wait): Promise<number> {
  // It must not be there already, or the time says nothing.
  expect(await page.evaluate(holds), `already there: ${holds}`).toBe(false);
  await page.evaluate(watch(event, holds));
  await act();
  return Number(await page.evaluate("window.timed"));
}

/**
 * Run in the page, as text. From now on the page knows the longest time in which its thread did
 * nothing that was asked of it: a timer that is due every 10 ms says how late it was. `heldSince()`
 * answers with that time since it was asked last.
 */
const HOLDS = `
  (() => {
    let held = 0;
    let last = performance.now();
    setInterval(() => {
      const now = performance.now();
      held = Math.max(held, now - last);
      last = now;
    }, 10);
    window.heldSince = () => {
      const most = held;
      held = 0;
      return most;
    };
  })();
  undefined;
`;

/** Asked after two frames, so that what the page drew last is counted. */
const HELD = `
  new Promise((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(() => resolve(window.heldSince()))));
  })
`;

/** Begins to watch how long the thread of the page is held. It ends when the page is left. */
export async function watchHolds(page: Page): Promise<void> {
  await page.evaluate(HOLDS);
}

/** The longest time for which the thread of the page was held since this was asked last, in milliseconds. */
export async function longestHold(page: Page): Promise<number> {
  return Number(await page.evaluate(HELD));
}

/** How long the thread of a page may be held, in milliseconds, while it shows what somebody else wrote. */
export const HELD_AT_MOST = 1_000;

/** How many times each thing is done. */
export const RUNS = 20;

/** How many times over its budget a time may be: 3 in CI, whose machines have other work to do. */
const factor = Number(process.env["BUDGET_FACTOR"] ?? "3");

const inOrder = (times: readonly number[]) => times.toSorted((a, b) => a - b);
const at = (times: readonly number[], part: number) =>
  inOrder(times)[Math.ceil(times.length * part) - 1] ?? Number.NaN;

/** Prints the times and fails when 19 of 20 are not within the budget, in milliseconds. */
export function expectWithin(what: string, budget: number, times: readonly number[]): void {
  const [half, most] = [at(times, 0.5), at(times, 0.95)];
  const load = loadavg()[0] ?? 0;
  console.log(
    `${what}: half within ${half.toFixed(0)} ms, 95% within ${most.toFixed(0)} ms ` +
      `(budget ${String(budget)} ms, load ${load.toFixed(0)})`,
  );
  expect(times.length).toBe(RUNS);
  expect(most, `${what}: 95% of ${String(RUNS)} runs, in ms`).toBeLessThanOrEqual(budget * factor);
}
