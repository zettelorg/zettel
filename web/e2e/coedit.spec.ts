import { expect, test, type Locator, type Page } from "@playwright/test";

import {
  block,
  caretAtEndOf,
  expectSaved,
  said,
  settled,
  shown,
  text,
  twoOnAPage,
  words,
  type Two,
} from "./coedit-page.ts";
import { call, expectFits, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

/**
 * Two people on one page: what each types reaches the other once it is stored, the top bar says
 * "Saved" only then, a connection that breaks loses nothing, and text that cannot be saved is shown
 * for copying before the page goes on without it.
 *
 * It needs a server that opens the socket of a page. Killing and restarting the server itself is not
 * done here, since a spec cannot reach its server's container: the connection of each browser is
 * broken instead, which is all that a browser sees of a restart.
 */

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** The two browsers, opened by the first test and used by all. */
const open: { two?: Two } = {};

function here(): Two {
  if (open.two === undefined) throw new Error("the first test failed");
  return open.two;
}

test("1. what Ana types is on Bob's page once it is saved, and each sees that the other is there", async ({
  browser,
}) => {
  open.two = await twoOnAPage(browser);
  const { anas, bobs } = here();
  await expect(anas.getByRole("img", { name: "Also on this page: Bob" })).toBeVisible();
  await expect(bobs.getByRole("img", { name: "Also on this page: Ana" })).toBeVisible();

  // Bob's caret is in Ana's text, with his name, as soon as he puts it somewhere.
  await caretAtEndOf(bobs, 2);
  await expect(text(anas).locator(".caret-name")).toHaveAttribute("data-name", "Bob");
  await bobs.keyboard.type("!");
  await expect(block(anas, 2)).toHaveText("three!");
  await settled(here());
  await expectAccessible(anas);
});

test("2. both type in one block at once, and no letter of either is lost", async () => {
  const { anas, bobs } = here();
  await caretAtEndOf(anas, 0);
  await caretAtEndOf(bobs, 0);
  await Promise.all([
    anas.keyboard.type("ABCDEFGHIJ", { delay: 25 }),
    bobs.keyboard.type("0123456789", { delay: 25 }),
  ]);
  const [first = ""] = words(await settled(here())).filter((line) => line.startsWith("one"));
  // Every letter once, and those of each in the order they were typed.
  expect(first).toHaveLength("one".length + 20);
  expect(first.replace(/[^A-J]/g, "")).toBe("ABCDEFGHIJ");
  expect(first.replace(/[^0-9]/g, "")).toBe("0123456789");
});

test("3. one indents a block while the other moves it, and both pages end the same", async () => {
  const { anas, bobs } = here();
  await caretAtEndOf(anas, 1);
  await caretAtEndOf(bobs, 1);
  await Promise.all([anas.keyboard.press("Tab"), bobs.keyboard.press("Control+Shift+ArrowUp")]);
  const after = await settled(here());
  // The block is there once, wherever it ended and however deep.
  expect(words(after).filter((line) => line === "two")).toEqual(["two"]);
  expect(after).toHaveLength(3);

  // And typing goes on in it for both.
  const at = after.findIndex((line) => line.endsWith("|two"));
  await caretAtEndOf(anas, at);
  await anas.keyboard.type(" and a half");
  await expect(block(bobs, at)).toHaveText("two and a half");
  await settled(here());
});

test("4. after a reload the page reads the same, and what is typed then is saved too", async () => {
  const { anas, bobs } = here();
  const before = await settled(here());
  await anas.reload();
  await expect(text(anas)).toBeVisible();
  await expect.poll(async () => shown(anas)).toEqual(before);
  await expectSaved(anas);
  await caretAtEndOf(anas, 2);
  await anas.keyboard.type("?");
  await expect(block(bobs, 2)).toHaveText(/\?$/);
  await settled(here());
});

test("5. the connection breaks while both type: each keeps typing, and all of it is saved after", async () => {
  const { anas, bobs, anasLine, bobsLine } = here();
  const before = await settled(here());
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
  const after = await settled(here());
  expect(after).toHaveLength(before.length);
  expect(after.join()).toContain("ana-offline");
  expect(after.join()).toContain("bob-offline");
});

test("6. words that cannot be saved are shown for copying before the page goes on without them", async () => {
  const { anas, bobs, anasLine } = here();
  await anas.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const before = await settled(here());
  const panel = anas.getByRole("region", { name: "Text that was not saved" });

  // The page starts over with a new document, as far as this browser can tell. With everything
  // saved nobody notices.
  await anasLine.break(4412);
  await anasLine.mend();
  expect(await settled(here())).toEqual(before);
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
  const after = await settled(here());
  // The page is as the server has it: without the words it never got.
  expect(after).toEqual(before);
  expect((await shown(bobs)).join()).not.toContain("lost-words");
  // The words stay on screen until she closes them.
  await expect(panel).toBeVisible();
  await panel.getByRole("button", { name: "Close, and drop this text" }).click();
  await expect(panel).toBeHidden();
});

test("7. Bob may only read for a while: his text takes no typing then, says nothing false, and takes it again", async () => {
  const { anas, bobs } = here();
  const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
  const path = { workspace_id: await workspaceId(anas, "family"), page_id: pageIdOf(anas) };
  // The page gets a list of its own, on which everybody may edit as before.
  const own = await call(anas, `POST ${P}/access/restrict`, {
    path,
    body: { keep: "current_people" },
  });
  expect(own.status, JSON.stringify(own.body)).toBe(200);
  const everybodyMay = async (level: "view" | "edit") => {
    const set = await call(anas, `PUT ${P}/access`, {
      path,
      body: { everyone: true, level },
    });
    expect(set.status, JSON.stringify(set.body)).toBe(200);
  };
  await settled(here());
  await caretAtEndOf(bobs, 2);
  await bobs.keyboard.type(" before");
  await expect(block(anas, 2)).toHaveText(/ before$/);

  await everybodyMay("view");
  await expect(text(bobs)).toHaveAttribute("contenteditable", "false");
  await bobs.keyboard.type(" ignored");
  // What he typed before stays, and he goes on reading what Ana writes. Whoever only reads has
  // nothing to save, so nothing is said of that.
  await expect(said(bobs)).toHaveCount(0);
  await caretAtEndOf(anas, 0);
  await anas.keyboard.type(" meanwhile");
  await expect(block(bobs, 0)).toHaveText(/ meanwhile$/);
  await expect(bobs.getByRole("region", { name: "Text that was not saved" })).toBeHidden();

  await everybodyMay("edit");
  await expect(text(bobs)).toHaveAttribute("contenteditable", "true");
  await caretAtEndOf(bobs, 2);
  await bobs.keyboard.type(" after");
  const after = (await settled(here())).join();
  expect(after).toContain(" before after");
  expect(after).not.toContain("ignored");
});

test("8. the page is not there any more when both come back: Ana, who made it, has all of its text to copy, and Bob only his unsaved words", async () => {
  const { anas, bobs, anasLine, bobsLine } = here();
  const all = await settled(here());
  await caretAtEndOf(bobs, 2);
  bobsLine.hold();
  await bobs.keyboard.type(" bobs-unsaved");
  // The rooms are away, as in a restart, and the page is deleted for good meanwhile: what a tab
  // finds after a backup was restored that is older than its page. The server says the same to
  // somebody who may not read a page any more, so only its maker is shown all of it again.
  await anasLine.break();
  await bobsLine.break();
  const path = { workspace_id: await workspaceId(anas, "family"), page_id: pageIdOf(anas) };
  const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
  expect((await call(anas, `POST ${P}/trash`, { path })).status).toBeLessThan(300);
  expect((await call(anas, `DELETE ${P}`, { path })).status).toBeLessThan(300);
  await anasLine.mend();
  await bobsLine.mend();
  // A tab finds out by itself, after two tries with a wait between them. News of the network makes
  // it try at once.
  const finds = async (page: Page, offer: Locator): Promise<void> => {
    await expect(async () => {
      await page.evaluate("window.dispatchEvent(new Event('online'))");
      await expect(offer).toBeVisible({ timeout: 1000 });
    }).toPass();
  };
  const whole = (page: Page) =>
    page.getByRole("region", { name: /^A page that was open here does not exist/ });
  const asked = (page: Page): string[] => {
    const dialogs: string[] = [];
    page.on("dialog", (dialog) => {
      dialogs.push(dialog.type());
      void dialog.accept();
    });
    return dialogs;
  };

  // Ana made the page and had saved everything. She has the whole text, and may go without a question.
  await finds(anas, whole(anas));
  await expect(whole(anas).getByRole("textbox", { name: "Text of the page" })).toHaveValue(
    all.map((line) => line.replace(/^\d+\|/, "")).join("\n"),
  );
  await expect(text(anas)).toBeHidden();
  await expectAccessible(anas);
  const hers = asked(anas);
  await anas.reload();
  await expect(anas.getByRole("button", { name: /^Account/ })).toBeVisible();
  expect(hers).toEqual([]);

  // Bob did not make it. He has his own unsaved words and nothing else of the page, and is asked
  // before he goes.
  const his = bobs.getByRole("textbox", { name: "Text that was not saved" });
  await finds(bobs, his);
  await expect(his).toHaveValue(" bobs-unsaved");
  await expect(whole(bobs)).toBeHidden();
  await expect(text(bobs)).toBeHidden();
  const question = bobs.waitForEvent("dialog");
  void bobs.reload({ timeout: 5000 }).catch(() => undefined);
  expect((await question).type()).toBe("beforeunload");
});
