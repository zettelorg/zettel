import { expect, test, type Locator, type Page, type WebSocketRoute } from "@playwright/test";

import { call, claim, expectFits, newPerson, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { join, menuOf, pageIdOf, row, titleField } from "./support/pages.ts";

/**
 * Two people on one page: what each types reaches the other once it is stored, the top bar says
 * "Saved" only then, a connection that breaks loses nothing, and text that cannot be saved is shown
 * for copying before the page goes on without it.
 *
 * It needs a server that opens the socket of a page. Killing and restarting the server itself is not
 * done here, since a spec cannot reach its server's container: the connection of each browser is
 * broken instead, which is all that a browser sees of a restart.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** The two browsers, opened by the first test and used by all. */
const open: { ana?: Page; bob?: Page } = {};

function pages(): { anas: Page; bobs: Page } {
  if (open.ana === undefined || open.bob === undefined) throw new Error("the first test failed");
  return { anas: open.ana, bobs: open.bob };
}

/**
 * The connection of a browser to the text of pages, which a test can break and mend. Requests and
 * the workspace's own socket go on, as when only the server's rooms are away.
 */
class Line {
  private isDown = false;
  private isHolding = false;
  private readonly sockets: { page: WebSocketRoute; server: WebSocketRoute }[] = [];
  private readonly of: Page;

  private constructor(of: Page) {
    this.of = of;
  }

  static async to(page: Page): Promise<Line> {
    const line = new Line(page);
    await page.routeWebSocket(/\/pages\/[^/]+\/socket$/, (socket) => {
      if (line.isDown) {
        // "Too busy": the page tries again after a while.
        void socket.close({ code: 1013 });
        return;
      }
      const server = socket.connectToServer();
      // What the server says goes through by itself. What the page says goes through here.
      socket.onMessage((message) => {
        if (!line.isHolding) server.send(message);
      });
      line.sockets.push({ page: socket, server });
    });
    return line;
  }

  /** From now on nothing the page sends arrives, while the socket stays open. */
  hold(): void {
    this.isHolding = true;
  }

  /** Ends every open socket, as the page sees it with `code`, and lets no new one through. */
  async break(code = 1012): Promise<void> {
    this.isDown = true;
    for (const { page, server } of this.sockets.splice(0)) {
      // One that the page has closed by itself meanwhile is closed already.
      await Promise.allSettled([page.close({ code }), server.close()]);
    }
  }

  /** Lets sockets through again, and tells the page that the network is back. */
  async mend(): Promise<void> {
    this.isDown = false;
    this.isHolding = false;
    await this.of.evaluate("window.dispatchEvent(new Event('online'))");
  }
}

const lines: { ana?: Line; bob?: Line } = {};

function connections(): { anasLine: Line; bobsLine: Line } {
  if (lines.ana === undefined || lines.bob === undefined) throw new Error("the first test failed");
  return { anasLine: lines.ana, bobsLine: lines.bob };
}

const text = (page: Page): Locator => page.getByRole("textbox", { name: "Page text" });
const block = (page: Page, index: number): Locator =>
  text(page).locator(":scope > .blk").nth(index);

/** What the top bar says about the changes on the page. */
const said = (page: Page): Locator => page.locator("[data-save-state]");
const expectSaved = (page: Page) => expect(said(page)).toHaveAttribute("title", "Saved");

/** Run in the page, as text: the blocks of the page with their depth, top to bottom. */
const blocksOfThePage = `[...document.querySelectorAll('[aria-label="Page text"] > .blk')].map((block) =>
  (block.style.getPropertyValue("--own-indent") || "0") + "|" +
  [...block.querySelectorAll(".blk-text, code")].map((part) => part.textContent).join(""))`;

/** The page as it reads: `"1|two"` is the line "two", one level in. */
async function shown(page: Page): Promise<string[]> {
  const read: unknown = await page.evaluate(blocksOfThePage);
  return (Array.isArray(read) ? read : []).map(String);
}

const words = (lines: readonly string[]): string[] =>
  lines.map((line) => line.replace(/^\d+\|/, "")).sort();

/** Waits until both pages are saved and read the same, and answers with what they read. */
async function settled(): Promise<string[]> {
  const { anas, bobs } = pages();
  await expectSaved(anas);
  await expectSaved(bobs);
  // Both are read each time: "Saved" on a page is about its own words, those of the other may still come.
  let read: string[] = [];
  await expect(async () => {
    read = await shown(anas);
    expect(await shown(bobs)).toEqual(read);
  }).toPass({ timeout: 5000 });
  return read;
}

/** Puts the caret at the end of a block. */
async function caretAtEndOf(page: Page, index: number): Promise<void> {
  await block(page, index).click();
  await page.keyboard.press("End");
}

test("1. what Ana types is on Bob's page once it is saved, and each sees that the other is there", async ({
  browser,
}) => {
  // In browsers of the whole file: the page that a test is given closes when that test ends.
  const page = await newPerson(browser);
  await claim(page, ana, "Family");
  const bobs = await join(page, browser, bob, "member");
  open.ana = page;
  open.bob = bobs;
  lines.ana = await Line.to(page);
  lines.bob = await Line.to(bobs);

  await menuOf(page, "General", "New page");
  await expect(titleField(page)).toBeFocused();
  await page.keyboard.type("Plan");
  await page.keyboard.press("Enter");

  // A new page has no block yet. The first click into its text makes one.
  await expect(text(page)).toBeVisible();
  await text(page).click();
  await page.keyboard.type("one");
  await page.keyboard.press("Enter");
  await page.keyboard.type("two");
  await page.keyboard.press("Enter");
  await page.keyboard.type("three");
  await expectSaved(page);

  await row(bobs, "Plan").click();
  await expect(text(bobs)).toBeVisible();
  expect(words(await shown(bobs))).toEqual(["one", "three", "two"]);
  await expectSaved(bobs);

  await expect(page.getByRole("img", { name: "Also on this page: Bob" })).toBeVisible();
  await expect(bobs.getByRole("img", { name: "Also on this page: Ana" })).toBeVisible();

  // Bob's caret is in Ana's text, with his name, as soon as he puts it somewhere.
  await caretAtEndOf(bobs, 2);
  await expect(text(page).locator(".caret-name")).toHaveAttribute("data-name", "Bob");
  await bobs.keyboard.type("!");
  await expect(block(page, 2)).toHaveText("three!");
  await settled();
  await expectAccessible(page);
});

test("2. both type in one block at once, and no letter of either is lost", async () => {
  const { anas, bobs } = pages();
  await caretAtEndOf(anas, 0);
  await caretAtEndOf(bobs, 0);
  await Promise.all([
    anas.keyboard.type("ABCDEFGHIJ", { delay: 25 }),
    bobs.keyboard.type("0123456789", { delay: 25 }),
  ]);
  const [first = ""] = words(await settled()).filter((line) => line.startsWith("one"));
  // Every letter once, and those of each in the order they were typed.
  expect(first).toHaveLength("one".length + 20);
  expect(first.replace(/[^A-J]/g, "")).toBe("ABCDEFGHIJ");
  expect(first.replace(/[^0-9]/g, "")).toBe("0123456789");
});

test("3. one indents a block while the other moves it, and both pages end the same", async () => {
  const { anas, bobs } = pages();
  await caretAtEndOf(anas, 1);
  await caretAtEndOf(bobs, 1);
  await Promise.all([anas.keyboard.press("Tab"), bobs.keyboard.press("Control+Shift+ArrowUp")]);
  const after = await settled();
  // The block is there once, wherever it ended and however deep.
  expect(words(after).filter((line) => line === "two")).toEqual(["two"]);
  expect(after).toHaveLength(3);

  // And typing goes on in it for both.
  const at = after.findIndex((line) => line.endsWith("|two"));
  await caretAtEndOf(anas, at);
  await anas.keyboard.type(" and a half");
  await expect(block(bobs, at)).toHaveText("two and a half");
  await settled();
});

test("4. after a reload the page reads the same, and what is typed then is saved too", async () => {
  const { anas, bobs } = pages();
  const before = await settled();
  await anas.reload();
  await expect(text(anas)).toBeVisible();
  await expect.poll(async () => shown(anas)).toEqual(before);
  await expectSaved(anas);
  await caretAtEndOf(anas, 2);
  await anas.keyboard.type("?");
  await expect(block(bobs, 2)).toHaveText(/\?$/);
  await settled();
});

test("5. the connection breaks while both type: each keeps typing, and all of it is saved after", async () => {
  const { anas, bobs } = pages();
  const { anasLine, bobsLine } = connections();
  const before = await settled();
  await caretAtEndOf(anas, 0);
  await caretAtEndOf(bobs, 2);
  await Promise.all([anasLine.break(), bobsLine.break()]);

  await anas.keyboard.type(" ana-offline");
  await bobs.keyboard.type(" bob-offline");
  // Never "Saved" for what the server does not have: first on its way, then not saved, with the reason.
  await expect(said(anas)).toHaveAttribute("title", "Not saved yet: no connection");
  await expect(said(bobs)).toHaveAttribute("title", "Not saved yet: no connection");
  // Each has their own words on the page, and nothing of the other's.
  await expect(block(anas, 0)).toHaveText(/ ana-offline$/);
  await expect(block(bobs, 2)).toHaveText(/ bob-offline$/);
  expect((await shown(anas)).join()).not.toContain("bob-offline");
  expect((await shown(bobs)).join()).not.toContain("ana-offline");
  await expect(anas.getByRole("region", { name: "Text that was not saved" })).toBeHidden();

  await Promise.all([anasLine.mend(), bobsLine.mend()]);
  const after = await settled();
  expect(after).toHaveLength(before.length);
  expect(after.join()).toContain("ana-offline");
  expect(after.join()).toContain("bob-offline");
});

test("6. words that cannot be saved are shown for copying before the page goes on without them", async () => {
  const { anas, bobs } = pages();
  const { anasLine } = connections();
  await anas.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const before = await settled();
  const panel = anas.getByRole("region", { name: "Text that was not saved" });

  // The page starts over with a new document, as far as this browser can tell. With everything
  // saved nobody notices.
  await anasLine.break(4412);
  await anasLine.mend();
  expect(await settled()).toEqual(before);
  await expect(panel).toBeHidden();

  // Now with words that the server never got.
  await caretAtEndOf(anas, 1);
  anasLine.hold();
  await anas.keyboard.type(" lost-words");
  await expect(said(anas)).toHaveAttribute("title", /^(Saving…|Not saved yet)$/);
  await anasLine.break(4412);
  await expect(panel.getByRole("heading", { name: "These edits were not saved" })).toBeVisible();
  await expect(panel.getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(
    " lost-words",
  );
  await expectAccessible(anas);
  await anas.setViewportSize({ width: 390, height: 844 });
  await expectFits(anas);
  await anas.setViewportSize({ width: 1280, height: 720 });

  await panel.getByRole("button", { name: "Copy text" }).click();
  await expect(panel.getByText("Copied")).toBeVisible();
  expect(await anas.evaluate("navigator.clipboard.readText()")).toBe(" lost-words");

  await anasLine.mend();
  const after = await settled();
  // The page is as the server has it: without the words it never got.
  expect(after).toEqual(before);
  expect((await shown(bobs)).join()).not.toContain("lost-words");
  // The words stay on screen until she closes them.
  await expect(panel).toBeVisible();
  await panel.getByRole("button", { name: "Close, and drop this text" }).click();
  await expect(panel).toBeHidden();
});

test("7. Bob may only read for a while: his text takes no typing then, says nothing false, and takes it again", async () => {
  const { anas, bobs } = pages();
  const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
  const path = { workspace_id: await workspaceId(anas, "family"), page_id: pageIdOf(anas) };
  // The page gets a list of its own, on which everybody may edit as before.
  const own = await call(anas, `POST ${P}/access/restrict`, {
    path,
    body: { keep: "current_people" },
  });
  expect(own.status, JSON.stringify(own.body)).toBe(204);
  const everybodyMay = async (level: "view" | "edit") => {
    const set = await call(anas, `PUT ${P}/access`, {
      path,
      body: { grantee: { kind: "everyone" }, change: { change: "set", level } },
    });
    expect(set.status, JSON.stringify(set.body)).toBe(204);
  };
  await settled();
  await caretAtEndOf(bobs, 2);
  await bobs.keyboard.type(" before");
  await expect(block(anas, 2)).toHaveText(/ before$/);

  await everybodyMay("view");
  await expect(text(bobs)).toHaveAttribute("contenteditable", "false");
  await bobs.keyboard.type(" ignored");
  // What he typed before is saved and stays, and he goes on reading what Ana writes.
  await expectSaved(bobs);
  await caretAtEndOf(anas, 0);
  await anas.keyboard.type(" meanwhile");
  await expect(block(bobs, 0)).toHaveText(/ meanwhile$/);
  await expect(bobs.getByRole("region", { name: "Text that was not saved" })).toBeHidden();

  await everybodyMay("edit");
  await expect(text(bobs)).toHaveAttribute("contenteditable", "true");
  await caretAtEndOf(bobs, 2);
  await bobs.keyboard.type(" after");
  const after = (await settled()).join();
  expect(after).toContain(" before after");
  expect(after).not.toContain("ignored");
});

test("8. signing out waits for another tab with unsaved words, says so, and goes on when they are saved", async () => {
  const { anas, bobs } = pages();
  const { anasLine } = connections();
  await settled();
  const second = await anas.context().newPage();
  await second.goto("/");
  await expect(second.getByRole("button", { name: /^Account/ })).toBeVisible();

  // The first tab types, and nothing of it reaches the server.
  await caretAtEndOf(anas, 0);
  anasLine.hold();
  await anas.keyboard.type(" tab-one");
  await expect(said(anas)).toHaveAttribute("title", /^(Saving…|Not saved yet)$/);

  await second.getByRole("button", { name: /^Account/ }).click();
  await second.getByRole("menuitem", { name: "Sign out" }).click();
  const waiting = second.getByRole("dialog", { name: "Not everything is saved yet" });
  await expect(waiting).toContainText(
    "Another tab of this browser has changes that are not saved yet.",
  );
  await expectAccessible(second);
  // Nobody is signed out meanwhile, and the words are still where they were typed.
  await expect(block(anas, 0)).toHaveText(/ tab-one$/);
  expect(new URL(anas.url()).pathname).toContain("/p/");

  // The first tab gets a connection that works: its words are saved, and the sign-out goes on by
  // itself, in both tabs.
  await anasLine.break();
  await anasLine.mend();
  await expect(second).toHaveURL(/\/login/, { timeout: 20_000 });
  await expect(anas).toHaveURL(/\/login/, { timeout: 20_000 });
  await expect(block(bobs, 0)).toHaveText(/ tab-one$/);
});
