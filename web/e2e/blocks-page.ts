import {
  expect,
  type Browser,
  type Cookie,
  type FileChooser,
  type Locator,
  type Page,
  type Route,
} from "@playwright/test";

import type { ApiErrorBody } from "../src/api/types.ts";
import {
  call,
  claim,
  fillAccount,
  newPerson,
  pathOf,
  type Plain,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";

/**
 * What the browser tests of the blocks share: `blocks`, `blocks-caret`, `blocks-edits`,
 * `blocks-late`, `blocks-look`, `blocks-pasted`, `blocks-together` and `blocks-typing`. They run against the page of the app, in the image. Until a page has its text they
 * run on the editor's own page of a development server:
 *
 *   ZETTEL_EDITOR_PAGE='http://127.0.0.1:5227/__gallery?view=editor&page=empty' playwright test blocks
 *
 * That page keeps its document in the tab, so there every test starts with an empty page; in the app
 * every test makes a page of its own.
 */
const TEST_PAGE = process.env["ZETTEL_EDITOR_PAGE"];

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** Ana's session from the first test of the file: a server takes only so many sign-ins in a minute. */
let kept: Cookie[] = [];

/**
 * Brings Ana to her workspace: the first time by setting the server up, after that with the session of
 * the test before, or by signing in, since every test has a browser of its own. The server is asked
 * which it is, and not a variable here: after a failed test the next one runs in a new process, which
 * knows nothing of the last.
 */
async function arrive(page: Page): Promise<void> {
  const context = page.context();
  await context.addCookies(kept);
  const { body } = await call(page, "GET /api/session");
  const state = read(body, "state");
  if (state === "setup_required") await claim(page, ana, "Family");
  else if (state === "authenticated") await page.goto("/");
  else await signIn(page, ana);
  kept = await context.cookies();
}

const pickers = new WeakMap<Page, FileChooser[]>();

/**
 * The file pickers a page has opened and no test has answered yet. They are listened for from the
 * moment the page is opened: the browser is told to hand its pickers over only when somebody
 * listens, and a listener that is added just before the key that opens one misses it now and then.
 */
function pickersOf(page: Page): FileChooser[] {
  const known = pickers.get(page);
  if (known) return known;
  const opened: FileChooser[] = [];
  pickers.set(page, opened);
  page.on("filechooser", (picker) => opened.push(picker));
  return opened;
}

/** Opens an empty page and puts the caret in it. `room` lets a second tab edit the same page. */
export async function openPage(page: Page, room?: string): Promise<Locator> {
  pickersOf(page);
  if (TEST_PAGE !== undefined) {
    await page.goto(room === undefined ? TEST_PAGE : `${TEST_PAGE}&room=${room}`);
  } else {
    await arrive(page);
    await page.getByRole("button", { name: "New page", exact: true }).click();
  }
  const text = page.getByRole("textbox", { name: "Page text" });
  // The part of the app that holds the editor is fetched when a page is first opened.
  await expect(text).toBeVisible({ timeout: 20_000 });
  await text.click();
  return text;
}

const TEXT = `document.querySelector('[role="textbox"][aria-label="Page text"]')`;

/** Leaves the page for a new, empty one in the same tab, and puts the caret in it. */
export async function openAnother(page: Page): Promise<void> {
  if (TEST_PAGE !== undefined) {
    await page.goto(TEST_PAGE);
  } else {
    const left = page.url();
    await page.getByRole("button", { name: "New page", exact: true }).click();
    await expect(page).not.toHaveURL(left);
  }
  const text = page.getByRole("textbox", { name: "Page text" });
  // The page that was left is gone when the text is that of a new one: none.
  await expect(text).toHaveText("");
  await text.click();
}

/** The files of the editor that are fetched after its first one, by their names, built or not. */
const LATER =
  /\/(fileParts|formatParts|shownParts|handleParts|tokenizer)(-[^/]*)?\.(js|ts)(\?.*)?$/;

/**
 * Holds back what the editor fetches after its first file, as a slow network does. It is asked for
 * before the page is opened. What it gives back lets them through, and waits until they have come.
 */
export async function holdParts(page: Page): Promise<() => Promise<void>> {
  const held: Route[] = [];
  let isHeld = true;
  await page.route(LATER, async (route) => {
    if (isHeld) held.push(route);
    else await route.continue();
  });
  return async () => {
    isHeld = false;
    await Promise.all(
      held.splice(0).map(async (route) => {
        const answer = route.request().response();
        await route.continue();
        await (await answer)?.finished();
      }),
    );
    // What waited for them is done before anything is drawn with them: two frames later all is.
    await page.evaluate(
      "new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))",
    );
  };
}

/** A second tab of the same browser on the page that `first` shows. */
export async function openSame(first: Page, room: string): Promise<Page> {
  const second = await first.context().newPage();
  await second.goto(TEST_PAGE === undefined ? first.url() : `${TEST_PAGE}&room=${room}`);
  await expect(second.getByRole("textbox", { name: "Page text" })).toBeVisible();
  return second;
}

const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

/**
 * Somebody who may only read the page that `first` shows. On the editor's own page that is a tab
 * that opens the same document as a reader; in the app it is Bob, whom Ana lets view her page.
 */
export async function openAsReader(browser: Browser, first: Page, room: string): Promise<Page> {
  if (TEST_PAGE !== undefined) {
    const reader = await first.context().newPage();
    await reader.goto(`${TEST_PAGE}&room=${room}&level=view`);
    await expect(reader.getByRole("textbox", { name: "Page text" })).toBeVisible();
    return reader;
  }
  const workspace_id = await workspaceId(first, "family");
  const invite = await call(first, "POST /api/workspaces/{workspace_id}/invites", {
    path: { workspace_id },
    body: { role: "member", label: "Bob", lifetime: "week" },
  });
  const reader = await newPerson(browser);
  await reader.goto(pathOf(read(invite.body, "link", "url")));
  await fillAccount(reader, bob);
  await reader.getByRole("button", { name: "Create account and join" }).click();
  // Only somebody who has joined can be found in the dialog.
  await expect(reader).toHaveURL(/\/w\/family$/);
  await first.getByRole("button", { name: "Share" }).click();
  const dialog = first.getByRole("dialog", { name: /^Share/ });
  await dialog.getByRole("textbox", { name: "Add people or groups" }).fill("bob");
  await dialog.getByRole("button", { name: "Add Bob" }).click();
  await expect(dialog.getByRole("combobox", { name: "Access for Bob" })).toHaveText(/Can view/);
  await first.keyboard.press("Escape");
  await reader.goto(first.url());
  await expect(reader.getByRole("textbox", { name: "Page text" })).toBeVisible();
  return reader;
}

export const blocks = (page: Page) => page.locator(".ProseMirror > .blk");

/** A word as an input method composes it: first as a draft in the text, then for good. */
export async function compose(page: Page, word: string): Promise<void> {
  const input = await page.context().newCDPSession(page);
  await input.send("Input.imeSetComposition", { text: word, selectionStart: 1, selectionEnd: 1 });
  await input.send("Input.insertText", { text: word });
}

/** What the page shows, block by block: the kind, unless it is a paragraph, and the text. */
export async function shown(page: Page): Promise<string[]> {
  const all = await blocks(page).all();
  return Promise.all(
    all.map(async (block) => {
      const kind =
        (await block.getAttribute("data-kind")) ?? (await block.getAttribute("data-block"));
      const text = (await block.locator(".blk-text, code").allTextContents()).join("");
      return kind === "paragraph" ? text : `${kind ?? ""}:${text}`;
    }),
  );
}

/** One frame: the editor hears of a caret that the browser moved a moment after the key. */
const FRAME = "new Promise(requestAnimationFrame)";

/** Runs a script in the page, once the editor knows where the caret is, and waits for it. */
async function inPage(page: Page, script: string): Promise<void> {
  await page.evaluate(FRAME);
  await page.evaluate(script);
}

/**
 * Pastes as a browser does when something was copied in another program. The page runs this as text:
 * these tests are compiled without the types of a browser.
 */
export const paste = (page: Page, html: string, plain: string): Promise<void> =>
  inPage(
    page,
    `(() => {
    const data = new DataTransfer();
    data.setData("text/html", ${JSON.stringify(html)});
    data.setData("text/plain", ${JSON.stringify(plain)});
    ${TEXT}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  })()`,
  );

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

export const menu = (page: Page) => page.getByRole("listbox", { name: "Blocks" });

export async function lines(page: Page, ...texts: string[]): Promise<void> {
  for (const [index, text] of texts.entries()) {
    if (index > 0) await page.keyboard.press("Enter");
    await page.keyboard.type(text);
  }
}

/** A picture of one red dot. */
const DOT = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==",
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

/** Asks for a picture in the line with the caret, which has to be empty, and gives it a file. */
export async function addPicture(page: Page): Promise<Locator> {
  const pickers = pickersOf(page);
  await page.keyboard.type("/image");
  await page.keyboard.press("Enter");
  await expect.poll(() => pickers.length).toBeGreaterThan(0);
  await pickers.pop()?.setFiles({ name: "dot.png", mimeType: "image/png", buffer: DOT });
  return page.locator('[data-block="image"]').last();
}

/** Makes the server refuse every upload from now on, for good: the file is too large for it. */
export async function refuseUploads(page: Page): Promise<void> {
  if (TEST_PAGE !== undefined) {
    await page.evaluate("window.zettelFiles.refuse()");
    return;
  }
  const json: Plain<ApiErrorBody> = {
    code: "payload_too_large",
    message: "The file is too large",
    field: null,
    made: null,
  };
  await page.route(/\/files\?name=/, (route) => route.fulfill({ status: 413, json }));
}

/** Marks so many letters before the caret. */
export async function markBack(page: Page, letters: number): Promise<void> {
  for (let step = 0; step < letters; step++) await page.keyboard.press("Shift+ArrowLeft");
  await page.evaluate(FRAME);
}

/** Chooses from the menu of the block with the caret, which the keyboard opens. */
export async function fromBlockMenu(page: Page, ...entries: string[]): Promise<void> {
  await page.keyboard.press("ControlOrMeta+/");
  for (const entry of entries) {
    await page.getByRole("menuitem", { name: new RegExp(`^${entry}`) }).click();
  }
}

/**
 * Waits until the blocks are in the hand. The first moves only begin a drag, a frame later. A browser
 * says again and again where a hand holds what it drags, also when it does not move. A test says it
 * only with a move, so the moves that count come after this.
 */
export async function dragHasBegun(page: Page): Promise<void> {
  await expect(page.locator("[data-drop-zone]")).toBeVisible();
}

/** A place on the page, or how far something is moved, in pixels. */
interface Point {
  x: number;
  y: number;
}

/**
 * Brings the pointer to the middle of a handle and presses it there. `hover` waits until the handle
 * stands still and is what the pointer meets, so a handle is never pressed where it stood a moment
 * ago. What moves it later, as a block that has yet to say how high it is, has a name, and whoever
 * calls this has waited for that.
 */
async function take(page: Page, handle: Locator): Promise<Point> {
  await handle.hover();
  const box = await handle.boundingBox();
  if (!box) throw new Error("The handle is not drawn");
  await page.mouse.down();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

/** Takes a handle, pulls it by each of these in turn, and lets it go. */
export async function pull(
  page: Page,
  handle: Locator,
  ...by: readonly Partial<Point>[]
): Promise<void> {
  let { x, y } = await take(page, handle);
  for (const step of by) {
    [x, y] = [x + (step.x ?? 0), y + (step.y ?? 0)];
    await page.mouse.move(x, y, { steps: 4 });
  }
  await page.mouse.up();
}

/** Takes the block at `index` by its grip and lets it go at the top of the block at `above`. */
export async function dragBlock(page: Page, index: number, above: number): Promise<void> {
  await blocks(page).nth(index).hover();
  const grip = await take(page, page.getByRole("button", { name: "Block actions" }));
  const target = await blocks(page).nth(above).boundingBox();
  if (!target) throw new Error("The blocks are not drawn");
  // Straight up or down, beside the text: the pointer never has to be over the words.
  await page.mouse.move(grip.x, grip.y + 12, { steps: 3 });
  await dragHasBegun(page);
  await page.mouse.move(grip.x, target.y + 2, { steps: 8 });
  await expect(page.locator("[data-drop-line]")).toBeVisible();
  await page.mouse.up();
}
