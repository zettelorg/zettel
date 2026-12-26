import {
  expect,
  type Browser,
  type Locator,
  type Page,
  type WebSocketRoute,
} from "@playwright/test";

import { claim, newPerson } from "./support/app.ts";
import { join, menuOf, row, titleField } from "./support/pages.ts";

/**
 * What the browser tests of two people on one page share: `coedit` and `coedit-trouble`. Each of
 * them has a server of its own, so each begins with `twoOnAPage`.
 */

export const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
export const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
export const cy = { name: "Cy", email: "cy@example.org", password: "an admin with a passphrase" };

/**
 * The connection of a browser to the text of pages, which a test can break and mend. Requests and
 * the workspace's own socket go on, as when only the server's rooms are away.
 */
export class Line {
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

/** Ana and Bob, each in a browser, and the connection of each to the text of pages. */
export interface Two {
  anas: Page;
  bobs: Page;
  anasLine: Line;
  bobsLine: Line;
}

export const text = (page: Page): Locator => page.getByRole("textbox", { name: "Page text" });
export const block = (page: Page, index: number): Locator =>
  text(page).locator(":scope > .blk").nth(index);

/** What the top bar says about the changes on the page. */
export const said = (page: Page): Locator => page.locator("[data-save-state]");
export const expectSaved = (page: Page) => expect(said(page)).toHaveAttribute("title", "Saved");

/** Run in the page, as text: the blocks of the page with their depth, top to bottom. */
const blocksOfThePage = `[...document.querySelectorAll('[aria-label="Page text"] > .blk')].map((block) =>
  (block.style.getPropertyValue("--own-indent") || "0") + "|" +
  [...block.querySelectorAll(".blk-text, code")].map((part) => part.textContent).join(""))`;

/** The page as it reads: `"1|two"` is the line "two", one level in. */
export async function shown(page: Page): Promise<string[]> {
  const read: unknown = await page.evaluate(blocksOfThePage);
  return (Array.isArray(read) ? read : []).map(String);
}

export const words = (lines: readonly string[]): string[] =>
  lines.map((line) => line.replace(/^\d+\|/, "")).sort();

/**
 * Waits until both pages are saved and read the same, and answers with what they read. Both are
 * read anew each time: a page that is saved may still get what the other one has just stored.
 */
export async function settled({ anas, bobs }: Pick<Two, "anas" | "bobs">): Promise<string[]> {
  await expectSaved(anas);
  await expectSaved(bobs);
  const compared = async () => {
    const [hers, his] = await Promise.all([shown(anas), shown(bobs)]);
    const same = hers.length === his.length && hers.every((line, at) => line === his[at]);
    return same ? "the same" : `Ana: ${hers.join(" / ")}\nBob: ${his.join(" / ")}`;
  };
  await expect.poll(compared).toBe("the same");
  await expectSaved(anas);
  await expectSaved(bobs);
  return shown(anas);
}

/** Puts the caret at the end of a block. */
export async function caretAtEndOf(page: Page, index: number): Promise<void> {
  await block(page, index).click();
  await page.keyboard.press("End");
}

/**
 * Ana sets the server up and makes the page "Plan" with the lines one, two and three, and Bob, a
 * member, opens it. In browsers of the whole file: the page that a test is given closes when that
 * test ends.
 */
export async function twoOnAPage(browser: Browser): Promise<Two> {
  const anas = await newPerson(browser);
  await claim(anas, ana, "Family");
  const bobs = await join(anas, browser, bob, "member");
  const two = { anas, bobs, anasLine: await Line.to(anas), bobsLine: await Line.to(bobs) };

  await menuOf(anas, "General", "New page");
  await expect(titleField(anas)).toBeFocused();
  await anas.keyboard.type("Plan");
  await anas.keyboard.press("Enter");

  // A new page has no block yet. The first click into its text makes one.
  await expect(text(anas)).toBeVisible();
  await text(anas).click();
  await anas.keyboard.type("one");
  await anas.keyboard.press("Enter");
  await anas.keyboard.type("two");
  await anas.keyboard.press("Enter");
  await anas.keyboard.type("three");
  await expectSaved(anas);

  await row(bobs, "Plan").click();
  await expect(text(bobs)).toBeVisible();
  expect(words(await shown(bobs))).toEqual(["one", "three", "two"]);
  await expectSaved(bobs);
  return two;
}

/** Run in the page, as text: the things of the top bar that lie over each other, by their names. */
export const overlapsInTheTopBar = `(() => {
  const bar = document.querySelector("header");
  const parts = [...(bar?.querySelectorAll("button, a, [data-save-state], [role=img]") ?? [])]
    .map((part) => ({ part, box: part.getBoundingClientRect() }))
    .filter(({ box }) => box.width > 0 && box.height > 0);
  const name = (part) => part.getAttribute("aria-label") || part.getAttribute("title") || part.textContent;
  const bad = [];
  for (const [at, a] of parts.entries()) {
    if (a.box.left < 0 || a.box.right > window.innerWidth + 0.5) bad.push(name(a.part) + " leaves the window");
    for (const b of parts.slice(at + 1)) {
      if (a.part.contains(b.part) || b.part.contains(a.part)) continue;
      const apart = a.box.right <= b.box.left + 0.5 || b.box.right <= a.box.left + 0.5 ||
        a.box.bottom <= b.box.top + 0.5 || b.box.bottom <= a.box.top + 0.5;
      if (!apart) bad.push(name(a.part) + " over " + name(b.part));
    }
  }
  // With a fault, where everything is: the next reader need not measure again.
  const where = parts.map(({ part, box }) => name(part) + " " + Math.round(box.left) + "-" + Math.round(box.right));
  return bad.length === 0 ? bad : [...bad, where.join(", ")];
})()`;
