import { expect, test } from "@playwright/test";

import {
  FRAME,
  goInto,
  line,
  openWith,
  putBlocks,
  result,
  STILL,
  typeIn,
} from "./blocks-html-page.ts";
import { openPage } from "./blocks-page.ts";
import { Sink } from "./support/sink.ts";

/**
 * A block shows HTML and nothing of it runs, connects or is looked up. Every engine holds that in
 * its own way, so the tests are run in each: `blocks-html-walls.spec.ts`, `…-firefox` and `…-webkit`.
 */

/** A script of a source that says it ran, in the one place where the test looks. */
const say = (who: string): string => `document.getElementById('said').textContent='${who}'`;

/**
 * Every way that a source has of running something, or of reaching another server without running
 * anything, with that server at `to`.
 */
const SOURCE = (to: string): string => `<meta http-equiv="refresh" content="0;url=${to}/refresh">
<base href="${to}/base/" target="_blank"><link rel="stylesheet" href="${to}/sheet"><link rel="preconnect" href="${to}">
<style>@import "${to}/import"; body { background: url(${to}/ground) }</style>
<p id="said">still</p>
<script>${say("a script")}; fetch("${to}/fetch", { mode: "no-cors" })</script><script src="${to}/script"></script>
<img src="${to}/picture" onerror="${say("a handler")}">
<svg width="20" height="20"><script>${say("a script in a drawing")}</script><image href="${to}/drawn" width="5" height="5"/></svg>
<a id="address" href="javascript:${say("an address")}">an address</a> <a id="out" href="${to}/link" ping="${to}/ping">out</a>
<a id="in" href="#said">in</a>
<iframe srcdoc="<link rel=preconnect href=${to}><img src=${to}/framed><script>parent.${say("a frame")}</script>"></iframe>
<iframe src="${to}/frame"></iframe><object data="${to}/object"></object><embed src="${to}/embed">
<div id="host"><template shadowrootmode="open"><img src="${to}/root" onerror="${say("a handler in a root")}"><script>${say("a script in a root")}</script></template></div>
<form action="${to}/form"><input name="q"><button id="send" formaction="javascript:${say("a form")}">send</button></form>`;

/** What reaches that server from the same source as an ordinary page, where nothing holds it. */
const FREELY = ["/sheet", "/import", "/fetch", "/script", "/picture", "/drawn", "/framed", "/root"];

/** What may stand in a frame: nothing that runs, loads a page or names an address. */
const NOT_THERE =
  "script, link, base, meta[http-equiv], iframe, object, embed, [onerror], [href]:not([href^='#']), [action], [formaction]";

function nothingRuns(): void {
  test("no script, handler, address, refresh, frame or root of a source runs or connects anything", async ({
    context,
    page,
  }) => {
    const sink = await Sink.open();
    try {
      const opened: string[] = [];
      const answered: string[] = [];
      context.on("page", (other) => opened.push(other.url()));
      // A browser may count as a request what its policy then refuses. What matters is what got an answer.
      page.on("response", (response) => {
        if (response.frame() !== page.mainFrame()) answered.push(new URL(response.url()).pathname);
      });
      await openWith(page, [{ line: "one" }, { html: SOURCE(sink.address) }]);
      const block = result(page);
      const said = block.locator("#said");
      await expect(said).toHaveText("still");
      // The reader is told so, and is offered no way to let them run.
      await expect(page.getByText(STILL)).toBeVisible();
      await expect(page.getByRole("button", { name: /script/i })).toHaveCount(0);
      await page.getByRole("button", { name: "HTML actions" }).click();
      await expect(page.getByRole("menuitem").first()).toBeVisible();
      await expect(page.getByRole("menuitem", { name: /script|run/i })).toHaveCount(0);
      await page.keyboard.press("Escape");

      // Nothing that would run, load a page of its own or lead away stands there any more.
      await expect(block.locator(NOT_THERE)).toHaveCount(0);
      const inBlock = (asks: string) => block.locator("body").evaluate(asks);
      expect(await inBlock(`document.getElementById("host").shadowRoot`)).toBeNull();
      // The page of the app and the one frame of the block.
      expect(page.frames()).toHaveLength(2);

      // What the reader presses in it leads nowhere and opens nothing, with a key held or without.
      const address = page.url();
      await goInto(page);
      for (const id of ["#address", "#out", "#send"]) await block.locator(id).click();
      for (const id of ["#out", "#in"]) {
        await block.locator(id).click({ modifiers: ["ControlOrMeta"] });
        await block.locator(id).click({ modifiers: ["Shift"] });
        await block.locator(id).click({ button: "middle" });
      }
      // But for a place in the source itself.
      await block.locator("#in").click();
      await expect.poll(() => inBlock("location.hash")).toBe("#said");
      await page.evaluate(
        "new Promise((end) => requestAnimationFrame(() => setTimeout(end, 300)))",
      );
      await expect(said).toHaveText("still");
      expect(opened).toEqual([]);
      expect(page.url()).toBe(address);
      expect(answered).toEqual(["/sandbox/still"]);
      expect(sink.heard).toEqual([]);
      expect(sink.connected).toBe(0);

      // The same source as a page of that server reaches it in each of those ways.
      sink.page = SOURCE(sink.address);
      const free = await context.newPage();
      await free.goto(`${sink.address}/page`);
      for (const path of FREELY) await expect.poll(() => sink.heard).toContain(path);
    } finally {
      sink.close();
    }
  });
}

