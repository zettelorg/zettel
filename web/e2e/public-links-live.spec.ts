import { expect, type Page, test } from "@playwright/test";

import { call, claim, expectFits, newPerson, read, signIn, whoAmI } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import {
  heading,
  join,
  joinHere,
  makePage,
  ownSpace,
  pageAddress,
  row,
  teamSpace,
  withoutReload,
} from "./support/pages.ts";
import {
  badge,
  link,
  linkAction,
  linkRow,
  makeLink,
  newLink,
  P,
  path,
  publicPart,
  type Reach,
  shownAddress,
  title,
  visitor,
  write,
} from "./public-links-page.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "correct horse battery" };
const gus = { name: "Gus", email: "gus@example.org", password: "correct horse battery" };
const dan = { name: "Dan", email: "dan@example.org", password: "correct horse battery" };
const eva = { name: "Eva", email: "eva@example.org", password: "correct horse battery" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { plan: "", budget: "", address: "" };

/** Has the one link of a page, which is called "Press", show something else. */
async function shows(page: Page, page_id: string, reach: Reach): Promise<void> {
  const on = await path(page, page_id);
  const listed = await call(page, `GET ${P}/public-links`, { path: on });
  const changed = await call(page, `PATCH ${P}/public-links/{link_id}`, {
    path: { ...on, link_id: read(listed.body, "items", "0", "id") },
    body: { shows: reach },
  });
  expect(changed.status, JSON.stringify(changed.body)).toBe(200);
}

/** Shares a page with one person by name. */
async function share(admin: Page, page_id: string, other: Page, level: "view" | "edit" | "full") {
  const shared = await call(admin, `PUT ${P}/access`, {
    path: await path(admin, page_id),
    body: {
      user_id: (await whoAmI(other)).id,
      level,
    },
  });
  expect(shared.status, JSON.stringify(shared.body)).toBe(200);
}

test("1. whoever has a page open sees that it becomes public and stops being public, without a reload", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  known.budget = await makePage(page, "Budget", { in: "page", page_id: known.plan });

  const bobs = await join(page, browser, bob, "member");
  await bobs.goto(pageAddress(known.plan));
  await expect(heading(bobs, "Plan")).toBeVisible();
  await row(bobs, "Plan").focus();
  await bobs.keyboard.press("ArrowRight");
  await expect(row(bobs, "Budget")).toBeVisible();
  await expect(badge(bobs)).toHaveCount(0);
  const stillHere = await withoutReload(bobs);

  // Ana makes the link in the share dialog.
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");
  await makeLink(page, part, "Press");
  await shownAddress(page).getByRole("button", { name: "Done" }).click();
  await expect(linkRow(part, "Press")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(badge(page)).toBeVisible();
  await expect(row(page, "Plan")).toHaveAccessibleDescription("Public");

  // Bob has it in the bar and in the tree, for the page and for the one below it.
  await expect(badge(bobs)).toBeVisible();
  await expect(row(bobs, "Plan")).toHaveAccessibleDescription("Public");
  await expect(row(bobs, "Budget")).toHaveAccessibleDescription("Public");

  // The link shows the page alone from now on: the one below it is public no more.
  await shows(page, known.plan, "page");
  await expect(row(bobs, "Budget")).toHaveAccessibleDescription("");
  await expect(row(bobs, "Plan")).toHaveAccessibleDescription("Public");
  await expect(badge(bobs)).toBeVisible();
  await shows(page, known.plan, "page_and_below");
  await expect(row(bobs, "Budget")).toHaveAccessibleDescription("Public");

  // Ana ends it, and both marks go.
  const again = await publicPart(page, "Plan");
  await linkAction(page, again, "the link “Press”", "End link…");
  await page
    .getByRole("alertdialog", { name: "End the link “Press” of “Plan”?" })
    .getByRole("button", { name: "End link" })
    .click();
  await expect(again.getByRole("listitem")).toHaveCount(0);
  await expect(newLink(again)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(badge(page)).toHaveCount(0);
  await expect(badge(bobs)).toHaveCount(0);
  await expect(row(page, "Plan")).toHaveAccessibleDescription("");
  for (const name of ["Plan", "Budget"]) {
    await expect(row(bobs, name)).toHaveAccessibleDescription("");
  }
  await stillHere();
  await bobs.context().close();
});

test("2. on a phone somebody without a Share button reads the word, and nothing is drawn over the name of the page", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const guests = await newPerson(browser, { viewport: { width: 390, height: 844 } });
  await joinHere(page, guests, gus, "guest");
  await share(page, known.plan, guests, "view");
  await guests.goto(pageAddress(known.plan));
  await expect(heading(guests, "Plan")).toBeVisible();
  await expect(guests.getByRole("button", { name: "Share", exact: true })).toHaveCount(0);
  await expect(badge(guests)).toHaveCount(0);

  // A guest who can open the page is told like everybody else who can.
  known.address = (await link(page, known.plan, "page_and_below")).address;
  await expect(badge(guests)).toBeVisible();
  const [name, mark] = await Promise.all([
    guests
      .getByRole("navigation", { name: "Breadcrumb" })
      .locator("[aria-current=page]")
      .boundingBox(),
    badge(guests).boundingBox(),
  ]);
  expect((name?.x ?? Infinity) + (name?.width ?? 0)).toBeLessThanOrEqual(mark?.x ?? 0);
  expect((mark?.x ?? Infinity) + (mark?.width ?? 0)).toBeLessThanOrEqual(390);
  await expectFits(guests);
  await expectAccessible(guests);
  await guests.context().close();
});

test("3. a visitor is told whose page it is and which links leave, and a member reads links as before", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await write(
    page,
    known.plan,
    "We go by train. The [timetable](https://example.org/trains) says when. [Sign in again](http://localhost:8080/sign-in) to go on.",
  );
  const visit = await visitor(browser);
  await visit.page.goto(known.address);
  await expect(title(visit.page, "Plan")).toBeVisible();

  // Above everything that the stranger wrote.
  const whose = visit.page.getByText(
    "Somebody shared this page by a link. They wrote it, not this site.",
  );
  await expect(whose).toBeVisible();
  const [said, name] = await Promise.all([
    whose.boundingBox(),
    title(visit.page, "Plan").boundingBox(),
  ]);
  expect((said?.y ?? Infinity) + (said?.height ?? 0)).toBeLessThanOrEqual(name?.y ?? 0);

  const text = visit.page.getByRole("article");
  const leaving = text.getByRole("link", { name: "timetable" });
  await expect(leaving).toHaveText("timetable (leaves this site for example.org)");
  await expect(leaving.locator("svg.rb-leaves")).toBeVisible();
  await expect(leaving).toHaveAttribute("rel", "noopener noreferrer nofollow");
  await expect(leaving).toHaveAttribute("target", "_blank");
  // A link into the app of this server is its words: a page that says "sign in" leads nowhere here.
  await expect(text).toContainText("Sign in again to go on.");
  await expect(text.getByRole("link")).toHaveCount(1);
  await expectFits(visit.page);
  await expectAccessible(visit.page);
  await visit.page.setViewportSize({ width: 390, height: 844 });
  await expect(whose).toBeVisible();
  await expectFits(visit.page);
  await visit.page.context().close();

  // The people of the workspace wrote it for each other: nothing is marked for them.
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  await expect(page.getByRole("main").getByText("timetable", { exact: true })).toBeVisible();
  await expect(page.locator(".rb-leaves")).toHaveCount(0);
});

