import { expect, test } from "@playwright/test";

import {
  ana,
  block,
  caretAtEndOf,
  cy,
  expectSaved,
  overlapsInTheTopBar,
  said,
  settled,
  shown,
  text,
  twoOnAPage,
  words,
  type Two,
} from "./coedit-page.ts";
import { call, expectFits } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { join } from "./support/pages.ts";

/**
 * Two people on one page when something is in the way: a narrow screen, a page that starts over, a
 * session that ends, a clock that is set back, and ways out of a tab that has unsaved words. Whatever
 * happens, every letter is on the page or shown for copying, and nothing is called saved that is not.
 *
 * The connection of a browser is broken by the test, which is all that a browser sees of a server
 * that restarts.
 */

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** The two browsers, opened by the first test and used by all. */
const open: { two?: Two } = {};

function here(): Two {
  if (open.two === undefined) throw new Error("the first test failed");
  return open.two;
}

test("1. Ana and Bob are on one page, and both read the same", async ({ browser }) => {
  open.two = await twoOnAPage(browser);
  expect(words(await settled(here()))).toEqual(["one", "three", "two"]);
});

test("2. on a phone, with two others on the page and words unsaved, nothing in the top bar lies over anything", async ({
  browser,
}) => {
  const { anas, anasLine } = here();
  await settled(here());
  const cys = await join(anas, browser, cy, "member");
  await cys.goto(new URL(anas.url()).pathname);
  await expect(text(cys)).toBeVisible();
  await expect(anas.getByRole("img", { name: "Also on this page: Bob, Cy" })).toBeVisible();
  await anas.setViewportSize({ width: 390, height: 844 });
  await caretAtEndOf(anas, 0);
  await anasLine.break();
  await anas.keyboard.type(" narrow");
  await expect(said(anas)).toHaveAttribute("title", "Not saved yet: no connection");
  expect(await anas.evaluate(overlapsInTheTopBar)).toEqual([]);
  // The way out can be tapped, which it could not when the page's menu lay over it.
  await anas.getByRole("button", { name: /^Account/ }).click();
  await expect(anas.getByRole("menuitem", { name: "Sign out" })).toBeVisible();
  await anas.keyboard.press("Escape");
  await expectFits(anas);
  await anasLine.mend();
  await expectSaved(anas);
  expect(await anas.evaluate(overlapsInTheTopBar)).toEqual([]);
  await anas.setViewportSize({ width: 1280, height: 720 });
  await cys.context().close();
  await settled(here());
});

