import { expect, test } from "@playwright/test";

import { visitUnopened } from "./public-links-shown.ts";
import { timeOf } from "./support/timing.ts";

/**
 * Code on the page that somebody without an account reads by a public link. Some code keeps a grammar
 * busy for seconds, and whoever writes a page chooses its code. So the page of a reader never reads
 * code in its own thread: a worker does, one block at a time, and the page has the code as it was
 * typed until its colours come. Every engine has its own workers, so this is run in each.
 */

/** The longest code that is read at all (`LONGEST_HIGHLIGHTED`). */
const LONGEST = 20_000;

/** How many blocks of slow code the page has. */
const SLOW = 12;

/** Code that the grammar of Java takes a second or two for: one sign again and again. Each differs by its end. */
const slow = (at: number): string => `${"$".repeat(LONGEST - 6)}${String(at).padStart(6, "0")}`;

/**
 * Code of some twenty thousand pieces: every sign is one of its own. Only the page's own thread can
 * make an element of each, so such code stays as it was typed (`MOST_PIECES`).
 */
const MANY = `[${"1,".repeat(LONGEST / 2 - 2)}1]`;

const fenced = (language: string, code: string): string => `\`\`\`${language}\n${code}\n\`\`\``;

const MARKDOWN = [
  fenced("js", "let first = 1"),
  "<details><summary>More</summary>\n\nBelow it\n\n</details>",
  ...Array.from({ length: SLOW }, (_, at) => fenced("java", slow(at))),
  fenced("json", MANY),
  fenced("js", "const last = 2"),
].join("\n\n");

/** How long a press may take to be answered, in milliseconds, while a worker reads slow code. */
const ANSWERED_WITHIN = 1_000;

/**
 * Run in the page, as text. From now on it knows the longest time in which the page's thread did
 * nothing that was asked of it, and at every press which code had its colours and how large each
 * block of code was.
 */
const WATCH = `
  (() => {
    const codes = () => [...document.querySelectorAll("main pre")];
    const watched = { longest: 0, presses: [] };
    window.watched = watched;
    let last = performance.now();
    setInterval(() => {
      const now = performance.now();
      watched.longest = Math.max(watched.longest, now - last);
      last = now;
    }, 10);
    addEventListener("click", () => {
      watched.presses.push(codes().map((code) => code.querySelector("[class^=tok-]") !== null));
    }, { capture: true });
    window.sizes = () => codes().map((code) => {
      const { width, height } = code.getBoundingClientRect();
      return [width, height];
    });
    watched.sizes = window.sizes();
  })();
  undefined;
`;

const FOLDED = `document.querySelector("main button[aria-expanded]").getAttribute("aria-expanded") === "false"`;

/** Declares the test for the engine of the file that calls this. */
export function reads(): void {
  test("code that takes long to read leaves the page to its reader: a worker reads it, and a press is answered meanwhile", async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000);
    const { page: theirs, asked } = await visitUnopened(page, browser, MARKDOWN);
    const text = theirs.getByRole("main");
    const codes = text.locator("pre code");
    // All of it is there at once, as it was typed.
    await expect(codes).toHaveCount(SLOW + 3);
    await expect(codes.nth(1)).toHaveText(slow(0));
    // The first has its colours: the worker has the slow ones now.
    await expect(codes.first().locator(".tok-keyword")).toHaveText("let");
    await theirs.evaluate(WATCH);

    const twist = text.getByRole("button", { name: "Show what is below" });
    const waited = await timeOf(theirs, {
      event: "click",
      act: () => twist.click(),
      holds: FOLDED,
    });
    await expect(text.getByText("Below it")).toBeHidden();
    // When the press came, the code after the slow ones still waited its turn. So the press was
    // answered while slow code was being read, and this is how long its reader waited for it.
    const [pressed] = await theirs.evaluate<boolean[][]>("window.watched.presses");
    expect(pressed?.at(0)).toBe(true);
    expect(pressed?.at(-1)).toBe(false);
    expect(waited).toBeLessThan(ANSWERED_WITHIN);

    // The slow ones are read or given up, one after another, and then the last has its colours.
    await expect(codes.last().locator(".tok-keyword")).toHaveText("const", { timeout: 120_000 });
    await expect(codes.nth(SLOW)).toHaveText(slow(SLOW - 1));
    // The code of too many pieces had its turn before the last, and is as it was typed.
    await expect(codes.nth(SLOW + 1)).toHaveText(MANY);
    await expect(codes.nth(SLOW + 1).locator("span")).toHaveCount(0);
    const watched = await theirs.evaluate<{ longest: number; sizes: number[][] }>("window.watched");
    console.log(
      `a press was answered in ${waited.toFixed(0)} ms, and the page was never held longer than ` +
        `${watched.longest.toFixed(0)} ms`,
    );
    // In all that time the page's thread was never held for long.
    expect(watched.longest).toBeLessThan(ANSWERED_WITHIN);
    // Colours move nothing: each block of code is as large as it was plain.
    expect(await theirs.evaluate("window.sizes()")).toEqual(watched.sizes);
    // The page itself never had the grammars. They are in the file of a worker. On a slow machine
    // a worker was ended for each slow block and the next block got a new one: the ended ones are
    // gone, and one is there.
    expect(asked.filter((url) => /tokeniz/i.test(url))).toEqual([]);
    await expect
      .poll(() => theirs.workers().map((worker) => new URL(worker.url()).pathname))
      .toEqual([expect.stringMatching(/^\/assets\/worker-/)]);
  });
}
