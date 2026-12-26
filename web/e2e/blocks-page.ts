import { expect, type Browser, type Locator, type Page } from "@playwright/test";

import {
  call,
  claim,
  fillAccount,
  newPerson,
  pathOf,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";

/**
 * What the browser tests of the blocks share: `blocks`, `blocks-edits`, `blocks-together` and
 * `blocks-typing`. They run against the page of the app, in the image. Until a page has its text they
 * run on the editor's own page of a development server:
 *
 *   ZETTEL_EDITOR_PAGE='http://127.0.0.1:5227/__gallery?view=editor&page=empty' playwright test blocks
 *
 * That page keeps its document in the tab, so there every test starts with an empty page; in the app
 * every test makes a page of its own.
 */
const TEST_PAGE = process.env["ZETTEL_EDITOR_PAGE"];

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/**
 * Brings Ana to her workspace: the first time by setting the server up, after that by signing in,
 * since every test has a browser of its own. The server is asked which it is, and not a variable
 * here: after a failed test the next one runs in a new process, which knows nothing of the last.
 */
async function arrive(page: Page): Promise<void> {
  const { body } = await call(page, "GET /api/session");
  if (read(body, "state") === "setup_required") await claim(page, ana, "Family");
  else await signIn(page, ana);
}

/** Opens an empty page and puts the caret in it. `room` lets a second tab edit the same page. */
export async function openPage(page: Page, room?: string): Promise<Locator> {
  if (TEST_PAGE !== undefined) {
    await page.goto(room === undefined ? TEST_PAGE : `${TEST_PAGE}&room=${room}`);
  } else {
    await arrive(page);
    await page.getByRole("button", { name: "New page", exact: true }).click();
  }
  const text = page.getByRole("textbox", { name: "Page text" });
  await expect(text).toBeVisible();
  await text.click();
  return text;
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

/**
 * Pastes as a browser does when something was copied in another program. The page runs this as text:
 * these tests are compiled without the types of a browser.
 */
export const paste = (page: Page, html: string, plain: string): Promise<unknown> =>
  page.evaluate(`(() => {
    const data = new DataTransfer();
    data.setData("text/html", ${JSON.stringify(html)});
    data.setData("text/plain", ${JSON.stringify(plain)});
    const text = document.querySelector('[role="textbox"][aria-label="Page text"]');
    text.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  })()`);

export const menu = (page: Page) => page.getByRole("listbox", { name: "Blocks" });

export async function lines(page: Page, ...texts: string[]): Promise<void> {
  for (const [index, text] of texts.entries()) {
    if (index > 0) await page.keyboard.press("Enter");
    await page.keyboard.type(text);
  }
}
