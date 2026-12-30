import { expect, test, type Page } from "@playwright/test";

import { call, claim, signIn, workspaceId } from "./support/app.ts";
import { makePage, ownSpace, pageAddress, row, titleField } from "./support/pages.ts";

/**
 * A title that is typed while the server takes no change: it is in its field after a reload, and
 * reaches the server without being typed again, but never over the title of somebody else.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const W = "/api/workspaces/{workspace_id}";

/** Nothing that changes a page gets through to the server, as when its database is away. */
const EDITS = /\/api\/workspaces\/[^/]+\/pages\/[^/]+$/;

async function goAway(page: Page): Promise<void> {
  await page.route(EDITS, (route) =>
    route.request().method() === "PATCH" ? route.abort() : route.fallback(),
  );
}

/** Opens a new page called "Plan", types a title that does not arrive, and loads the tab anew. */
async function typeAndReload(page: Page): Promise<string> {
  const id = await makePage(page, "Plan", { in: "space", space_id: await ownSpace(page) });
  await page.goto(pageAddress(id));
  await expect(titleField(page)).toHaveValue("Plan");
  await goAway(page);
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
}) => {
  await claim(page, ana, "Family");
  await typeAndReload(page);
  await page.unroute(EDITS);
  await page.reload();
  await expect(row(page, "Plan for the summer")).toBeVisible();
  await expect(titleField(page)).toHaveValue("Plan for the summer");
  await expect(page.getByText(/this title was/)).toBeHidden();
});

test("a title that was kept does not replace the one that the page got meanwhile", async ({
  page,
}) => {
  await signIn(page, ana);
  const id = await typeAndReload(page);
  // Through the API, past the browser that has the other title.
  const { status } = await call(page, `PATCH ${W}/pages/{page_id}`, {
    path: { workspace_id: await workspaceId(page, "family"), page_id: id },
    body: { edit: "set_title", title: "Agenda" },
  });
  expect(status).toBe(200);
  await page.unroute(EDITS);
  await page.reload();
  await expect(page.getByText(/Somebody else gave this page/)).toBeVisible();
  await expect(titleField(page)).toHaveValue("Plan for the summer");
  await expect(row(page, "Agenda")).toBeVisible();
  await page.getByRole("button", { name: "Use theirs" }).click();
  await expect(titleField(page)).toHaveValue("Agenda");
});
