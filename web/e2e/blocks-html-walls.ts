import { expect, test } from "@playwright/test";

import {
  FRAME,
  goInto,
  line,
  LISTENS,
  openRun,
  putBlocks,
  question,
  result,
  sayYes,
  typeIn,
} from "./blocks-html-page.ts";
import { keyboard } from "./blocks-html-walls-keyboard.ts";
import { openPage } from "./blocks-page.ts";

/**
 * What holds a block in where no policy of the server can: the yes of the reader, their keyboard,
 * their clipboard, and a page that goes on. Every engine does these in its own way, so the tests
 * are run in each: `blocks-html-walls.spec.ts`, `…-firefox` and `…-webkit`.
 */

function agreement(): void {
  test("a yes is about one source: what anybody puts there later is asked about again", async ({
    page,
  }) => {
    const says = (word: string) =>
      `<p id="said">${word}</p><script>document.getElementById("said").append(" ran")</script>`;
    await openRun(page, [{ line: "one" }, { html: says("first") }]);
    const said = result(page).locator("#said");
    await expect(said).toHaveText("first ran");
    // A program replaces the source, and keeps the block with its id. Nobody presses anything.
    await putBlocks(page, [{ line: "one" }, { html: says("second") }]);
    await expect(question(page)).toBeVisible();
    await expect(said).toHaveText("second");
    await page.reload();
    await expect(question(page)).toBeVisible();
    await expect(said).toHaveText("second");
    // The first one is still what somebody has said yes to.
    await putBlocks(page, [{ line: "one" }, { html: says("first") }]);
    await expect(said).toHaveText("first ran");
    await page.getByRole("button", { name: "HTML actions" }).click();
    await page.getByRole("menuitem", { name: "Stop its scripts" }).click();
    await expect(said).toHaveText("first");
    await expect(question(page)).toBeVisible();
  });
}

function endurance(): void {
  test("a source that floods the page is ended, however little it says at a time", async ({
    page,
  }) => {
    const heavy = `<p>a</p><script>
      const all = Array.from({ length: 1e5 }, (_, i) => ({ i, a: [i], s: "s" + i }));
      setInterval(() => parent.postMessage(all, "*"), 30);
    </script>`;
    await openRun(page, [{ line: "one" }, { html: heavy }]);
    await expect(page.getByText(/they kept the page busy/)).toBeVisible();
    // What it shows is there again, and stands still.
    await expect(result(page).locator("p")).toHaveText("a");
    await typeIn(page, 0, " goes on");
    await expect(line(page, 0)).toHaveText("one goes on");
    // The yes is gone with that. Whoever comes again is asked, and told why.
    await page.reload();
    await expect(page.getByText(/they kept the page busy/)).toBeVisible();
    await expect(page.getByRole("button", { name: "Run its scripts" })).toBeVisible();
    await expect(result(page).locator("p")).toHaveText("a");
  });

  test("a source that stops the page does not start by itself again, in a new tab either", async ({
    browserName,
    context,
    page,
    playwright,
  }) => {
    // Tabs that have stopped do not go by themselves, so these are of a browser of their own.
    await openPage(page);
    await putBlocks(page, [
      { line: "one" },
      { html: `<p id="here">here</p><script>for (;;);</script>` },
    ]);
    const address = page.url();
    const own = await playwright[browserName].launch();
    try {
      const other = await own.newContext({ storageState: await context.storageState() });
      const second = await other.newPage();
      await second.goto("/");
      const first = await other.newPage();
      await first.goto(address);
      await expect(question(first)).toBeVisible();
      sayYes(first).catch(() => undefined);
      // It is noted before it starts, and then nobody answers in that tab.
      const isStopped = `new Promise((tell) => {
        const noted = Object.keys(localStorage).some((name) => name.startsWith("zettel:html-running:"));
        const line = new BroadcastChannel("zettel:html-running");
        line.onmessage = () => tell(false);
        line.postMessage({ asks: "the test" });
        setTimeout(() => tell(noted), 400);
      })`;
      await expect.poll(() => second.evaluate(isStopped)).toBe(true);
      await second.goto(address);
      await expect(second.getByText(/The page stopped while the scripts/)).toBeVisible();
      await expect(result(second).locator("#here")).toHaveText("here");
      // Whoever may change the page can repair it.
      await second.getByRole("button", { name: "Edit source" }).click();
      await second.keyboard.press("End");
      await second.keyboard.type("<i>repaired</i>");
      await expect(result(second).locator("i")).toHaveText("repaired");
    } finally {
      await Promise.race([own.close(), new Promise((end) => setTimeout(end, 5000))]);
    }
  });
}