/** Names that stand where the empty page looks for what it asks of a document and of an element. */
const NAMED = `<img name="documentElement" alt=""><img name="querySelectorAll" alt="">
<form>${["attributes", "localName", "getAttribute", "removeAttributeNode", "matches", "remove"]
  .map((name) => `<input name="${name}">`)
  .join("")}</form>
<a href="https://example.org" onclick="0">out</a><div style="height: 240px"></div>`;

function names(): void {
  test("a source whose parts are named like what is asked of them is taken apart all the same", async ({
    page,
  }) => {
    await openWith(page, [{ line: "one" }, { html: NAMED }]);
    // It was gone through to its end: it is known to have a script, and how high it is.
    await expect(page.getByText(STILL)).toBeVisible();
    const height = page.getByRole("slider", { name: "Height" });
    await expect
      .poll(async () => Number(await height.getAttribute("aria-valuenow")))
      .toBeGreaterThan(240);
  });
}

function keyboard(): void {
  test("what somebody types stays where they are: in the page, or in the block they went into", async ({
    page,
  }) => {
    const field = result(page).locator("#i");
    await openWith(page, [{ html: `<input id="i" autofocus>` }, { line: "one" }, { line: "two" }]);
    await expect(field).toBeAttached();
    await typeIn(page, 0, " words");
    // Tab moves a line in, and the keyboard with it nowhere.
    await line(page, 1).click();
    await page.keyboard.press("End");
    await page.keyboard.press("Tab");
    await page.keyboard.type(" more", { delay: 25 });
    await expect(line(page, 0)).toHaveText("one words");
    await expect(line(page, 1)).toHaveText("two more");
    await expect(field).toHaveValue("");

    // In by the keyboard alone, and out by a press beside the block. Tab goes past it.
    const enter = page.getByRole("button", { name: /^Use this block/ });
    await enter.focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("slider", { name: "Height" })).toBeFocused();
    await enter.focus();
    await page.keyboard.press("Enter");
    // Our button has gone: it lies over the block only while the reader is not in it.
    await expect(enter).toHaveCount(0);
    await expect(page.getByText("Escape leads back to the text.")).toBeVisible();
    await page.keyboard.press("Tab");
    await expect(field).toBeFocused();
    await page.keyboard.type("in");
    await expect(field).toHaveValue("in");
    await typeIn(page, 0, " and out");
    await expect(line(page, 0)).toHaveText("one words and out");
    await expect(field).toHaveValue("in");

    // In by a press on that button, out by the key that it names.
    await goInto(page);
    await field.click();
    await page.keyboard.press("End");
    await page.keyboard.type("!");
    await expect(field).toHaveValue("in!");
    await page.keyboard.press("Escape");
    await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
    await typeIn(page, 0, "!");
    await expect(line(page, 0)).toHaveText("one words and out!");
    await expect(field).toHaveValue("in!");
  });
}

function sight(): void {
  test("a block is as high as what it shows, and anybody who changes the source sees that at once", async ({
    page,
  }) => {
    const tall = (height: number) =>
      `<style>body { margin: 0 }</style><div style="height: ${height}px">tall</div>`;
    await openWith(page, [{ line: "one" }, { html: tall(150) }]);
    const height = page.getByRole("slider", { name: "Height" });
    await expect(height).toHaveAttribute("aria-valuenow", "150");
    // A program replaces the source, and keeps the block with its id.
    await putBlocks(page, [{ line: "one" }, { html: tall(320) }]);
    await expect(height).toHaveAttribute("aria-valuenow", "320");
    await expect(page.locator(FRAME)).toHaveCount(1);
  });

  test("the word HTML stays in sight over a block that looks like something else", async ({
    page,
  }) => {
    await openPage(page);
    const high = `<main style="margin:900px 0">Your session has ended</main>`;
    await putBlocks(page, [
      { line: "one" },
      { html: high, height: 2000 },
      ...Array.from({ length: 30 }, () => ({ line: "below" })),
    ]);
    await expect(result(page).locator("main")).toBeAttached();
    const window_ = page.viewportSize()?.height ?? 0;
    const frame = await page.locator(FRAME).boundingBox();
    expect(frame?.height).toBeLessThan(window_ * 0.75);
    // As far as one can scroll with the block still filling what is seen.
    const box = `document.querySelector("iframe").getBoundingClientRect()`;
    await page.evaluate(`document.querySelector("main").scrollTop += ${box}.y + 100`);
    await expect.poll(() => page.evaluate(`${box}.y < 0 && ${box}.bottom > 200`)).toBe(true);
    await expect(page.getByText("HTML", { exact: true })).toBeInViewport({ ratio: 1 });
  });
}

/** Declares all of them for the engine of the file that calls this. */
export function walls(): void {
  nothingRuns();
  names();
  keyboard();
  sight();
}
