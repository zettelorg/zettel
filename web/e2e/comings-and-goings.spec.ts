import { expect, test, type Page } from "@playwright/test";

import { answer, line } from "./support/search.ts";

import {
  call,
  claim,
  fillAccount,
  listen,
  newPerson,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";
import {
  find,
  found,
  heading,
  join,
  joinHere,
  makePage,
  ownSpace,
  pageAddress,
  row,
  rows,
  teamSpace,
  statusOf,
  titleField,
  tree,
} from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const cy = { name: "Cy", email: "cy@example.org", password: "an admin with a passphrase" };
const gus = { name: "Gus", email: "gus@example.org", password: "only here for the menu" };
const dora = { name: "Dora", email: "dora@example.org", password: "sits at the same computer" };

const W = "/api/workspaces/{workspace_id}";

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** Words that nothing else on the server has, so that finding one is a leak and nothing else. */
const titles = { shown: "Menu for Saturday", below: "Shopping", hidden: "Quartz ledger" };
const bobs = { diary: "Zircon diary", kept: "Tourmaline list" };

test("6. a guest whom Ana invites to one page sees that page and what is in it, and nothing else", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const shown = await makePage(page, titles.shown, general);
  await makePage(page, titles.below, { in: "page", page_id: shown });
  const hidden = await makePage(page, titles.hidden, general);
  await row(page, titles.shown).getByRole("link").click();
  await page.getByRole("button", { name: "Share", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: `Share “${titles.shown}”` });
  await dialog.getByRole("textbox", { name: "Add people or groups" }).fill(gus.email);
  await dialog.getByRole("button", { name: `Invite ${gus.email} as a guest…` }).click();
  await page.getByRole("button", { name: "Create invite" }).click();
  const link = await page.getByRole("textbox", { name: "Invite link" }).inputValue();

  const heard: string[] = [];
  const guests = await newPerson(browser);
  listen(guests, heard);
  await guests.goto(link);
  await expect(guests.getByRole("heading", { level: 1, name: "Join Family" })).toBeVisible();
  await fillAccount(guests, gus);
  await guests.getByRole("button", { name: "Create account and join" }).click();
  await expect(tree(guests)).toBeVisible();
  await row(guests, titles.shown).focus();
  await guests.keyboard.press("ArrowRight");
  await expect.poll(() => rows(guests)).toEqual(["Shared with me", titles.shown, titles.below]);
  await row(guests, titles.shown).getByRole("link").click();
  await expect(heading(guests, titles.shown)).toBeVisible();
  await expect(guests.getByRole("button", { name: "Share", exact: true })).toHaveCount(0);

  // The server says the same: no spaces, no list of members, no other page.
  const path = { workspace_id: await workspaceId(guests, "family") };
  expect(await call(guests, `GET ${W}/spaces`, { path })).toEqual({ status: 200, body: [] });
  expect((await call(guests, `GET ${W}/members`, { path })).status).toBe(403);
  expect(await statusOf(guests, hidden)).toBe(404);
  await guests.goto(pageAddress(hidden));
  await expect(heading(guests, "Not found")).toBeVisible();
  await guests.goto("/w/family/settings/members");
  await expect(guests.getByRole("main")).not.toContainText(ana.email);
  // Without the addresses, which the test itself asked for.
  const all = heard.map((answer) => answer.slice(answer.indexOf("\n"))).join("\n");
  expect(all).toContain(titles.shown);
  for (const secret of [titles.hidden, hidden, "General", ana.email]) {
    expect(all).not.toContain(secret);
  }
});