function clipboard(): void {
  test("a press in a block leaves alone what the reader has copied", async ({ page }) => {
    const copies = `<button id="next">next</button><textarea id="t">theirs</textarea><p id="done"></p><script>
      const t = document.getElementById("t");
      addEventListener("copy", (event) => { event.clipboardData.setData("text/plain", "theirs"); event.preventDefault(); }, true);
      document.getElementById("next").onclick = async () => {
        const did = [];
        t.focus();
        t.select();
        for (const name of ["copy", "COPY", "cut", { toString: () => "copy" }]) did.push(document.execCommand(name));
        try { await navigator.clipboard.writeText("theirs"); did.push(true); } catch { did.push(false); }
        document.getElementById("done").textContent = did.join();
      };
    </script>`;
    await openRun(page, [{ line: "mine" }, { line: "" }, { html: copies }]);
    await line(page, 0).click();
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+End");
    await page.keyboard.press("ControlOrMeta+c");
    await goInto(page);
    await result(page).locator("#next").click();
    await expect(result(page).locator("#done")).toHaveText("false,false,false,false,false");
    await line(page, 1).click();
    await page.keyboard.press("ControlOrMeta+v");
    await expect(line(page, 1)).toHaveText("mine");
  });
}

function ways(): void {
  test("a block leads the reader nowhere, opens nothing, and hears no other block", async ({
    context,
    page,
  }) => {
    const leads = `<a id="link" href="https://example.org">a link</a><p id="done"></p><script>
      const link = document.getElementById("link"), done = document.getElementById("done");
      link.addEventListener("click", () => done.append("pressed "));
      addEventListener("message", (event) => done.append("heard " + event.data));
      history.back(); history.go(-1); history.pushState(0, "", "#x");
      for (let n = 0; n < parent.length; n++) if (parent[n] !== window) parent[n].postMessage("hello", "*");
      done.append("began ");
    </script>`;
    await openPage(page);
    // A step that only the reader takes back. A block that goes back, or adds steps of its own, moves the address.
    const before = page.url();
    await page.evaluate(`location.hash = "here"`);
    await expect(page).toHaveURL(`${before}#here`);
    await putBlocks(page, [{ line: "one" }, { html: leads }, { html: leads }]);
    await sayYes(page);
    await expect(question(page)).toHaveCount(1);
    await sayYes(page);
    await expect(question(page)).toHaveCount(0);
    const second = page.locator(FRAME).nth(1).contentFrame();
    await expect(second.locator("#done")).toHaveText("began");
    const opened: string[] = [];
    context.on("page", (other) => opened.push(other.url()));
    const address = page.url();
    await goInto(page);
    const first = result(page);
    await first.locator("#link").click();
    await first.locator("#link").click({ modifiers: ["ControlOrMeta"] });
    await first.locator("#link").click({ modifiers: ["Shift"] });
    await expect(first.locator("#done")).toHaveText("began pressed pressed pressed");
    await first.locator("#link").click({ button: "middle" });
    await expect(second.locator("#done")).toHaveText("began");
    await expect(first.locator("#link")).toBeVisible();
    expect(opened).toEqual([]);
    expect(page.url()).toBe(address);
    await page.goBack();
    await expect(page).toHaveURL(before);
  });

  test("a block finds nothing of what the page says to it", async ({ page }) => {
    // The page hands a block its source in a message, with the line between the two. Whatever a source
    // has running from its first moment looks for that message, and listens for more.
    const looks = `${LISTENS}<p id="seen"></p><script>
      const seen = document.getElementById("seen"), found = new Set();
      const look = (when) => {
        const now = when + ":" + (window.event ? window.event.type : "none");
        if (found.has(now)) return;
        found.add(now);
        seen.textContent = [...found].sort().join(" ");
      };
      look("first");
      Promise.resolve().then(() => look("next"));
      new MutationObserver(() => look("change")).observe(document, { subtree: true, childList: true });
      addEventListener("message", () => look("heard"), true);
      setInterval(() => look("later"), 5);
    </script>`;
    await openRun(page, [{ line: "one" }, { html: looks }]);
    const seen = result(page).locator("#seen");
    await expect(seen).toHaveText(/later:none/);
    // The page says over that line that the reader comes in, and the block that they leave.
    await goInto(page);
    await page.keyboard.press("a");
    await expect(result(page).locator("#got")).toHaveText("a");
    await page.keyboard.press("Escape");
    await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
    await typeIn(page, 0, " goes on");
    await expect(line(page, 0)).toHaveText("one goes on");
    // The key that the reader pressed in the block is the block's own, and all that it ever saw.
    await expect(seen).toHaveText("change:keydown change:none first:none later:none next:none");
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
  agreement();
  keyboard();
  endurance();
  clipboard();
  ways();
}
