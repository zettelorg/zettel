import { expect, test } from "@playwright/test";

import {
  FRAME,
  goInto,
  heardWithoutLocks,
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

/** A picture that is written out. */
const PICTURE = "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";

/**
 * Every way that a source has of running something, or of reaching another server without running
 * anything, with that server at `to`.
 */
const SOURCE = (to: string): string => `<meta http-equiv="refresh" content="0;url=${to}/refresh">
<meta name="color-scheme" http-equiv="refresh" content="0;url=${to}/scheme"><meta name="referrer" content="unsafe-url">
<meta name="color-scheme" content="light dark">
<base href="${to}/base/" target="_blank"><link rel="stylesheet" href="${to}/sheet"><link rel="preconnect" href="${to}">
<style>@import "${to}/import"; body { background: url(${to}/ground) }</style>
<p id="said">still</p>
<script>${say("a script")}; fetch("${to}/fetch", { mode: "no-cors" })</script><script src="${to}/script"></script>
<img src="${to}/picture" onerror="${say("a handler")}">
<svg width="20" height="20"><script>${say("a script in a drawing")}</script><image href="${to}/drawn" width="5" height="5"/>
<image id="kept" href="${PICTURE}" width="5" height="5"/><a href="#said" xlink:show="new"><set attributeName="target" to="_blank"/><rect width="5" height="5"/></a></svg>
<a id="address" href="javascript:${say("an address")}">an address</a> <a id="out" href="${to}/link" ping="${to}/ping" target="_blank" download attributionsrc="${to}/told">out</a>
<iframe srcdoc="<link rel=preconnect href=${to}><img src=${to}/framed><script>parent.${say("a frame")}</script>"></iframe>
<iframe src="${to}/frame"></iframe><object data="${to}/object"></object><embed src="${to}/embed">
<div id="host"><template shadowrootmode="open"><img src="${to}/root" onerror="${say("a handler in a root")}"><script>${say("a script in a root")}</script></template></div>
<math><maction actiontype="statusline#${to}/line"><mtext>formula</mtext></maction></math>
<form action="${to}/form" target="_blank"><input name="q" accesskey="k" autofocus><button id="send" formaction="javascript:${say("a form")}">send</button></form>`;

/** What reaches that server from the same source as an ordinary page, where nothing holds it. */
const FREELY = ["/sheet", "/import", "/fetch", "/script", "/picture", "/drawn", "/framed", "/root"];

/** What may stand in a frame: nothing that runs, loads a page, names an address or acts on the browser. */
const NOT_THERE = [
  "script, link, base, meta:not([name='color-scheme']), meta[http-equiv], iframe, object, embed",
  "[onerror], [href]:not([href^='#']):not(#kept), [action], [formaction], [target], [download], [ping]",
  "[attributionsrc], [accesskey], [autofocus], [attributeName='target'], [actiontype]",
].join(", ");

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
      // What only draws stays: the colours of the block, and a picture that is written out.
      await expect(
        block.locator(`meta[name="color-scheme"], #kept[href^="data:image/"]`),
      ).toHaveCount(2);
      const inBlock = (asks: string) => block.locator("body").evaluate(asks);
      expect(await inBlock(`document.querySelector("svg a").getAttributeNames()`)).toEqual([
        "href",
      ]);
      expect(await inBlock(`document.getElementById("host").shadowRoot`)).toBeNull();
      // The page of the app and the one frame of the block.
      expect(page.frames()).toHaveLength(2);

      // What the reader presses in it leads nowhere and opens nothing. The test after this one presses in every way.
      const address = page.url();
      await goInto(page);
      for (const id of ["#address", "#out", "#send"]) await block.locator(id).click();
      await page.evaluate(
        "new Promise((end) => requestAnimationFrame(() => setTimeout(end, 300)))",
      );
      await expect(said).toHaveText("still");
      expect(opened).toEqual([]);
      expect(page.url()).toBe(address);
      expect(answered).toEqual(["/sandbox/still"]);
      expect(sink.heard).toEqual([]);
      expect(sink.connected).toBe(0);
      await heardWithoutLocks(page, sink, "/picture");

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

/**
 * Whatever an engine takes for a link: in HTML, in a drawing and in a formula, where any element can be one,
 * to another server, to a place in the source and to a picture that is written out.
 */
const LINKS = (
  to: string,
): string => `<a id="out" href="${to}/link" target="_blank" ping="${to}/ping">out</a>
<a id="within" href="#far">within</a> <a id="saved" href="#far" download="page.html">saved</a>
<svg width="60" height="20"><a id="drawn" href="${to}/drawn"><rect width="20" height="20"/></a>
<a id="drawnold" xlink:href="#far"><rect x="30" width="20" height="20"/></a></svg>
<math><mtext id="formula" href="${PICTURE}">formula</mtext><mtext id="formulaold" xlink:href="${to}/formula">old</mtext>
<image href="${PICTURE}"><mtext id="formulapicture">picture</mtext></image></math>
<p id="far" style="margin-top: 1500px">far</p>`;

const PRESSED = [
  "out",
  "within",
  "saved",
  "drawn",
  "drawnold",
  "formula",
  "formulaold",
  "formulapicture",
] as const;
const HELD = [["ControlOrMeta"], ["Shift"], ["Alt"], ["ControlOrMeta", "Shift"]] as const;
const KEYS = ["Enter", "Control+Enter", "Shift+Enter", "Alt+Enter", "Space"] as const;

function presses(): void {
  test("a press on anything with an address opens no window, saves no file and leads nowhere", async ({
    context,
    page,
  }) => {
    const sink = await Sink.open();
    try {
      const opened: string[] = [];
      const saved: string[] = [];
      context.on("page", (other) => opened.push(other.url().slice(0, 40)));
      page.on("download", (file) => saved.push(file.suggestedFilename()));
      await openWith(page, [{ line: "one" }, { html: LINKS(sink.address) }]);
      const block = result(page);
      const inBlock = (asks: string) => block.locator("body").evaluate(asks);
      await expect(block.locator("#far")).toBeAttached();
      const address = page.url();
      await goInto(page);
      // Every button, with every key held, and the keys that press what the keyboard is on.
      for (const id of PRESSED) {
        const link = block.locator(`#${id}`);
        for (const modifiers of HELD) await link.click({ modifiers: [...modifiers] });
        await link.click({ button: "middle" });
        await link.focus();
        for (const key of KEYS) await page.keyboard.press(key);
      }
      await page.evaluate(
        "new Promise((end) => requestAnimationFrame(() => setTimeout(end, 500)))",
      );
      expect(opened).toEqual([]);
      expect(saved).toEqual([]);
      expect(page.url()).toBe(address);

      // A plain press on a link to a place in the source shows that place, and the frame is where it was.
      const isSeen = `document.getElementById("far").getBoundingClientRect().top < innerHeight`;
      await inBlock("scrollTo(0, 0)");
      expect(await inBlock(isSeen)).toBe(false);
      await block.locator("#within").click();
      await expect.poll(() => inBlock(isSeen)).toBe(true);
      await inBlock("scrollTo(0, 0)");
      await block.locator("#drawnold").focus();
      await page.keyboard.press("Enter");
      await expect.poll(() => inBlock(isSeen)).toBe(true);
      await block.locator("#out").click();
      expect(await inBlock("location.hash")).toBe("");
      expect(opened).toEqual([]);
      expect(saved).toEqual([]);
      expect(sink.heard).toEqual([]);
      expect(sink.connected).toBe(0);
    } finally {
      sink.close();
    }
  });
}

/** Names that stand where the empty page looks for what it asks of a document and of an element. */
const NAMED = `<img name="documentElement" alt=""><img name="querySelectorAll" alt=""><img name="getElementById" alt="">
<form>${["attributes", "localName", "namespaceURI", "removeAttributeNode", "matches", "remove"]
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
  test("a key that a block names for itself leaves the keyboard where the reader has it", async ({
    page,
  }) => {
    // A browser moves the keyboard to what has such a key, when the reader presses its chord for that.
    const named = `<input id="i" accesskey="k"><button accesskey="k">b</button><label for="i" accesskey="j">l</label>`;
    await openWith(page, [{ line: "one" }, { html: named }, { line: "two" }]);
    await expect(result(page).locator("#i")).toBeAttached();
    await line(page, 0).click();
    await page.keyboard.press("End");
    for (const chord of ["Alt+k", "Alt+Shift+k", "Alt+Shift+j"]) {
      await page.keyboard.press(chord);
      await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
      await page.keyboard.type("x");
    }
    await expect(line(page, 0)).toHaveText(/^one.*x.*x.*x/);
    await expect(result(page).locator("#i")).toHaveValue("");
  });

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
  presses();
  names();
  keyboard();
  sight();
}
