import { expect, test, type Page } from "@playwright/test";

import {
  at,
  call,
  claim,
  expectFits,
  fillAccount,
  newPerson,
  pathOf,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

const W = "/api/workspaces/{workspace_id}";

const row = (page: Page, name: string) =>
  page.getByRole("tree", { name: "Pages" }).getByRole("treeitem", { name, exact: true });
const title = (page: Page) => page.getByRole("textbox", { name: "Title", exact: true });
const heading = (page: Page, name: string) =>
  page.getByRole("main").getByRole("heading", { level: 1, name, exact: true });
const crumbs = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

async function menu(page: Page, item: string): Promise<void> {
  await page.getByRole("button", { name: "Page actions" }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

/** The address of the page with this id, without a title in it. */
const bare = (id: string) => `/w/family/p/${id.replaceAll("-", "")}`;

test("Ana names a new page where its title stands, gives it an icon, and a reload keeps both", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await page.getByRole("button", { name: "New page", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family\/p\/[0-9a-f]{32}$/);

  // A page without a title is there to be named: the field has the focus.
  await expect(title(page)).toBeFocused();
  await expect(page).toHaveTitle("Untitled · Zettel");
  await page.keyboard.type("Plan for 2027");
  // Sent without Enter, a moment after the last key: the sidebar and the window follow.
  await expect(row(page, "Plan for 2027")).toBeVisible();
  await expect(page).toHaveTitle("Plan for 2027 · Zettel");
  await expect(crumbs(page)).toContainText("Private");
  await expect(crumbs(page).locator('[aria-current="page"]')).toHaveText("Plan for 2027");
  // The address follows the title once it has rested, and stays the same page.
  await expect(page).toHaveURL(/\/p\/plan-for-2027-[0-9a-f]{32}$/);
  await expect(title(page)).toBeFocused();

  await page.getByRole("button", { name: "Add icon" }).click();
  const picker = page.getByRole("dialog", { name: "Choose an icon" });
  await picker.getByRole("searchbox", { name: "Search emoji" }).fill("avocado");
  // The keyboard alone: the first emoji that is found is marked, and Enter takes it.
  await expect(picker.getByRole("gridcell").first()).toHaveAccessibleName("Avocado");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Change icon, 🥑" })).toBeVisible();
  await expect(picker).toBeHidden();

  await page.reload();
  await expect(title(page)).toHaveValue("Plan for 2027");
  await expect(page.getByRole("button", { name: "Change icon, 🥑" })).toBeVisible();
  await expectAccessible(page);
});

test("a page inside another is reached and left through the breadcrumbs, and listed on its parent", async ({
  page,
}) => {
  await signIn(page, ana);
  await row(page, "Plan for 2027").getByRole("link").click();
  await expect(title(page)).toHaveValue("Plan for 2027");
  await page.getByRole("button", { name: "New page inside" }).click();
  await expect(title(page)).toBeFocused();
  await expect(title(page)).toHaveValue("");
  await page.keyboard.type("Budget");
  await page.keyboard.press("Enter");
  await expect(row(page, "Budget")).toBeVisible();

  await crumbs(page).getByRole("link", { name: "Plan for 2027" }).click();
  await expect(heading(page, "Plan for 2027")).toBeFocused();
  await expect(page.getByRole("main").getByRole("link", { name: "Budget" })).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Budget" }).click();
  await expect(title(page)).toHaveValue("Budget");
  await expect(page).toHaveTitle("Budget · Zettel");
});

test("a title is saved when the window goes right after the last key: closed, reloaded, left with Back", async ({
  page,
}) => {
  await signIn(page, ana);
  const workspace_id = await workspaceId(page, "family");
  const spaces = await call(page, `GET ${W}/spaces`, { path: { workspace_id } });
  const all: unknown[] = Array.isArray(spaces.body) ? spaces.body : [];
  const mine = all.find((space) => read(at(space, "kind"), "kind") === "private");
  const made = await call(page, `POST ${W}/pages`, {
    path: { workspace_id },
    body: {
      parent: { in: "space", space_id: read(mine, "id") },
      order: { to: "last" },
      title: "Scratch",
      icon: null,
    },
  });
  const page_id = read(made.body, "node", "id");
  /** The title as the server has it, asked without a screen. */
  const saved = async () => {
    const answer = await call(page, `GET ${W}/pages/{page_id}`, {
      path: { workspace_id, page_id },
    });
    return read(answer.body, "node", "title");
  };
  /** Types at the end of the title, and is done with the last key: nothing waits for the save. */
  const typeOn = async (tab: Page, text: string) => {
    await expect(title(tab)).toHaveValue(/^Scratch/);
    await title(tab).press("Control+End");
    await tab.keyboard.type(text);
  };

  // The tab is closed.
  const tab = await page.context().newPage();
  await tab.goto(bare(page_id));
  await typeOn(tab, " one");
  await tab.close();
  await expect.poll(saved).toBe("Scratch one");

  // The page is reloaded.
  await page.goto(bare(page_id));
  await typeOn(page, " two");
  await page.reload();
  await expect(title(page)).toHaveValue("Scratch one two");
  await expect.poll(saved).toBe("Scratch one two");

  // Back leads out of the app.
  await page.goto("about:blank");
  await page.goto(bare(page_id));
  await typeOn(page, " three");
  await page.goBack();
  await expect(page).toHaveURL("about:blank");
  await expect.poll(saved).toBe("Scratch one two three");

  // What is typed while an earlier title is on its way goes out with the window too.
  await page.goto(bare(page_id));
  await typeOn(page, " four");
  await title(page).press("Enter");
  await page.keyboard.type(" five");
  await page.goto("about:blank");
  await expect.poll(saved).toBe("Scratch one two three four five");
});

test("the menu of a page keeps it as a favourite, copies it, and moves it to the trash and back", async ({
  page,
}) => {
  await signIn(page, ana);
  await row(page, "Plan for 2027").getByRole("link").click();
  await expect(title(page)).toHaveValue("Plan for 2027");

  await menu(page, "Add to favourites");
  await expect(page.getByText("Added to your favourites")).toBeVisible();
  await page.getByRole("button", { name: "Page actions" }).click();
  await expect(page.getByRole("menuitem", { name: "Remove from favourites" })).toBeVisible();
  await page.keyboard.press("Escape");

  // A copy with the page inside it: it opens, next to the original.
  await menu(page, "Duplicate");
  await page.getByRole("menuitem", { name: "With the pages inside" }).click();
  await expect(title(page)).toHaveValue("Plan for 2027 (copy)");
  await expect(page.getByRole("main").getByRole("link", { name: "Budget" })).toBeVisible();

  // The copy goes to the trash. The page stays on the screen, and says where it is now.
  await menu(page, "Move to trash");
  const banner = page.getByRole("note", { name: "This page is in the trash" });
  await expect(banner).toContainText("by Ana");
  await expect(title(page)).toHaveCount(0);
  await expect(heading(page, "Plan for 2027 (copy)")).toBeVisible();
  await expect(row(page, "Plan for 2027 (copy)")).toHaveCount(0);
  await expectAccessible(page);

  await banner.getByRole("button", { name: "Restore" }).click();
  await expect(title(page)).toHaveValue("Plan for 2027 (copy)");
  await expect(banner).toHaveCount(0);
  await expect(row(page, "Plan for 2027 (copy)")).toBeVisible();

  // Deleted for good from the trash, there is nothing left to show.
  await menu(page, "Move to trash");
  await banner.getByRole("button", { name: "Delete for good…" }).click();
  await page
    .getByRole("alertdialog")
    .getByRole("button", { name: "Delete for good", exact: true })
    .click();
  await expect(heading(page, "Trash")).toBeVisible();
  await expect(page.getByRole("main")).not.toContainText("Plan for 2027 (copy)");
});

test("somebody else's title arrives while the page is open, and a page that is taken away closes", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const workspace_id = await workspaceId(page, "family");
  const invite = await call(page, `POST ${W}/invites`, {
    path: { workspace_id },
    body: { role: "member", label: "Bob", lifetime: "week" },
  });
  const bobs = await newPerson(browser);
  await bobs.goto(pathOf(read(invite.body, "link", "url")));
  await fillAccount(bobs, bob);
  await bobs.getByRole("button", { name: "Create account and join" }).click();
  await expect(bobs).toHaveURL(/\/w\/family$/);

  // A page in the team space, which both can change.
  const spaces = await call(page, `GET ${W}/spaces`, { path: { workspace_id } });
  const all: unknown[] = Array.isArray(spaces.body) ? spaces.body : [];
  const team = all.find((space) => read(space, "name") === "General");
  const made = await call(page, `POST ${W}/pages`, {
    path: { workspace_id },
    body: {
      parent: { in: "space", space_id: read(team, "id") },
      order: { to: "last" },
      title: "Holiday plans",
      icon: null,
    },
  });
  expect(made.status).toBe(201);
  const page_id = read(made.body, "node", "id");

  await bobs.goto(bare(page_id));
  await expect(title(bobs)).toHaveValue("Holiday plans");
  // Ana renames it. Bob has typed nothing, so his field, his window and his breadcrumbs follow.
  await page.goto(bare(page_id));
  await title(page).fill("Holiday plans 2027");
  await expect(title(bobs)).toHaveValue("Holiday plans 2027");
  await expect(bobs).toHaveTitle("Holiday plans 2027 · Zettel");
  await expect(crumbs(bobs)).toContainText("Holiday plans 2027");
  await expect(bobs).toHaveURL(/\/p\/holiday-plans-2027-[0-9a-f]{32}$/);

  // Ana deletes it for good while Bob is in the title. His page closes, and nothing of it stays
  // with him.
  await title(bobs).focus();
  const trash = await call(page, `POST ${W}/pages/{page_id}/trash`, {
    path: { workspace_id, page_id },
  });
  expect(trash.status).toBe(204);
  await expect(bobs.getByRole("note", { name: "This page is in the trash" })).toBeVisible();
  // The field he was in is gone: the focus is on the page, not nowhere.
  await expect(heading(bobs, "Holiday plans 2027")).toBeFocused();
  const purge = await call(page, `DELETE ${W}/pages/{page_id}`, {
    path: { workspace_id, page_id },
  });
  expect(purge.status).toBe(204);
  await expect(heading(bobs, "Not found")).toBeVisible();
  await expect(heading(bobs, "Not found")).toBeFocused();
  await expect(bobs).toHaveTitle("Not found · Zettel");
  await expect(bobs).toHaveURL(new RegExp(`${bare(page_id)}$`));
  await expect(bobs.locator("body")).not.toContainText("Holiday");
});

test("a title that somebody else changed unseen is not replaced: the server refuses, and the person chooses", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const workspace_id = await workspaceId(page, "family");
  const spaces = await call(page, `GET ${W}/spaces`, { path: { workspace_id } });
  const all: unknown[] = Array.isArray(spaces.body) ? spaces.body : [];
  const team = all.find((space) => read(space, "name") === "General");
  const made = await call(page, `POST ${W}/pages`, {
    path: { workspace_id },
    body: {
      parent: { in: "space", space_id: read(team, "id") },
      order: { to: "last" },
      title: "Minutes",
      icon: null,
    },
  });
  const page_id = read(made.body, "node", "id");
  const rename = (to: string) =>
    call(page, `PATCH ${W}/pages/{page_id}`, {
      path: { workspace_id, page_id },
      body: { edit: "set_title", title: to },
    });

  // Bob's browser hears nothing of the workspace: its connection never comes about.
  const bobs = await newPerson(browser);
  await signIn(bobs, bob);
  await bobs.routeWebSocket(/\/events$/, () => undefined);
  await bobs.goto(bare(page_id));
  await expect(title(bobs)).toHaveValue("Minutes");

  // Ana renames the page. Bob types over the title he still sees.
  expect((await rename("Minutes of May")).status).toBe(200);
  await title(bobs).press("Control+End");
  await bobs.keyboard.type(" (draft)");
  await bobs.keyboard.press("Enter");
  const notice = bobs.getByRole("alert").filter({ hasText: "Somebody else gave this page" });
  await expect(notice).toContainText("“Minutes of May”");
  await expect(title(bobs)).toHaveValue("Minutes (draft)");
  const stands = await call(page, `GET ${W}/pages/{page_id}`, { path: { workspace_id, page_id } });
  expect(read(stands.body, "node", "title")).toBe("Minutes of May");
  await expectAccessible(bobs);

  // He lets hers stand, and goes on from it.
  await bobs.getByRole("button", { name: "Use theirs" }).click();
  await expect(title(bobs)).toHaveValue("Minutes of May");
  await expect(notice).toHaveCount(0);

  // The same again, and this time his is to replace hers: it does, because he has seen hers.
  expect((await rename("Minutes of June")).status).toBe(200);
  await title(bobs).press("Control+End");
  await bobs.keyboard.type(" (Bob)");
  await bobs.keyboard.press("Enter");
  await expect(notice).toContainText("“Minutes of June”");
  await bobs.getByRole("button", { name: "Use mine" }).click();
  await expect(notice).toHaveCount(0);
  await expect
    .poll(async () => {
      const now = await call(page, `GET ${W}/pages/{page_id}`, { path: { workspace_id, page_id } });
      return read(now.body, "node", "title");
    })
    .toBe("Minutes of May (Bob)");
});

for (const width of [320, 390, 768]) {
  test(`the page fits a screen ${width} wide, with everything in reach`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await signIn(page, ana);
    const workspace_id = await workspaceId(page, "family");
    const tree = await call(page, `GET ${W}/tree`, { path: { workspace_id } });
    const budget = pagesIn(tree.body).find((node) => read(node, "title") === "Budget");
    await page.goto(bare(read(budget, "id")));
    await expect(title(page)).toHaveValue("Budget");
    await expectFits(page);

    // What is above the page is behind one button where there is no room for it.
    if (width < 760) {
      await page.getByRole("button", { name: "Pages above this one" }).click();
      await expect(page.getByRole("menuitem", { name: "Plan for 2027" })).toBeVisible();
      await page.keyboard.press("Escape");
    } else {
      await expect(crumbs(page).getByRole("link", { name: "Plan for 2027" })).toBeVisible();
    }

    // Every control is large enough for a finger.
    for (const name of ["Page actions", "Share", "New page inside"]) {
      const box = await page.getByRole("button", { name, exact: true }).boundingBox();
      expect(box?.height, `${name} at ${width}`).toBeGreaterThanOrEqual(width < 760 ? 40 : 30);
    }

    // A dialog takes the width there is.
    await menu(page, "Move to…");
    const dialog = page.getByRole("dialog", { name: "Move “Budget” to" });
    await expect(dialog).toBeVisible();
    const box = await dialog.boundingBox();
    if (width < 760) expect(box?.width).toBeGreaterThanOrEqual(width - 16);
    await expectFits(page);
    await expectAccessible(page);
  });
}

/** The pages of a part of the tree. */
function pagesIn(body: unknown): unknown[] {
  const pages: unknown =
    typeof body === "object" && body !== null && "pages" in body ? body.pages : [];
  return Array.isArray(pages) ? pages : [];
}