test("3. the page starts over in the middle of a word: every letter is on the page or on offer, and the caret is back in its block", async () => {
  const { anas, anasLine } = here();
  const before = await settled(here());
  await caretAtEndOf(anas, 1);
  const letters = "abcdefghijklmnopqrstuvwxyz";
  const typing = anas.keyboard.type(letters, { delay: 30 });
  await anas.waitForTimeout(250);
  // From here on there is no document to type into, until the connection is mended.
  anasLine.hold();
  await anas.waitForTimeout(100);
  await anasLine.break(4412);
  await anas.waitForTimeout(250);
  await anasLine.mend();
  await typing;
  const after = await settled(here());
  const offers = anas.getByRole("textbox", { name: "Text that was not saved" });
  const onOffer = (await offers.count()) > 0 ? await offers.first().inputValue() : "";
  const onPage = after.join("\n");
  const missing = Array.from(letters).filter(
    (letter) => !onPage.includes(letter) && !onOffer.includes(letter),
  );
  expect(missing).toEqual([]);
  expect(after).toHaveLength(before.length);
  // The letters are shown as she saw them: with the word that they were typed onto.
  expect(onOffer).toMatch(/^two/);
  // What she typed into the document that was given up is on offer: nothing was typed again for her.
  expect(onOffer).not.toBe("");
  // She is still typing in the text, at the end of the line she was in, and that is saved.
  await expect(text(anas)).toBeFocused();
  await anas.keyboard.type("!");
  expect((await settled(here()))[1]).toMatch(/!$/);
  // Away for longer than the text goes on taking typing: the caret is back when the page goes on.
  await anasLine.break(4412);
  await expect(text(anas)).toHaveAttribute("contenteditable", "false");
  await anasLine.mend();
  await expect(text(anas)).toBeFocused();
  // Nothing has changed in that line: the caret is where it was in it.
  await anas.keyboard.type("#");
  expect((await settled(here()))[1]).toMatch(/!#$/);
  const panel = anas.getByRole("region", { name: "Text that was not saved" });
  if (await panel.isVisible()) {
    await panel.getByRole("button", { name: "Close, and drop this text" }).click();
  }
});

test("4. text on offer that is nowhere else is asked about before a reload and before signing out", async () => {
  const { anas, anasLine } = here();
  await settled(here());
  await caretAtEndOf(anas, 1);
  anasLine.hold();
  await anas.keyboard.type(" only-on-offer");
  await anasLine.break(4412);
  await anasLine.mend();
  const panel = anas.getByRole("region", { name: "Text that was not saved" });
  await expect(panel.getByRole("textbox")).toHaveValue(" only-on-offer");
  await expectSaved(anas);

  // The browser asks before the tab is loaded anew, and she stays.
  const asked = anas.waitForEvent("dialog");
  // It never ends: she stays, and nothing is loaded.
  void anas.reload({ timeout: 5000 }).catch(() => undefined);
  const question = await asked;
  expect(question.type()).toBe("beforeunload");
  await question.dismiss();
  await expect(panel.getByRole("textbox")).toHaveValue(" only-on-offer");

  // Signing out shows it once more, and waits for nothing: it can never be saved.
  await anas.getByRole("button", { name: /^Account/ }).click();
  await anas.getByRole("menuitem", { name: "Sign out" }).click();
  const dialog = anas.getByRole("dialog", { name: "This is not saved" });
  await expect(dialog.getByRole("textbox")).toHaveValue(" only-on-offer");
  await expectAccessible(anas);
  await dialog.getByRole("button", { name: "Stay signed in" }).click();
  await expect(dialog).toBeHidden();
  expect(new URL(anas.url()).pathname).toContain("/p/");
  await panel.getByRole("button", { name: "Close, and drop this text" }).click();
  await expect(panel).toBeHidden();
});

test("5. a tab that is too busy to answer is not taken for one with nothing", async () => {
  const { anas, anasLine } = here();
  await settled(here());
  const second = await anas.context().newPage();
  await second.goto("/");
  await expect(second.getByRole("button", { name: /^Account/ })).toBeVisible();
  await caretAtEndOf(anas, 0);
  anasLine.hold();
  await anas.keyboard.type(" busy-tab");
  await expect(said(anas)).toHaveAttribute("title", /^(Saving…|Not saved yet)$/);
  // Its thread is taken for six seconds: it hears no question and gives no answer.
  void anas.evaluate("(() => { const end = Date.now() + 6000; while (Date.now() < end); })()");
  await second.getByRole("button", { name: /^Account/ }).click();
  await second.getByRole("menuitem", { name: "Sign out" }).click();
  const dialog = second.getByRole("dialog", { name: "Not everything is saved yet" });
  await expect(dialog).toContainText(
    "Another tab has changes that are not saved yet, and it does not answer.",
  );
  await dialog.getByRole("button", { name: "Stay signed in" }).click();
  await second.close();
  // Nobody was signed out, and the words are saved once the tab is itself again.
  await expect(block(anas, 0)).toHaveText(/ busy-tab$/);
  await anasLine.break();
  await anasLine.mend();
  await settled(here());
});

test("6. the session ends: the page says so, takes no typing, offers what was unsent, and saves it after signing in again", async () => {
  const { anas, bobs, anasLine } = here();
  await settled(here());
  await caretAtEndOf(anas, 0);
  anasLine.hold();
  await anas.keyboard.type(" before-the-end");
  // Her session is ended on the server, as when an admin ends it or it runs out.
  const ended = await call(anas, "POST /api/auth/logout");
  expect(ended.status).toBeLessThan(300);
  const panel = anas.getByRole("region", { name: "Text that was not saved" });
  await expect(panel.getByRole("textbox")).toHaveValue(" before-the-end");
  await expect(said(anas)).toHaveAttribute("title", "You are signed out");
  await expect(text(anas)).toHaveAttribute("contenteditable", "false");
  // The question to sign in comes only when she has seen what was unsent.
  await expect(anas.getByRole("dialog")).toBeHidden();
  await panel.getByRole("button", { name: "Close", exact: true }).click();
  const dialog = anas.getByRole("dialog", { name: "Sign in again" });
  await dialog.getByLabel("Email address").fill(ana.email);
  await dialog.getByRole("textbox", { name: "Password", exact: true }).fill(ana.password);
  await anasLine.mend();
  await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(dialog).toBeHidden();
  // The page goes on by itself: the words are saved, and Bob has them.
  await expectSaved(anas);
  await expect(block(bobs, 0)).toHaveText(/ before-the-end$/);
  await expect(text(anas)).toHaveAttribute("contenteditable", "true");
  await settled(here());
});

test("7. a clock of the day that goes back an hour holds nothing up", async () => {
  const { anas } = here();
  await settled(here());
  await anas.evaluate(
    "(() => { const real = Date.now.bind(Date); Date.now = () => real() - 3600000; })()",
  );
  await caretAtEndOf(anas, 2);
  await anas.keyboard.type(" back-in-time");
  await expectSaved(anas);
  expect((await settled(here())).join()).toContain("back-in-time");
});

test("8. a page without a connection and with nothing unsent says that others may not be seen, and Saved once it has their words", async () => {
  const { anas, bobs, anasLine } = here();
  await settled(here());
  await anasLine.break();
  // After two seconds, and without alarm: nothing of hers is at risk.
  await expect(said(anas)).toHaveAttribute(
    "title",
    "No connection: you may not see what others write",
  );
  await expect(said(anas)).toHaveAttribute("data-save-state", "note");
  await expect(anas.getByRole("status").filter({ hasText: "No connection" })).toHaveCount(1);
  await caretAtEndOf(bobs, 2);
  await bobs.keyboard.type(" unseen");
  await expectSaved(bobs);
  await expect(block(anas, 2)).not.toHaveText(/ unseen$/);
  await anasLine.mend();
  await expectSaved(anas);
  await expect(block(anas, 2)).toHaveText(/ unseen$/);
  await settled(here());
});

test("9. the server has no room for a page of somebody who has too much open: the page says what to do, keeps what is typed, and goes on", async () => {
  const { anas, bobs, anasLine } = here();
  await settled(here());
  const notice = anas.getByRole("note", { name: "You have too many pages open" });
  await anasLine.break(4429);
  await expect(notice).toContainText("Close one, and this one goes on.");
  await expect(said(anas)).toHaveAttribute("title", "Waiting: too many pages open");
  await caretAtEndOf(anas, 0);
  await anas.keyboard.type(" no-room");
  await expect(said(anas)).toHaveAttribute("title", "Not saved yet: too many pages open");
  await expectAccessible(anas);
  await anasLine.mend();
  await expectSaved(anas);
  await expect(notice).toBeHidden();
  await expect(block(bobs, 0)).toHaveText(/ no-room$/);
  await settled(here());
});

test("10. while a new document is on its way, what is typed into the search box and into a password field stays there", async () => {
  const { anas, bobs, anasLine } = here();
  const before = await settled(here());
  await caretAtEndOf(anas, 1);
  await anas.keyboard.type("?");
  await expectSaved(anas);

  // The page starts over and the server is away. She looks for another page meanwhile.
  await anasLine.break(4412);
  await anas.keyboard.press("Control+k");
  const search = anas.getByRole("combobox", { name: "Find a page" });
  await expect(search).toBeFocused();
  await anas.keyboard.type("private-search");
  await expect(search).toHaveValue("private-search");
  // A key of the browser's own is left to the browser: nothing has prevented it.
  await anas.evaluate(`window.addEventListener("keydown", (event) => {
    if (event.key === "F5") document.body.dataset.f5 = String(event.defaultPrevented);
  })`);
  await anas.keyboard.press("F5");
  await expect(anas.locator("body")).toHaveAttribute("data-f5", "false");
  // The first Escape empties the box, the second one closes it.
  await anas.keyboard.press("Escape");
  await anas.keyboard.press("Escape");
  await expect(search).toBeHidden();
  await anasLine.mend();
  await expectSaved(anas);

  // The same with a session that has ended: the password goes into its field, and nowhere else.
  await caretAtEndOf(anas, 1);
  await anasLine.break(4412);
  const ended = await call(anas, "POST /api/auth/logout");
  expect(ended.status).toBeLessThan(300);
  const dialog = anas.getByRole("dialog", { name: "Sign in again" });
  await dialog.getByLabel("Email address").fill(ana.email);
  const password = dialog.getByRole("textbox", { name: "Password", exact: true });
  await password.focus();
  await anas.keyboard.type(ana.password);
  await expect(password).toHaveValue(ana.password);
  await anasLine.mend();
  await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(dialog).toBeHidden();

  // Bob reads what was on the page before, and the one sign she typed into it.
  const after = await settled(here());
  expect(after).toEqual(before.map((line, at) => (at === 1 ? `${line}?` : line)));
  const his = (await shown(bobs)).join("\n");
  expect(his).not.toContain("private");
  expect(his).not.toContain(ana.password);
});

test("11. words that were not saved stay on offer when their line is only moved in the second after the page started over", async () => {
  const { anas, anasLine } = here();
  const before = await settled(here());
  await caretAtEndOf(anas, 0);
  anasLine.hold();
  await anas.keyboard.type(" moved-unsent");
  await anasLine.break(4412);
  const offer = anas.getByRole("region", { name: "Text that was not saved" }).getByRole("textbox");
  await expect(offer).toHaveValue(" moved-unsent");
  // The page still takes what she does, for a second. She only moves the line.
  await anas.keyboard.press("Control+Shift+ArrowDown");
  await expect.poll(async () => (await shown(anas))[1]).toMatch(/ moved-unsent$/);
  await anasLine.mend();
  await expectSaved(anas);
  expect(await settled(here())).toEqual(before);
  // The words are on no page, so they are still on offer.
  await expect(offer).toHaveValue(/ moved-unsent/);
  await anas
    .getByRole("region", { name: "Text that was not saved" })
    .getByRole("button", { name: "Close, and drop this text" })
    .click();
});

test("12. signing out waits for another tab with unsaved words, says so, and goes on when they are saved", async () => {
  const { anas, bobs, anasLine } = here();
  await settled(here());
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
