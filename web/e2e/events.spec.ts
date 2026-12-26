import { expect, test, type Page } from "@playwright/test";

import { at, call, claim, newPerson, read, signIn, workspaceId } from "./support/app.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const P = "/api/workspaces/{workspace_id}/pages";

const tree = (page: Page) => page.getByRole("tree", { name: "Pages" });
const row = (page: Page, name: string) => tree(page).getByRole("treeitem", { name, exact: true });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { family: "", general: "", plan: "", budget: "" };

type Place = { in: "space"; space_id: string } | { in: "page"; page_id: string };

/** Makes a page through the API, as the browser `page`, and answers with its id. */
async function make(page: Page, title: string, parent: Place): Promise<string> {
  const { status, body } = await call(page, `POST ${P}`, {
    path: { workspace_id: known.family },
    body: { parent, order: { to: "last" }, title, icon: null },
  });
  expect(status).toBe(201);
  return read(at(body, "node"), "id");
}

test("a second browser shows a new page without a reload", async ({ page, browser }) => {
  await claim(page, ana, "Family");
  known.family = await workspaceId(page, "family");
  const spaces = await call(page, "GET /api/workspaces/{workspace_id}/spaces", {
    path: { workspace_id: known.family },
  });
  const all: unknown[] = Array.isArray(spaces.body) ? spaces.body : [];
  known.general = read(
    all.find((space) => read(space, "name") === "General"),
    "id",
  );

  const second = await newPerson(browser);
  await signIn(second, ana);
  await expect(tree(second)).toBeVisible();
  await expect(row(second, "Plan")).toHaveCount(0);

  known.plan = await make(page, "Plan", { in: "space", space_id: known.general });
  known.budget = await make(page, "Budget", { in: "page", page_id: known.plan });
  // The page below it is there once its parent says that it can be opened, and nothing is asked
  // for again when it is.
  await expect(row(second, "Plan")).toHaveAttribute("aria-expanded", "false");
  await row(second, "Plan").focus();
  await second.keyboard.press("ArrowRight");
  await expect(row(second, "Budget")).toHaveAttribute("aria-level", "3");
  await second.context().close();
});

test("it shows a new title, a move and a move to the trash as they happen", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const second = await newPerson(browser);
  await signIn(second, ana);
  await expect(row(second, "Plan")).toBeVisible();
  const path = (page_id: string) => ({ workspace_id: known.family, page_id });

  const renamed = await call(page, `PATCH ${P}/{page_id}`, {
    path: path(known.plan),
    body: { edit: "set_title", title: "Plan for May" },
  });
  expect(renamed.status).toBe(200);
  await expect(row(second, "Plan for May")).toBeVisible();
  await expect(row(second, "Plan")).toHaveCount(0);

  const moved = await call(page, `POST ${P}/{page_id}/move`, {
    path: path(known.budget),
    body: {
      parent: { in: "space", space_id: known.general },
      order: { to: "first" },
      access_change: "ask",
    },
  });
  expect(moved.status).toBe(200);
  await expect(row(second, "Budget")).toHaveAttribute("aria-level", "2");
  await expect(row(second, "Budget")).toHaveAttribute("aria-posinset", "1");

  const trashed = await call(page, `POST ${P}/{page_id}/trash`, { path: path(known.plan) });
  expect(trashed.status).toBe(204);
  await expect(row(second, "Plan for May")).toHaveCount(0);
  await expect(row(second, "Budget")).toBeVisible();
  await second.context().close();
});

test("a change made in the tree of one browser shows in the other", async ({ page, browser }) => {
  await signIn(page, ana);
  const second = await newPerson(browser);
  await signIn(second, ana);
  await row(second, "Budget").focus();
  await second.keyboard.press("F2");
  await second.getByRole("textbox", { name: "Title of the page" }).fill("Costs");
  await second.keyboard.press("Enter");
  await expect(row(page, "Costs")).toBeVisible();
  await expect(row(page, "Budget")).toHaveCount(0);
  await second.context().close();
});

test("the tree is read again after the connection was lost, and shows what it missed", async ({
  page,
  context,
}) => {
  await signIn(page, ana);
  await expect(row(page, "Costs")).toBeVisible();
  await context.setOffline(true);
  // Made while this browser heard nothing, by a request that does not pass through it.
  const other = await context.browser()?.newContext();
  if (other === undefined) throw new Error("no second browser");
  const second = await other.newPage();
  await signIn(second, ana);
  await make(second, "Written meanwhile", { in: "space", space_id: known.general });
  await context.setOffline(false);
  await expect(row(page, "Written meanwhile")).toBeVisible({ timeout: 45_000 });
  await other.close();
});
