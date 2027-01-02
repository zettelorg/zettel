import { type Browser, expect, type Page, test } from "@playwright/test";

import {
  FRAME,
  goInto,
  heardWithoutLocks,
  openWith,
  result,
  STILL,
  type Written,
} from "./blocks-html-page.ts";
import { link, visitor, write } from "./public-links-page.ts";
import { ORIGIN, whoAmI } from "./support/app.ts";
import { pageIdOf } from "./support/pages.ts";
import { Sink } from "./support/sink.ts";

/**
 * What the tests of blocks that show something share, for a page that somebody without an account
 * reads by a public link: such a reader sees what the writer sees, by the same code, and nothing of a
 * source runs or connects for them either. Every engine holds an HTML block in its own way, and has
 * its own workers for what draws a diagram and for what reads code (`public-links-code.ts`), so those
 * tests are run in each: `public-links-html.spec.ts`, `…-firefox` and `…-webkit`.
 */

/** A diagram with this source, as Markdown. */
export const fence = (source: string): string => `\`\`\`mermaid\n${source}\n\`\`\``;

/** A diagram that was drawn: its picture, which a press shows large. */
export const picture = (page: Page) => page.getByRole("button", { name: /Show it large/ });

/** The member leaves the page, so nobody has it open. */
async function leave(page: Page): Promise<void> {
  await page.goto("/w/family/settings/links");
  await expect(page.getByRole("heading", { name: "Public links" })).toBeVisible();
}

/** Gives the page that the member has open a public link, and answers with its address. */
async function share(page: Page): Promise<string> {
  const { address } = await link(page, pageIdOf(page), "page");
  await leave(page);
  return address;
}

/** Somebody without an account opens the link, once the page says `seen`. */
async function arrive(browser: Browser, address: string, seen: string) {
  const theirs = await visitor(browser);
  const opened: string[] = [];
  const answered: string[] = [];
  theirs.page.on("popup", (other) => opened.push(other.url()));
  theirs.page.on("response", (response) => answered.push(response.url()));
  await theirs.page.goto(address);
  // A visitor reads what is settled, which a page that is open becomes a moment after it was written.
  await expect(async () => {
    await theirs.page.reload();
    await expect(theirs.page.getByRole("main").getByText(seen)).toBeVisible({ timeout: 2_000 });
  }).toPass({ timeout: 40_000 });
  return { ...theirs, opened, answered };
}

/** A page with these blocks, as a visitor has it. */
export async function visitBlocks(page: Page, browser: Browser, written: readonly Written[]) {
  await openWith(page, [{ line: "Above" }, ...written]);
  return arrive(browser, await share(page), "Above");
}

/** A page with this Markdown below a line of text, as a visitor has it. */
export async function visitMarkdown(page: Page, browser: Browser, markdown: string) {
  await openWith(page, [{ line: "Before" }]);
  await write(page, pageIdOf(page), `Above\n\n${markdown}`);
  return arrive(browser, await share(page), "Above");
}

/**
 * The same, written when the member has left the page. For a text that no editor should have open:
 * an editor reads the code of its own page in the page's thread, and slow code would hold the member's
 * page, which is not what a test of the visitor's page is about.
 */
export async function visitUnopened(page: Page, browser: Browser, markdown: string) {
  await openWith(page, [{ line: "Before" }]);
  const id = pageIdOf(page);
  await leave(page);
  await write(page, id, `Above\n\n${markdown}`);
  const { address } = await link(page, id, "page");
  return arrive(browser, address, "Above");
}

/** What of these addresses is not this server. A picture that is written out is no request. */
export const elsewhere = (asked: readonly string[]): string[] =>
  asked.filter((url) => !url.startsWith(`${ORIGIN}/`) && !url.startsWith("data:"));

/** What it asked of the API: the page of the link, and nothing else. */
export const ofTheApi = (asked: readonly string[]): string[] => [
  ...new Set(
    asked
      .map((url) => new URL(url).pathname)
      .filter((pathname) => pathname.startsWith("/api/"))
      .map((pathname) => pathname.replace(/^\/api\/shared\/[0-9a-f]+/, "/api/shared/{secret}")),
  ),
];