test("7. what Bob leaves behind has no title until an admin takes it over, with a reason in the log", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const cys = await join(page, browser, cy, "admin");
  const heard: string[] = [];
  listen(cys, heard);
  const his = await join(page, browser, bob, "member");
  const diary = await makePage(his, bobs.diary, {
    in: "space",
    space_id: await ownSpace(his),
  });
  await his.goto("/w/family/settings/general");
  await his.getByRole("button", { name: "Leave workspace…" }).click();
  await his.getByRole("alertdialog").getByRole("button", { name: "Leave workspace" }).click();
  await expect(his).toHaveURL(/\/no-workspace$/);

  await cys.goto("/w/family/settings/orphans");
  const table = cys.getByRole("table", { name: "Pages without an owner in Family" });
  const line = table.getByRole("row").filter({ hasText: "1 page" });
  await expect(line).toContainText("Bob");
  await expect(table.getByRole("button", { name: /^Take over/ })).toHaveCount(1);
  expect(await statusOf(cys, diary)).toBe(404);
  expect(heard.join("\n")).not.toContain(bobs.diary);

  await line.getByRole("button", { name: /^Take over/ }).click();
  const dialog = cys.getByRole("dialog", { name: "Take over this space?" });
  // Nothing is taken over without a reason.
  await expect(dialog.getByRole("button", { name: "Take over" })).toBeDisabled();
  await dialog.getByRole("textbox", { name: "Reason" }).fill("Bob has left the family");
  await dialog.getByRole("button", { name: "Take over" }).click();
  await expect(cys.getByText("Every page has an owner")).toBeVisible();
  await row(cys, bobs.diary).getByRole("link").click();
  await expect(titleField(cys)).toHaveValue(bobs.diary);

  await cys.goto("/w/family/settings/audit");
  await expect(cys.getByRole("table", { name: "Audit log of Family" })).toContainText(
    "Cy took over pages that nobody could manage any more. Reason given: Bob has left the family",
  );
});

/** Every text this browser keeps between visits, with the names it is kept under. */
const keptByTheBrowser = `new Promise(async (resolve) => {
  const kept = Object.entries({ ...localStorage, ...sessionStorage }).flat();
  for (const { name } of await indexedDB.databases()) {
    const database = await new Promise((done) => {
      const open = indexedDB.open(name);
      open.onsuccess = () => done(open.result);
    });
    for (const store of database.objectStoreNames) {
      const read = database.transaction(store).objectStore(store);
      for (const request of [read.getAllKeys(), read.getAll()]) {
        kept.push(await new Promise((done) => {
          request.onsuccess = () => done(JSON.stringify(request.result));
        }));
      }
    }
    database.close();
  }
  resolve(kept.join("\\n"));
})`;

const kept = async (page: Page) => String(await page.evaluate(keptByTheBrowser));

test("8. whoever signs in after Bob in the same browser sees none of the old titles", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const shared = await newPerson(browser);
  await joinHere(page, shared, { ...bob, email: "bob.again@example.org" }, "member");
  await makePage(shared, bobs.kept, { in: "space", space_id: await ownSpace(shared) });
  await row(shared, bobs.kept).getByRole("link").click();
  await expect(titleField(shared)).toHaveValue(bobs.kept);
  // The browser keeps a copy of his pages for his next visit. There is something to forget.
  await expect.poll(() => kept(shared), { timeout: 15_000 }).toContain(bobs.kept);

  await shared.getByRole("button", { name: "Account: Bob" }).click();
  await shared.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(shared).toHaveURL(/\/login/);
  const heard: string[] = [];
  listen(shared, heard);
  await joinHere(page, shared, dora, "guest");
  await expect(shared.getByRole("button", { name: "Account: Dora" })).toBeVisible();
  // As a guest without any page she is shown nothing at all, so every word of a title is a leak.
  const old = [bobs.kept, titles.shown, titles.below, titles.hidden];
  await shared.keyboard.press("Control+k");
  await expect(shared.getByRole("combobox", { name: "Find a page" })).toBeFocused();
  await expect(found(shared, "Recent")).toHaveCount(0);
  await shared.keyboard.press("Escape");
  // The server does not search yet, and a list never says "nothing found" where nobody looked:
  // the test answers for it. Once the server searches, its own answer belongs here.
  await answer(shared, () => []);
  await find(shared, bobs.kept);
  await expect(line(shared, `Nothing found for “${bobs.kept}”.`)).toBeVisible();
  await shared.keyboard.press("Escape");
  await shared.goBack();
  await shared.goto("/w/family");
  const everywhere = [
    await shared.locator("body").innerText(),
    await kept(shared),
    heard.join("\n"),
  ];
  for (const title of old) {
    for (const place of everywhere) expect(place).not.toContain(title);
  }
  expect(read((await call(shared, "GET /api/session")).body, "me", "display_name")).toBe("Dora");
});
