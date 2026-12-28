import { expect, test, type Page } from "@playwright/test";

import {
  FRAME,
  goInto,
  putBlocks,
  question,
  result,
  sayYes,
  type Written,
} from "./blocks-html-page.ts";
import { openPage } from "./blocks-page.ts";

/**
 * What holds a block in where no policy of the server can: the yes of the reader, their keyboard,
 * their clipboard, and a page that goes on. Every engine does these in its own way, so the tests
 * are run in each: `blocks-html-walls.spec.ts`, `…-firefox` and `…-webkit`.
 */

const line = (page: Page, index: number) => page.locator(".blk-text").nth(index);

/** A page with these blocks, whose first source somebody has let run. */
async function openRun(page: Page, written: readonly Written[]): Promise<void> {
  await openPage(page);
  await putBlocks(page, written);
  await sayYes(page);
  await expect(question(page)).toHaveCount(0);
}

/** Types in a line of the page as a person does, a moment for each letter. */
async function typeIn(page: Page, index: number, text: string): Promise<void> {
  await line(page, index).click();
  await page.keyboard.press("End");
  await page.keyboard.type(text, { delay: 25 });
}

/** Writes down every key it gets, and what else happens to it. */
const LISTENS = `<input id="i"><input id="j"><p id="got"></p><script>
  const got = document.getElementById("got"), i = document.getElementById("i"), j = document.getElementById("j");
  addEventListener("keydown", (event) => { got.append(event.key + " "); }, true);
</script>`;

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

function keyboard(): void {
  test("what somebody types in the page stays there, whatever a block tries", async ({ page }) => {
    // It asks for the keyboard all the time, in every way that a source has of its own.
    const wants = `${LISTENS}<script>
      let n = 0;
      setInterval(() => { (n++ % 2 ? i : j).focus(); window.focus(); }, 10);
    </script>`;
    await openRun(page, [{ html: `<input autofocus>${wants}` }, { line: "one" }, { line: "two" }]);
    // The reader was in the block just now, which is when a browser lets its scripts ask for more.
    await goInto(page);
    await result(page).locator("#j").click();
    await page.keyboard.press("q");
    await expect(result(page).locator("#got")).toHaveText("q");
    await typeIn(page, 0, " words");
    // Tab moves a line in, and the keyboard with it nowhere.
    await line(page, 1).click();
    await page.keyboard.press("End");
    await page.keyboard.press("Tab");
    await page.keyboard.type(" more", { delay: 25 });
    await expect(line(page, 0)).toHaveText("one words");
    await expect(line(page, 1)).toHaveText("two more");
    await expect(result(page).locator("#got")).toHaveText("q");
    // It never had it, not even for a moment: a block that takes it is ended.
    await expect(page.getByText(/they took the keyboard/)).toHaveCount(0);
  });

  test("a block that shows what is wrong with a field takes no letter from the page", async ({
    page,
  }) => {
    // Every field that can be wrong, shown as wrong all the time. A browser puts the keyboard there.
    const shows = `${LISTENS}<form id="f"><input id="r" required><select id="s" required><option value=""></option></select>
      <textarea id="a" required></textarea></form><p id="on"></p><script>
      const all = ["f", "r", "s", "a"].map((id) => document.getElementById(id));
      setInterval(() => {
        for (const one of all) one.reportValidity();
        all[1].setCustomValidity("no");
        document.getElementById("on").textContent = String(all[1].reportValidity());
      }, 10);
    </script>`;
    await openRun(page, [{ html: shows }, { line: "one" }]);
    // The answer is still given: the field is wrong.
    await expect(result(page).locator("#on")).toHaveText("false");
    const typed = " and forty letters that all stay in the page";
    await typeIn(page, 0, typed);
    await expect(line(page, 0)).toHaveText(`one${typed}`);
    await expect(result(page).locator("#got")).toHaveText("");
    await expect(page.getByText(/they took the keyboard/)).toHaveCount(0);
  });

  test("a pointer that comes to rest on a block does not let it have the keyboard", async ({
    page,
  }) => {
    const grows = `${LISTENS}<div id="room"></div><script>
      const room = document.getElementById("room");
      setTimeout(() => { room.style.height = "450px"; }, 300);
      setInterval(() => i.focus(), 10);
    </script>`;
    await openRun(page, [{ html: grows }, ...Array.from({ length: 8 }, () => ({ line: "line" }))]);
    // A click in the text below, which the block then grows under.
    await line(page, 2).click();
    const height = page.getByRole("slider", { name: "Height" });
    await expect
      .poll(async () => Number(await height.getAttribute("aria-valuenow")))
      .toBeGreaterThan(400);
    await page.keyboard.press("End");
    await page.keyboard.type(" mine", { delay: 25 });
    await expect(line(page, 2)).toHaveText("line mine");
    await expect(result(page).locator("#got")).toHaveText("");
  });

  test("the reader goes into a block with a press and comes out again, whatever it does about that", async ({
    page,
  }) => {
    const keeps = `${LISTENS}<script>
      for (const type of ["keydown", "keyup", "keypress"]) {
        addEventListener(type, (event) => { event.preventDefault(); event.stopImmediatePropagation(); }, true);
        document.addEventListener(type, (event) => event.stopPropagation(), true);
      }
      Object.defineProperty(KeyboardEvent.prototype, "key", { get: () => "x" });
      Event.prototype.preventDefault = () => undefined;
      Reflect.apply = () => undefined;
      document.open();
      document.write("<b>anew</b>");
      document.close();
      setInterval(() => i.focus(), 10);
    </script>`;
    await openRun(page, [{ line: "one" }, { html: keeps }]);
    const got = result(page).locator("#got");
    await expect(got).toBeAttached();
    await goInto(page);
    await page.keyboard.press("a");
    await expect(got).toHaveText("x");
    await expect(page.getByText("Escape leads back to the text.")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
    await typeIn(page, 0, " and out");
    await expect(line(page, 0)).toHaveText("one and out");
    await expect(got).toHaveText("x");

    // The same by the keyboard alone, and out by a press beside it. Tab goes past the block.
    const enter = page.getByRole("button", { name: /^Use this block/ });
    await enter.focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("slider", { name: "Height" })).toBeFocused();
    await enter.focus();
    await page.keyboard.press("Enter");
    // Our button has gone: it lies over the block only while the reader is not in it.
    await expect(enter).toHaveCount(0);
    await page.keyboard.press("b");
    await expect(got).toHaveText("x x");
    await typeIn(page, 0, "!");
    await expect(line(page, 0)).toHaveText("one and out!");
    await expect(got).toHaveText("x x");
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
    await expect(seen).toHaveText("change:none first:none later:none next:none");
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
