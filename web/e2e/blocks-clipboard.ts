import type { Page } from "@playwright/test";

/** What is pasted, copied and dropped on a page, as the browser tests of the blocks do it. */

const TEXT = `document.querySelector('[role="textbox"][aria-label="Page text"]')`;

/** One frame: the editor hears of a caret that the browser moved a moment after the key. */
export const FRAME = "new Promise(requestAnimationFrame)";

/** Runs a script in the page, once the editor knows where the caret is, and waits for it. */
async function inPage(page: Page, script: string): Promise<void> {
  await page.evaluate(FRAME);
  await page.evaluate(script);
}

export const isFirefox = (page: Page): boolean =>
  page.context().browser()?.browserType().name() === "firefox";

/**
 * Puts this on the clipboard of the browser, as if it had been copied in another program, and pastes it with the keys. The
 * clipboard is one for all tests that run on the machine, but a browser without a screen has one of its own.
 */
async function pasteWithKeys(page: Page, html: string, plain: string): Promise<void> {
  await inPage(
    page,
    `window.addEventListener("copy", (event) => {
      if (${JSON.stringify(html)} !== "") event.clipboardData.setData("text/html", ${JSON.stringify(html)});
      event.clipboardData.setData("text/plain", ${JSON.stringify(plain)});
      event.preventDefault();
      event.stopImmediatePropagation();
    }, { capture: true, once: true })`,
  );
  await page.keyboard.press("ControlOrMeta+c");
  await page.keyboard.press("ControlOrMeta+v");
}

/**
 * Pastes as a browser does when something was copied in another program. The page runs this as text:
 * these tests are compiled without the types of a browser.
 */
export async function paste(page: Page, html: string, plain: string): Promise<void> {
  // It gives a page nothing of a paste that a script makes.
  if (isFirefox(page)) return pasteWithKeys(page, html, plain);
  await inPage(
    page,
    `(() => {
    const data = new DataTransfer();
    data.setData("text/html", ${JSON.stringify(html)});
    data.setData("text/plain", ${JSON.stringify(plain)});
    ${TEXT}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  })()`,
  );
}

/**
 * Copies what is marked or chosen, as Ctrl and C does, and keeps it in the tab for `pasteCopied`:
 * the clipboard of the machine is one for every test that runs on it.
 */
export const copy = (page: Page): Promise<void> =>
  inPage(
    page,
    `(() => {
    const data = new DataTransfer();
    const event = new ClipboardEvent("copy", { clipboardData: data, bubbles: true, cancelable: true });
    ${TEXT}.dispatchEvent(event);
    const kept = [data.getData("text/html"), data.getData("text/plain")];
    sessionStorage.setItem("copied", JSON.stringify(kept));
  })()`,
  );

/** Pastes what `copy` kept, on this page or on the next one in the same tab. */
export const pasteCopied = (page: Page): Promise<void> =>
  inPage(
    page,
    `(() => {
    const [html, plain] = JSON.parse(sessionStorage.getItem("copied"));
    const data = new DataTransfer();
    data.setData("text/html", html);
    data.setData("text/plain", plain);
    ${TEXT}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  })()`,
  );

/** A picture of a red dot: 16 pixels wide and high, because Firefox finds none of a single pixel below the pointer. */
export const DOT = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR42mO4o6ZGEmIY1TCqYfhqAAATqigQ9kvG0QAAAABJRU5ErkJggg==",
  "base64",
);

/**
 * Pastes a file as a browser does when one was copied: the red dot under that name and type, with
 * the HTML that came with it, if any.
 */
export const pasteFile = (page: Page, name: string, type: string, html = ""): Promise<void> =>
  inPage(
    page,
    `(() => {
    const bytes = Uint8Array.from(atob("${DOT.toString("base64")}"), (c) => c.charCodeAt(0));
    const data = new DataTransfer();
    data.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
    if (${JSON.stringify(html)} !== "") data.setData("text/html", ${JSON.stringify(html)});
    const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
    ${TEXT}.dispatchEvent(event);
  })()`,
  );
