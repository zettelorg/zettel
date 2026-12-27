import { expect, test, type Page } from "@playwright/test";

import { claim, signIn } from "./support/app.ts";
import {
  crumbs,
  find,
  found,
  heading,
  join,
  makePage,
  menuOf,
  pageAddress,
  pageIdOf,
  row,
  rows,
  teamSpace,
  statusOf,
  titleField,
  tree,
  withoutReload,
} from "./support/pages.ts";
import { line } from "./support/search.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const cy = { name: "Cy", email: "cy@example.org", password: "an admin with a passphrase" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { plan: "", budget: "" };

/** How long somebody may still see a page after it was taken from them, in milliseconds. */
const SOON = 2_000;

/** Everything a page's sockets are sent from now on. */
function listenToSockets(page: Page): string[] {
  const heard: string[] = [];
  page.on("websocket", (socket) => {
    socket.on("framereceived", ({ payload }) => heard.push(payload.toString()));
  });
  return heard;
}

/** Opens the share dialog of the page `name` and answers with it. */
async function share(page: Page, name: string) {
  await menuOf(page, name, "Share…");
  return page.getByRole("dialog", { name: `Share “${name}”` });
}

/** Leaves the person of `page` alone on the list of a page, and answers when the server has done it. */
async function restrictToMyself(page: Page, name: string): Promise<void> {
  const dialog = await share(page, name);
  await dialog.getByRole("switch", { name: "Restrict this page" }).click();
  await dialog.getByRole("radio", { name: "Only me" }).check();
  const done = page.waitForResponse((answer) => answer.url().endsWith("/access/restrict"));
  await dialog.getByRole("button", { name: "Restrict page" }).click();
  expect((await done).status()).toBe(204);
}

test("1. what Ana writes and renames is in Bob's sidebar, breadcrumbs and window without a reload", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const bobs = await join(page, browser, bob, "member");
  await expect(row(bobs, "General")).toBeVisible();
  const bobStays = await withoutReload(bobs);

  // She makes the page in the space both can open, and one inside it, and types their titles.
  await menuOf(page, "General", "New page");
  await expect(titleField(page)).toBeFocused();
  await page.keyboard.type("Plan");
  await page.keyboard.press("Enter");
  known.plan = pageIdOf(page);
  await expect(row(bobs, "Plan")).toBeVisible();
  await page.getByRole("button", { name: "New page inside" }).click();
  await expect(titleField(page)).toHaveValue("");
  await page.keyboard.type("Budget");
  await page.keyboard.press("Enter");
  await expect(row(page, "Budget")).toBeVisible();
  known.budget = pageIdOf(page);
  expect(known.budget).not.toBe(known.plan);

  await row(bobs, "Plan").focus();
  await bobs.keyboard.press("ArrowRight");
  await expect(row(bobs, "Budget")).toHaveAttribute("aria-level", "3");
  await row(bobs, "Budget").getByRole("link").click();
  await expect(crumbs(bobs)).toContainText("Plan");
  // His other tab has the page itself open.
  const other = await bobs.context().newPage();
  await other.goto(pageAddress(known.plan));
  await expect(titleField(other)).toHaveValue("Plan");
  const otherStays = await withoutReload(other);

  await crumbs(page).getByRole("link", { name: "Plan" }).click();
  await titleField(page).fill("Plan for May");
  await expect(row(bobs, "Plan for May")).toBeVisible();
  await expect(row(bobs, "Plan")).toHaveCount(0);
  await expect(crumbs(bobs).getByRole("link", { name: "Plan for May" })).toBeVisible();
  await expect(titleField(other)).toHaveValue("Plan for May");
  await expect(other).toHaveTitle("Plan for May · Zettel");
  await bobStays();
  await otherStays();
});

