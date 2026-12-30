import { expect, test, type Page, type WebSocketRoute } from "@playwright/test";

import { block, caretAtEndOf, expectSaved, said, text } from "./coedit-page.ts";
import { call, claim, workspaceId } from "./support/app.ts";
import { makePage, ownSpace, pageAddress } from "./support/pages.ts";

/**
 * The text of a page over a reload, when its changes are not known to be stored. What did not reach
 * the server is shown for copying. What did reach it is on the page, and nothing is said: a notice
 * after every quick reload would soon be closed unread.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const W = "/api/workspaces/{workspace_id}";
const LINE = "Buy milk and bread for Friday";

/** The connection of one page of the browser to the text: a test can stop each of its directions. */
interface Wire {
  out: boolean;
  in: boolean;
}

/** Every socket for the text of a page goes through here. One that is opened later is whole again. */
async function wires(page: Page): Promise<Wire[]> {
  const all: Wire[] = [];
  await page.routeWebSocket(/\/pages\/[^/]+\/socket$/, (socket: WebSocketRoute) => {
    const wire: Wire = { out: true, in: true };
    all.push(wire);
    const server = socket.connectToServer();
    socket.onMessage((message) => {
      if (wire.out) server.send(message);
    });
    server.onMessage((message) => {
      if (wire.in) socket.send(message);
    });
  });
  return all;
}

/** What the server has of the text, as it says to anybody who asks. */
async function onTheServer(page: Page, page_id: string): Promise<string> {
  const { body } = await call(page, `GET ${W}/pages/{page_id}/body`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id },
  });
  return JSON.stringify(body);
}

/** The names of what this tab keeps of the text of pages. */
const kept = (page: Page) =>
  page.evaluate(`Object.keys(sessionStorage).filter((name) => name.includes("text-draft"))`);

const offer = (page: Page) => page.getByRole("region", { name: "Text that was not saved" });

/** The browser asks before a page with unsaved work goes. She goes all the same. */
async function reloadAnyway(page: Page): Promise<void> {
  page.once("dialog", (question) => void question.accept());
  await page.reload();
  await expect(text(page)).toBeVisible();
}

test("words that never arrived are shown for copying after a reload, and words that did are not", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  const id = await makePage(page, "List", { in: "space", space_id: await ownSpace(page) });
  const lines = await wires(page);
  await page.goto(pageAddress(id));
  await text(page).click();
  await page.keyboard.type(LINE);
  await expectSaved(page);

  await test.step("a quick reload: the server has the last word, and she has not heard of it", async () => {
    for (const wire of lines) wire.in = false;
    await caretAtEndOf(page, 0);
    await page.keyboard.type(" soon");
    await expect.poll(() => onTheServer(page, id)).toContain(`${LINE} soon`);
    await expect(said(page)).not.toHaveAttribute("title", "Saved");
    await reloadAnyway(page);
    await expect(block(page, 0)).toHaveText(`${LINE} soon`);
    await expectSaved(page);
    // The page was compared with what the tab had kept, which is forgotten: nothing is still to come.
    await expect.poll(() => kept(page)).toEqual([]);
    await expect(offer(page)).toBeHidden();
  });

  await test.step("a loss: the same line once more, which never left the browser", async () => {
    for (const wire of lines) wire.out = false;
    await caretAtEndOf(page, 0);
    await page.keyboard.press("Enter");
    await page.keyboard.type(`${LINE} soon`);
    await expect(said(page)).toHaveAttribute("title", /^Not saved yet/);
    await reloadAnyway(page);
    await expect(offer(page).getByRole("heading")).toHaveText(
      "These edits may not have been saved",
    );
    await expect(offer(page).getByRole("textbox")).toHaveValue(`${LINE} soon`);
    await expectSaved(page);
    await expect(block(page, 1)).toBeHidden();
  });

  await test.step("the offer is there after another reload, until she closes it", async () => {
    await reloadAnyway(page);
    await expect(offer(page).getByRole("textbox")).toHaveValue(`${LINE} soon`);
    await offer(page).getByRole("button", { name: "Close, and drop this text" }).click();
    await expect.poll(() => kept(page)).toEqual([]);
    await page.reload();
    await expectSaved(page);
    await expect(offer(page)).toBeHidden();
  });
});