/**
 * Opens `source` as a page of another server in the same browser, where nothing holds it, and waits
 * until that server has heard `path` from it. Whatever a block on the visitor's page was going to ask
 * of that server, it asked before this page was opened: so it has arrived by now, if it ever will.
 */
export async function afterTheSameRoad(theirs: Page, sink: Sink, source: string, heard: string) {
  sink.page = source;
  const free = await theirs.context().newPage();
  await free.goto(`${sink.address}/page`);
  await expect.poll(() => sink.heard).toContain(heard);
  return free;
}

/** A script of a source that says it ran, in the one place where the test looks. */
const say = (who: string): string => `document.getElementById('said').textContent='${who}'`;

/**
 * A block with what runs, what a browser fetches by itself, links and a form, with another server at
 * `to`. It looks like this site asking for a password.
 */
const SOURCE = (to: string): string =>
  [
    `<p id="said">still</p><h1>Sign in to continue</h1>`,
    `<script>${say("a script")}; fetch("${to}/fetch", { mode: "no-cors" })</script>`,
    `<link rel="preconnect" href="${to}"><img src="${to}/picture" onerror="${say("a handler")}">`,
    `<a id="out" href="${to}/link" target="_top">out</a> <a id="in" href="/w/family" target="_top">into the app</a>`,
    `<form action="${to}/form" method="get" target="_top"><input id="secret" name="password" type="password">`,
    `<button id="send">Sign in</button></form>`,
  ].join("");

function shownAndHeld(): void {
  test("a visitor sees what an HTML block shows, and nothing of it runs, connects, or takes the page away", async ({
    page,
    browser,
  }) => {
    const sink = await Sink.open();
    try {
      const source = SOURCE(`${sink.address}/held`);
      const {
        page: theirs,
        asked,
        answered,
        sockets,
        opened,
      } = await visitBlocks(page, browser, [{ html: source }]);
      const text = theirs.getByRole("main");
      const block = result(theirs);
      // What the block shows, in the frame, under the word of this site for it. It is not its source.
      await expect(block.locator("h1")).toHaveText("Sign in to continue");
      await expect(text.getByText("HTML", { exact: true })).toBeVisible();
      await expect(theirs.getByText(STILL)).toBeVisible();
      await expect(text.locator("pre")).toHaveCount(0);
      // Nothing of the source is a part of the visitor's page, and nothing can be edited.
      await expect(theirs.locator("#said, #out, #in, #secret")).toHaveCount(0);
      await expect(text.locator("script, link, img, a, form")).toHaveCount(0);
      await expect(theirs.getByRole("button", { name: /actions|source|code/i })).toHaveCount(0);
      await expect(theirs.getByRole("slider")).toHaveCount(0);
      // In the frame nothing is left that runs or leads anywhere.
      await expect(
        block.locator("script, link, [onerror], [href], [action], [target]"),
      ).toHaveCount(0);
      // The page of the visitor and the one frame of the block, which is the empty page.
      expect(theirs.frames()).toHaveLength(2);
      expect(theirs.frames()[1]?.url()).toBe(`${ORIGIN}/sandbox/still`);

      // What the reader presses and types in it leads nowhere and is sent to nobody.
      const address = theirs.url();
      await goInto(theirs);
      await block.locator("#secret").fill("correct horse");
      for (const id of ["#out", "#in", "#send"]) await block.locator(id).click();
      await block.locator("#secret").press("Enter");

      // The same source as a page of that server runs, and reaches it. After that, nothing more can come.
      const free = await afterTheSameRoad(
        theirs,
        sink,
        SOURCE(`${sink.address}/free`),
        "/free/picture",
      );
      await expect(free.locator("#said")).not.toHaveText("still");
      await free.locator("#secret").fill("correct horse");
      await free.locator("#send").click();
      await expect.poll(() => sink.heard.join(" ")).toContain("/free/form?password=correct+horse");

      await expect(block.locator("#said")).toHaveText("still");
      await expect(block.locator("#secret")).toHaveValue("correct horse");
      expect(theirs.url()).toBe(address);
      expect(opened).toEqual([]);
      expect(sink.heard.filter((heard) => heard.startsWith("/held"))).toEqual([]);
      // Only this server answered the visitor's browser, and of its API the page that the link shows. A
      // browser may count as a request what the policy of the frame then refuses: what matters is what
      // got an answer, and what that other server heard.
      expect(elsewhere(answered)).toEqual([]);
      expect(ofTheApi(asked)).toEqual(["/api/shared/{secret}"]);
      expect(sockets).toEqual([]);
      await heardWithoutLocks(theirs, sink, "/held/picture");
    } finally {
      sink.close();
    }
  });
}