test("4. the question before a restore names the page whose link shows the old place", async ({
  page,
}) => {
  await signIn(page, ana);
  const trashed = await call(page, `POST ${P}/trash`, { path: await path(page, known.budget) });
  expect(trashed.status).toBe(200);
  await page.goto("/w/family/trash");
  await page.getByRole("button", { name: "Restore Budget" }).click();
  const question = page.getByRole("alertdialog", { name: "Make “Budget” public?" });
  await expect(question).toContainText(
    "Anybody with the link of “Plan” will be able to read “Budget” and the pages below it, without an account.",
  );
  await question.getByRole("button", { name: "Restore and make public" }).click();
  await expect(page.getByText("Restored “Budget”")).toBeVisible();
});

test("5. an admin ends a link from the settings without full access to its page, and can do nothing else with it", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const wishes = await makePage(page, "Wishes", general);
  const restricted = await call(page, `POST ${P}/access/restrict`, {
    path: await path(page, wishes),
    body: { keep: "only_me" },
  });
  expect(restricted.status).toBe(200);
  const dans = await join(page, browser, dan, "admin");
  await share(page, wishes, dans, "edit");
  const { id: link_id } = await link(page, wishes, "page");
  const recipes = await makePage(dans, "Recipes", { in: "space", space_id: await ownSpace(dans) });
  await link(dans, recipes, "page");

  await dans.goto("/w/family/settings/links");
  await expect(heading(dans, "Public links")).toBeVisible();
  const theirs = dans.getByRole("row", { name: /^Wishes/ });
  await expect(theirs).toBeVisible();
  await expectFits(dans);
  await expectAccessible(dans);
  // Its address is not theirs to have, as an admin without full access to the page, nor can they change it.
  const theirOwn = { ...(await path(dans, wishes)), link_id };
  const address = `POST ${P}/public-links/{link_id}/address/read` as const;
  expect((await call(dans, address, { path: theirOwn })).status).toBe(403);
  const change = `PATCH ${P}/public-links/{link_id}` as const;
  const changed = await call(dans, change, { path: theirOwn, body: { name: "Mine" } });
  expect(changed.status).toBe(403);

  const actions = "Actions for the public link without a name of “Wishes”";
  await theirs.getByRole("button", { name: actions }).click();
  await dans.getByRole("menuitem", { name: "End link…" }).click();
  await dans.getByRole("alertdialog").getByRole("button", { name: "End link" }).click();
  await expect(theirs).toHaveCount(0);
  await expect(dans.getByRole("row", { name: /^Recipes/ })).toBeVisible();
  await dans.context().close();
});

