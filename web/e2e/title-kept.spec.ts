import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, signIn, workspaceId } from "./support/app.ts";
import { makePage, ownSpace, pageAddress, row, titleField } from "./support/pages.ts";
import { slowProxy, type SlowProxy } from "./support/slow-proxy.ts";

/**
 * A title that is typed while the server takes no change: it is in its field after a reload, and
 * reaches the server without being typed again, but never over the title of somebody else.
 *
 * The title is sent once more in the moment the tab is loaded anew. A route of Playwright's does not see
 * that request, so the server is taken away on the line and not in the browser.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const W = "/api/workspaces/{workspace_id}";

let line: SlowProxy;

test.beforeAll(async () => {
  line = await slowProxy();
});

test.afterAll(async () => {
  await line.close();
});

/** Opens a new page called "Plan", types a title that does not arrive, and loads the tab anew. */
async function typeAndReload(page: Page): Promise<string> {
  const id = await makePage(page, "Plan", { in: "space", space_id: await ownSpace(page) });
  await page.goto(pageAddress(id));
  await expect(titleField(page)).toHaveValue("Plan");
  line.lose(`/pages/${id}`);
  await titleField(page).fill("Plan for the summer");
  await titleField(page).press("Enter");
  await expect(page.getByText(/We don't know if this title was saved/)).toBeVisible();
  await page.reload();
  // The server is still away: the title is in its field, and nothing calls it saved.
  await expect(titleField(page)).toHaveValue("Plan for the summer");
  await expect(page.getByText(/We don't know if this title was saved/)).toBeVisible();
  return id;
}

test("a title survives a reload while the server is away, and is saved afterwards", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  await typeAndReload(tab);
  // Nobody else has heard of it.
  await expect(row(page, "Plan")).toBeVisible();
  line.find();
  await tab.reload();
  await expect(row(page, "Plan for the summer")).toBeVisible();
  await expect(row(tab, "Plan for the summer")).toBeVisible();
  await expect(titleField(tab)).toHaveValue("Plan for the summer");
  await expect(tab.getByText(/this title was/)).toBeHidden();
  await tab.context().close();
});

test("a title that was kept does not replace the one that the page got meanwhile", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  const id = await typeAndReload(tab);
  // From another browser, whose line is whole.
  const { status } = await call(page, `PATCH ${W}/pages/{page_id}`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id: id },
    body: { title: "Agenda" },
  });
  expect(status).toBe(200);
  line.find();
  await tab.reload();
  await expect(tab.getByText(/Somebody else gave this page/)).toBeVisible();
  await expect(titleField(tab)).toHaveValue("Plan for the summer");
  await expect(row(tab, "Agenda")).toBeVisible();
  await tab.getByRole("button", { name: "Use theirs" }).click();
  await expect(titleField(tab)).toHaveValue("Agenda");
  await tab.context().close();
});