/** One small diagram of each kind that is drawn somewhere in the tests, the first with a name. */
const KINDS = [
  "flowchart LR\nA[Start] --> B[Done]\naccTitle: The way",
  'pie title Pets\n"Dogs" : 386\n"Cats" : 85',
  "sequenceDiagram\nAna->>Ben: Hello\nBen-->>Ana: Hi",
  "journey\ntitle A day\nsection Morning\nWake: 3: Me\nWork: 5: Me, Cat",
  "kanban\n  Todo\n    [Write]\n  Done\n    [Read]",
];

/** A few thousand characters that the library is busy with for minutes. */
const ENDLESS = `venn-beta\n${Array.from({ length: 300 }, (_, set) => `set S${set}`).join("\n")}`;

const TOO_SLOW = "This diagram takes too long to draw.";

function neverBusy(): void {
  test("a diagram that takes too long to draw leaves the page to its reader, and is its source in the end", async ({
    page,
    browser,
  }) => {
    const [first = "", ...others] = KINDS;
    const { page: theirs } = await visitMarkdown(
      page,
      browser,
      [first, ENDLESS, ...others].map(fence).join("\n\n"),
    );
    const text = theirs.getByRole("main");
    const words = text.getByText(TOO_SLOW);
    await expect(picture(theirs)).toHaveCount(1);
    // The second one is being drawn now, and the page does what its reader asks all the while.
    await picture(theirs).click();
    const dialog = theirs.getByRole("dialog", { name: "The way" });
    await expect(dialog.getByRole("img", { name: "The way" })).toBeVisible();
    await theirs.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    // It was still at it: neither ended, nor has a diagram after it had its turn.
    await expect(words).toHaveCount(0);
    await expect(picture(theirs)).toHaveCount(1);

    // Then it is ended, and is its source with the reason, and can be tried once more.
    await expect(words).toBeVisible({ timeout: 40_000 });
    await expect(text.locator("pre code")).toHaveText(ENDLESS);
    await expect(theirs.getByRole("button", { name: "Try again" })).toBeVisible();
    // The others waited their turn, and each kind is drawn by what this engine gives a worker.
    await expect(picture(theirs)).toHaveCount(KINDS.length);
    const wide = `Array.from(document.querySelectorAll("main img"), (image) => image.naturalWidth > 100)`;
    await expect.poll(() => theirs.evaluate(wide)).toEqual(KINDS.map(() => true));
    await expect(words).toHaveCount(1);
    // The worker that was ended is gone, with whatever it was still doing. The one after it is there.
    await expect.poll(() => theirs.workers().length).toBe(1);
  });
}

function keyboard(): void {
  test("the keyboard stays with the visitor's page until a press on a button of that page, and Escape gives it back", async ({
    page,
    browser,
  }) => {
    const { page: theirs } = await visitBlocks(page, browser, [
      { html: `<input id="i" accesskey="k" autofocus><button>b</button>` },
    ]);
    const field = result(theirs).locator("#i");
    await expect(field).toBeAttached();
    const frame = theirs.locator(FRAME);
    const enter = theirs.getByRole("button", { name: /^Use this block/ });

    // What is typed on the page, and the key that the block names for itself, do not go into it.
    await theirs.getByRole("heading", { level: 1 }).click();
    await theirs.keyboard.type("typed");
    await theirs.keyboard.press("Alt+k");
    await theirs.keyboard.press("Alt+Shift+k");
    await theirs.keyboard.type("more");
    await expect(frame).not.toBeFocused();
    await expect(field).toHaveValue("");
    // Tab stops at the button of the page that lies over the block, and goes past the block from there.
    await enter.focus();
    await theirs.keyboard.press("Tab");
    await expect(frame).not.toBeFocused();
    await theirs.keyboard.type("past");
    await expect(field).toHaveValue("");
    // Backwards from that button is where a browser has the block: Tab does not go into it that way either.
    await enter.focus();
    await theirs.keyboard.press("Shift+Tab");
    await expect(frame).not.toBeFocused();
    await theirs.keyboard.type("back");
    await expect(field).toHaveValue("");

    // In by that button, with the keyboard alone.
    await enter.focus();
    await theirs.keyboard.press("Enter");
    await expect(enter).toHaveCount(0);
    await expect(theirs.getByText("Escape leads back to the text.")).toBeVisible();
    await theirs.keyboard.press("Tab");
    await expect(field).toBeFocused();
    await theirs.keyboard.type("in");
    await expect(field).toHaveValue("in");

    // Out by the key that the page names, back to the button, and the keys are the page's again.
    await theirs.keyboard.press("Escape");
    await expect(enter).toBeFocused();
    await theirs.keyboard.press("Tab");
    await theirs.keyboard.type("out");
    await expect(field).toHaveValue("in");
  });
}

