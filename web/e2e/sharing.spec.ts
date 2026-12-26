import { expect, test, type Page } from "@playwright/test";

import {
  at,
  call,
  claim,
  fillAccount,
  newPerson,
  pathOf,
  read,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

const W = "/api/workspaces/{workspace_id}";

/** The row of a page in the sidebar's tree. */
const row = (page: Page, name: string) =>
  page.getByRole("tree", { name: "Pages" }).getByRole("treeitem", { name, exact: true });

/** Opens the share dialog of a page from the menu of its row in the tree. */
async function shareFromTree(page: Page, name: string) {
  await row(page, name).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Share…" }).click();
  return page.getByRole("dialog", { name: `Share “${name}”` });
}

test("Ana shares a page with Bob and restricts it again, and Bob's open browser follows without a reload", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const workspace_id = await workspaceId(page, "family");

  // Bob joins Family in a browser of his own, and stays on its first screen.
  const invite = await call(page, `POST ${W}/invites`, {
    path: { workspace_id },
    body: { role: "member", label: "Bob", lifetime: "week" },
  });
  expect(invite.status).toBe(201);
  const bobs = await newPerson(browser);
  await bobs.goto(pathOf(read(invite.body, "link", "url")));
  await fillAccount(bobs, bob);
  await bobs.getByRole("button", { name: "Create account and join" }).click();
  await expect(bobs).toHaveURL(/\/w\/family$/);

  // A page in Ana's private space, which nobody else can open.
  const spaces = await call(page, `GET ${W}/spaces`, { path: { workspace_id } });
  const all: unknown[] = Array.isArray(spaces.body) ? spaces.body : [];
  const mine = all.find((space) => read(at(space, "kind"), "kind") === "private");
  const made = await call(page, `POST ${W}/pages`, {
    path: { workspace_id },
    body: {
      parent: { in: "space", space_id: read(mine, "id") },
      order: { to: "last" },
      title: "Budget",
      icon: null,
    },
  });
  expect(made.status).toBe(201);
  const page_id = read(made.body, "node", "id");
  const inBobsBrowser = row(bobs, "Budget");
  await expect(inBobsBrowser).toHaveCount(0);

  // Ana shares it with Bob, from the page itself. He is on the list only once the server has put
  // him there.
  await page.goto(`/w/family/p/budget-${page_id.replaceAll("-", "")}`);
  await page.getByRole("button", { name: "Share" }).click();
  const dialog = page.getByRole("dialog", { name: "Share “Budget”" });
  const list = dialog.getByRole("list", { name: "Who can open this page" });
  await expect(list).toContainText("Ana");
  await expect(list).not.toContainText("Bob");
  await expectAccessible(page);
  await dialog.getByRole("textbox", { name: "Add people or groups" }).fill("bob");
  await dialog.getByRole("button", { name: "Add Bob" }).click();
  await expect(dialog.getByRole("combobox", { name: "Access for Bob" })).toHaveText(/Can view/);
  await expect(list).toContainText("Added on this page");

  // Bob's browser shows the page without a reload, under what was shared with him, and he can
  // open it.
  await expect(inBobsBrowser).toBeVisible();
  await inBobsBrowser.getByRole("link").click();
  await expect(bobs).toHaveURL(new RegExp(`${page_id.replaceAll("-", "")}$`));
  const seen = await call(bobs, `GET ${W}/pages/{page_id}`, { path: { workspace_id, page_id } });
  expect(seen.status).toBe(200);

  await expect(
    bobs.getByRole("main").getByRole("heading", { level: 1, name: "Budget" }),
  ).toBeVisible();

  // He may see who it is shared with, from the menu of the page in the tree, and change nothing.
  const bobsDialog = await shareFromTree(bobs, "Budget");
  await expect(
    bobsDialog.getByText("Only people with full access can change who this page is shared with."),
  ).toBeVisible();
  await expect(bobsDialog.getByRole("switch")).toHaveCount(0);
  await bobs.keyboard.press("Escape");
  await expect(bobsDialog).toBeHidden();

  // Ana restricts the page to herself. The switch moves only when the server has done it.
  const restrict = dialog.getByRole("switch", { name: "Restrict this page" });
  await expect(restrict).not.toBeChecked();
  await restrict.click();
  await dialog.getByRole("radio", { name: "Only me" }).check();
  await expect(restrict).not.toBeChecked();
  await dialog.getByRole("button", { name: "Restrict page" }).click();
  await expect(restrict).toBeChecked();
  await expect(list).not.toContainText("Bob");
  await expectAccessible(page);

  // Bob loses the page where he is, without a reload: the open page turns into "Not found", it
  // leaves his tree, nothing in his window names it any more, and the server refuses him.
  await expect(
    bobs.getByRole("main").getByRole("heading", { level: 1, name: "Not found" }),
  ).toBeVisible();
  await expect(inBobsBrowser).toHaveCount(0);
  await expect(bobs).toHaveTitle("Not found · Zettel");
  await expect(bobs).toHaveURL(new RegExp(`/p/${page_id.replaceAll("-", "")}$`));
  await expect(bobs.locator("body")).not.toContainText("Budget");
  const gone = await call(bobs, `GET ${W}/pages/{page_id}`, { path: { workspace_id, page_id } });
  expect(gone.status).toBe(404);
});