test("2 and 3. a page that Ana restricts is gone within two seconds, and no admin finds it", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await row(page, "Plan for May").focus();
  await page.keyboard.press("ArrowRight");
  await expect(row(page, "Budget")).toBeVisible();

  // Bob has the page open, and in another tab the switcher with its title in it.
  const bobs = await browser.newContext().then((context) => context.newPage());
  await signIn(bobs, bob);
  await bobs.goto(pageAddress(known.budget));
  await expect(titleField(bobs)).toHaveValue("Budget");
  await expect(row(bobs, "Budget")).toBeVisible();
  const searching = await bobs.context().newPage();
  await searching.goto("/w/family");
  await expect(row(searching, "Plan for May")).toBeVisible();
  await find(searching, "budget");
  await expect(found(searching, "Pages")).toHaveText([/^Budget/]);
  const stays = [await withoutReload(bobs), await withoutReload(searching)];

  // Cy is an admin, and saw the page as long as everybody could.
  const cys = await join(page, browser, cy, "admin");
  const heard = listenToSockets(cys);
  await cys.goto(pageAddress(known.budget));
  await expect(titleField(cys)).toHaveValue("Budget");
  await expect.poll(() => heard.length).toBeGreaterThan(0);

  await restrictToMyself(page, "Budget");
  const since = Date.now();
  await Promise.all([
    expect(heading(bobs, "Not found")).toBeVisible({ timeout: SOON }),
    expect(row(bobs, "Budget")).toHaveCount(0, { timeout: SOON }),
    expect(found(searching, "Pages")).toHaveCount(0, { timeout: SOON }),
    expect(heading(cys, "Not found")).toBeVisible({ timeout: SOON }),
    expect(row(cys, "Budget")).toHaveCount(0, { timeout: SOON }),
  ]);
  expect(Date.now() - since, "milliseconds until it was gone everywhere").toBeLessThan(SOON);
  await expect(bobs.locator("body")).not.toContainText("Budget");
  await expect(searching.getByRole("combobox", { name: "Find a page" })).toHaveValue("budget");
  await expect(searching.getByRole("dialog")).not.toContainText("Budget");
  for (const stay of stays) await stay();

  // From here on Cy's socket must not name it, whatever Ana does with it. The rename of the page above
  // it shows that the socket still tells him the rest.
  heard.length = 0;
  await page.keyboard.press("Escape");
  await page.goto(pageAddress(known.budget));
  await titleField(page).fill("Budget 2027");
  await expect(row(page, "Budget 2027")).toBeVisible();
  await makePage(page, "Rent", { in: "page", page_id: known.budget });
  await titleField(page).fill("Budget");
  await expect(row(page, "Budget")).toBeVisible();
  await crumbs(page).getByRole("link", { name: "Plan for May" }).click();
  await titleField(page).fill("Plan");
  await expect(row(cys, "Plan")).toBeVisible();
  expect(heard.join("\n")).toContain(known.plan);
  expect(heard.join("\n")).not.toContain(known.budget);

  await cys.goto(pageAddress(known.budget));
  await expect(heading(cys, "Not found")).toBeVisible();
  await row(cys, "Plan").focus();
  await cys.keyboard.press("ArrowRight");
  await expect(row(cys, "Budget")).toHaveCount(0);
  await find(cys, "budget");
  await expect(line(cys, "Nothing found for “budget”.")).toBeVisible();
  expect(await statusOf(cys, known.budget)).toBe(404);
});