function sight(): void {
  test("the word HTML stays in sight over a block that looks like something else, below the bar of the page", async ({
    page,
    browser,
  }) => {
    const high = `<main style="margin:900px 0">Your session has ended</main>`;
    const { page: theirs } = await visitBlocks(page, browser, [
      { html: high, height: 2000 },
      ...Array.from({ length: 30 }, () => ({ line: "below" })),
    ]);
    await expect(result(theirs).locator("main")).toBeAttached();
    // As high as its writer made it, and never as high as the window.
    const window_ = theirs.viewportSize()?.height ?? 0;
    const frame = await theirs.locator(FRAME).boundingBox();
    expect(frame?.height).toBeGreaterThan(window_ * 0.5);
    expect(frame?.height).toBeLessThan(window_ * 0.75);
    // As far as one can scroll with the block still filling what is seen.
    const box = `document.querySelector("iframe").getBoundingClientRect()`;
    await theirs.evaluate(`scrollBy(0, ${box}.y + 100)`);
    await expect.poll(() => theirs.evaluate(`${box}.y < 0 && ${box}.bottom > 200`)).toBe(true);
    const word = theirs.getByRole("main").getByText("HTML", { exact: true });
    await expect(word).toBeInViewport({ ratio: 1 });
    const bar = await theirs.getByRole("banner").boundingBox();
    const head = await word.boundingBox();
    expect(head?.y).toBeGreaterThanOrEqual((bar?.y ?? 0) + (bar?.height ?? 0));
  });
}

/** What a frame is asked that only a page of this server could answer. */
const OURS = ["document.cookie", "localStorage", "parent.document.title"];

function signedIn(): void {
  test("a reader who is signed in to this server has the same frame, which is nobody's and cannot see their page", async ({
    page,
    browser,
  }) => {
    const { page: theirs } = await visitBlocks(page, browser, [
      { html: `<p id="said">still</p><script>${say("a script")}</script>` },
    ]);
    // The member, in the browser in which they are signed in, opens the address that the visitor has.
    await page.goto(theirs.url());
    expect((await whoAmI(page)).id).not.toBe("");
    const block = result(page);
    await expect(block.locator("#said")).toHaveText("still");
    await expect(page.getByText(STILL)).toBeVisible();
    await expect(block.locator("script")).toHaveCount(0);
    // The frame is the empty page, in an origin of its own: no cookie, nothing kept, and no way to the
    // page around it, in which the reader is signed in.
    const [, frame] = page.frames();
    if (frame === undefined) throw new Error("There is no frame");
    expect(page.frames()).toHaveLength(2);
    expect(frame.url()).toBe(`${ORIGIN}/sandbox/still`);
    expect(await frame.evaluate("self.origin")).toBe("null");
    for (const asked of OURS) {
      await expect(frame.evaluate(asked)).rejects.toThrow(
        /sandboxed|denied|SecurityError|cross-origin|insecure/i,
      );
    }
  });
}

/** Declares all of them for the engine of the file that calls this. */
export function framed(): void {
  shownAndHeld();
  neverBusy();
  signedIn();
  keyboard();
  sight();
}