test("6. the address of a new link stays on the screen, unasked, while the address of the page follows its title", async ({
  page,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const letters = await makePage(page, "Letters", general);
  // By an address without the title: the app puts the title into it a moment after the page is
  // there, and by then the dialog with the address of the link is open.
  await page.goto(pageAddress(letters));
  await expect(heading(page, "Letters")).toBeVisible();
  await makeLink(page, await publicPart(page, "Letters"), "");
  const shown = shownAddress(page);
  await expect(shown).toBeVisible();
  await expect(page).toHaveURL(/\/p\/letters-[0-9a-f]{32}$/);

  // And once more when the page gets another title, from whomever.
  const renamed = await call(page, `PATCH ${P}`, {
    path: await path(page, letters),
    body: { title: "Letters to Lisbon" },
  });
  expect(renamed.status, JSON.stringify(renamed.body)).toBe(200);
  await expect(page).toHaveURL(/\/p\/letters-to-lisbon-[0-9a-f]{32}$/);

  // The app did both by itself. Nobody left, so the address is still there.
  await expect(shown.getByRole("alert")).toHaveCount(0);
  await expect(shown.getByRole("textbox", { name: "Address" })).toHaveValue(/\/shared\/[^/]+$/);
  await shown.getByRole("button", { name: "Done" }).click();
  await expect(shown).toBeHidden();
  const part = page
    .getByRole("dialog", { name: "Share “Letters to Lisbon”" })
    .getByRole("region", { name: "Public links" });
  await expect(part.getByRole("listitem")).toHaveCount(1);
});

test("7. somebody else with full access takes a link over, and it shows what was last decided about it", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const minutes = await makePage(page, "Minutes", general);
  const { id: link_id } = await link(page, minutes, "page_and_below", "Board");
  const evas = await join(page, browser, eva, "member");
  await share(page, minutes, evas, "full");
  await evas.goto(pageAddress(minutes));
  await expect(heading(evas, "Minutes")).toBeVisible();
  const part = await publicPart(evas, "Minutes");
  await expect(linkRow(part, "Board")).toContainText("Kept by Ana.");

  // Ana decides meanwhile that the pages below are not for everybody. Eva's row may say so or not yet.
  const on = await path(page, minutes);
  const narrowed = await call(page, `PATCH ${P}/public-links/{link_id}`, {
    path: { ...on, link_id },
    body: { shows: "page" },
  });
  expect(narrowed.status, JSON.stringify(narrowed.body)).toBe(200);
  const sent = evas.waitForRequest((request) => request.url().endsWith("/keeper"));
  await linkAction(evas, part, "the link “Board”", "Keep it yourself");
  // The click names the link and says nothing else about it, so it cannot widen it again.
  expect((await sent).postData()).toBeNull();
  await expect(linkRow(part, "Board")).toContainText("Kept by you.");
  const now = await call(page, `GET ${P}/public-links`, { path: on });
  expect(read(now.body, "items", "0", "settings", "shows")).toBe("page");
  expect(read(now.body, "items", "0", "kept_by", "display_name")).toBe("Eva");
  await evas.context().close();
});

test("8. the mark goes from a page that is open at the moment at which its link ends by itself", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const menu = await makePage(page, "Menu", general);
  const { id: link_id } = await link(page, menu, "page", "Guests");
  const visitors = await newPerson(browser);
  await signIn(visitors, eva);
  await visitors.goto(pageAddress(menu));
  await expect(badge(visitors)).toBeVisible();
  const stillHere = await withoutReload(visitors);

  const changed = await call(page, `PATCH ${P}/public-links/{link_id}`, {
    path: { ...(await path(page, menu)), link_id },
    body: { ends_at: new Date(Date.now() + 3_000).toISOString() },
  });
  expect(changed.status, JSON.stringify(changed.body)).toBe(200);
  // Nobody asks for the link, and nobody touches the page.
  await expect(badge(visitors)).toHaveCount(0, { timeout: 20_000 });
  await expect(row(visitors, "Menu")).toHaveAccessibleDescription("");
  await stillHere();
  await visitors.context().close();
});