test("4. a page that Ana drags to her private space and back asks before it is shown to others", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await row(page, "Plan").focus();
  await page.keyboard.press("ArrowRight");
  // It takes its readers from where it is again, so that its place decides.
  const dialog = await share(page, "Budget");
  await dialog.getByRole("switch", { name: "Restrict this page" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Stop restricting" }).click();
  await expect(dialog.getByRole("switch", { name: "Restrict this page" })).not.toBeChecked();
  await page.keyboard.press("Escape");

  const bobs = await browser.newContext().then((context) => context.newPage());
  await signIn(bobs, bob);
  await row(bobs, "Plan").focus();
  await bobs.keyboard.press("ArrowRight");
  await expect(row(bobs, "Budget")).toBeVisible();

  await row(page, "Budget").dragTo(row(page, "Private"));
  const narrower = page.getByRole("alertdialog", { name: "Move “Budget” to your private space?" });
  await expect(narrower).toContainText(/Only you and .* will be able to open it\./);
  await narrower.getByRole("button", { name: "Move", exact: true }).click();
  await expect(row(page, "Budget")).toHaveAttribute("aria-level", "2");
  await expect(row(bobs, "Budget")).toHaveCount(0);
  await expect.poll(() => statusOf(bobs, known.budget)).toBe(404);

  // Back again: until she agrees nobody else can open it, and a "no" leaves it where it is.
  const wider = page.getByRole("alertdialog", { name: /^Move “Budget” to “?Plan”?\?$/ });
  const agreed = [false, true];
  for (const agrees of agreed) {
    await row(page, "Budget").dragTo(row(page, "Plan"));
    await expect(wider).toContainText(
      /Everyone who can open “?Plan”? will be able to open this page/,
    );
    expect(await statusOf(bobs, known.budget)).toBe(404);
    await wider.getByRole("button", { name: agrees ? "Move" : "Cancel", exact: true }).click();
    await expect(wider).toBeHidden();
    await expect(row(page, "Budget")).toHaveAttribute("aria-level", agrees ? "3" : "2");
    if (!agrees) expect(await statusOf(bobs, known.budget)).toBe(404);
  }
  await expect(row(bobs, "Budget")).toBeVisible();
  expect(await statusOf(bobs, known.budget)).toBe(200);
});

test("5. a page that Ana trashes leaves Bob's tree, and comes back to its old place", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  await makePage(page, "Notes", general);
  await makePage(page, "Travel", { in: "page", page_id: known.plan });
  // Between two others, so that its place says something.
  await makePage(page, "Holiday", general);
  await expect(row(page, "Holiday")).toBeVisible();
  await row(page, "Holiday").focus();
  await page.keyboard.press("Alt+ArrowUp");
  await page.keyboard.press("Alt+ArrowUp");
  await expect.poll(() => rows(page)).toEqual(["General", "Holiday", "Plan", "Notes", "Private"]);
  await expect(row(page, "Holiday")).not.toHaveAttribute("aria-busy", "true");

  const bobs = await browser.newContext().then((context) => context.newPage());
  await signIn(bobs, bob);
  await row(bobs, "Plan").focus();
  await bobs.keyboard.press("ArrowRight");
  const before = ["General", "Holiday", "Plan", "Budget", "Travel", "Notes", "Private"];
  await expect.poll(() => rows(bobs)).toEqual(before);
  const stays = await withoutReload(bobs);

  await menuOf(page, "Plan", "Move to trash");
  await expect.poll(() => rows(bobs)).toEqual(["General", "Holiday", "Notes", "Private"]);

  await page.goto("/w/family/trash");
  await page.getByRole("button", { name: "Restore Plan" }).click();
  await expect(page.getByText("The trash is empty")).toBeVisible();
  await expect.poll(() => rows(bobs)).toEqual(before);
  await stays();
});

test("10. Ana finds her last pages without a request, and a page by a misspelt title", async ({
  page,
}) => {
  await signIn(page, ana);
  await row(page, "Notes").getByRole("link").click();
  await expect(titleField(page)).toHaveValue("Notes");
  await row(page, "Holiday").getByRole("link").click();
  await expect(titleField(page)).toHaveValue("Holiday");
  await expect(tree(page).locator('[aria-current="page"]')).toHaveAccessibleName("Holiday");
  await page.waitForLoadState("networkidle");

  const sent: string[] = [];
  page.on("request", (request) => sent.push(`${request.method()} ${request.url()}`));
  await find(page, "");
  // The page on the screen is not one to go to.
  await expect(found(page, "Recent").first()).toHaveText(/^Notes/);
  expect(sent).toEqual([]);
  await page.keyboard.type("bugdet");
  await expect(found(page, "Similar titles").first()).toHaveText(/^Budget/);
  // It is what Enter opens once the server has said that no page has the word as it was typed.
  await expect(page.getByRole("option", { selected: true })).toHaveText(/^Budget/);
  expect(sent.filter((request) => !request.endsWith("/search"))).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(titleField(page)).toHaveValue("Budget");
  expect(pageIdOf(page)).toBe(known.budget);
});
