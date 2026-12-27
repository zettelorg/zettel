import { expect, test, type Page } from "@playwright/test";

import { expectSaved, text } from "./coedit-page.ts";
import {
  call,
  claim,
  expectWorkspaces,
  newPerson,
  signIn,
  whoAmI,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { join, row, titleField } from "./support/pages.ts";
import {
  known,
  NAME,
  signInAtProvider,
  startProvider,
  type Provider,
  type Who,
} from "./support/provider.ts";

/**
 * Somebody who signs in for the first time, on a server that gives everybody an account whom the
 * provider knows. No invite and no group brings them into a workspace.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

let provider: Provider | null = null;

/** Started by the first test. After a failure the tests go on in a new process. */
test.beforeAll(async () => {
  provider = await startProvider();
});
test.afterAll(async () => {
  await provider?.stop();
});

async function arrive(page: Page, who: Who): Promise<void> {
  await page.goto("/login");
  await page.getByRole("button", { name: `Continue with ${NAME}`, exact: true }).click();
  await signInAtProvider(page, who);
}

const newWorkspace = (page: Page) => page.getByRole("menuitem", { name: /^New workspace…/ });
const openSwitcher = (page: Page) =>
  page.getByRole("button", { name: /switch workspace$/ }).click();

test("Sam signs in for the first time, makes a workspace with one press, and writes in it", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const sams = await newPerson(browser);
  await arrive(sams, "sam");

  await expect(sams).toHaveURL(/\/no-workspace$/);
  await expect(
    sams.getByRole("heading", { level: 1, name: "You are in no workspace yet" }),
  ).toBeVisible();
  await expect(sams.getByLabel("Workspace name")).toHaveValue("Sam's workspace");
  await expectAccessibleAtEverySize(sams);
  // Somebody who was to be invited goes away again, and has left nothing behind.
  expect((await whoAmI(sams)).workspaces).toEqual([]);

  await sams.getByRole("button", { name: "Create workspace" }).click();
  await expect(sams).toHaveURL(/\/w\/sam-workspace$/);
  await expectWorkspaces(sams, ["Sam's workspace"]);

  await sams.getByRole("button", { name: "New page", exact: true }).click();
  await expect(titleField(sams)).toBeFocused();
  await sams.keyboard.type("Shopping");
  await expect(row(sams, "Shopping")).toBeVisible();
  await expect(text(sams)).toBeVisible({ timeout: 20_000 });
  await text(sams).click();
  await sams.keyboard.type("Bread and butter");
  await expectSaved(sams);
  await sams.reload();
  await expect(titleField(sams)).toHaveValue("Shopping");
  await expect(text(sams)).toHaveText("Bread and butter");

  // It is his alone. Ana, who runs the server, reads that it is there and does not get in.
  await expectWorkspaces(page, ["Family"]);
  await page.goto("/w/sam-workspace");
  await expect(page.getByRole("heading", { level: 1, name: "Not found" })).toBeVisible();
  await page.goto("/admin/audit");
  await expect(page.getByText("Sam created the workspace Sam's workspace.")).toBeVisible();
  await sams.context().close();
});

test("after his third workspace Sam reads why there is no fourth, and Ana can go on", async ({
  page,
  browser,
}) => {
  const sams = await newPerson(browser);
  await arrive(sams, "sam");
  await expect(sams).toHaveURL(/\/w\/sam-workspace$/);
  await openSwitcher(sams);
  await newWorkspace(sams).click();
  const dialog = sams.getByRole("dialog", { name: "New workspace" });
  await dialog.getByLabel("Name").fill("Garden");
  await dialog.getByRole("button", { name: "Create workspace" }).click();
  await expect(sams).toHaveURL(/\/w\/garden$/);
  const third = { name: "Kitchen", slug: "kitchen" };
  expect((await call(sams, "POST /api/workspaces", { body: third })).status).toBe(201);
  const fourth = { name: "Cellar", slug: "cellar" };
  expect((await call(sams, "POST /api/workspaces", { body: fourth })).status).toBe(409);

  await sams.reload();
  await openSwitcher(sams);
  await expect(newWorkspace(sams)).toBeDisabled();
  await expect(newWorkspace(sams)).toContainText(
    "You have made 3, as many as one person can have.",
  );
  await expectAccessible(sams, "[role=menu]");
  await sams.context().close();

  // Her account is an admin of the server.
  await page.goto("/login");
  await page.getByLabel("Email address").fill(ana.email);
  await page.getByLabel("Password", { exact: true }).fill(ana.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  for (const slug of ["one", "two", "three", "four"]) {
    const made = await call(page, "POST /api/workspaces", { body: { name: slug, slug } });
    expect(made.status).toBe(201);
  }
});

test("Cy is given the name of the provider, and may choose another one", async ({ browser }) => {
  const cys = await newPerson(browser);
  await arrive(cys, "cy");
  await expect(cys.getByLabel("Workspace name")).toHaveValue(`${known.cy.name}'s workspace`);
  // The address that this name suggests is Sam's.
  await cys.getByLabel("Workspace name").fill("Sam's workspace");
  await cys.getByRole("button", { name: "Create workspace" }).click();
  await expect(cys).toHaveURL(/\/w\/sam-workspace-[0-9a-f]{6}$/);
  await cys.context().close();
});

test("a guest makes no workspace, and reads why after leaving", async ({ page, browser }) => {
  await signIn(page, ana);
  const gus = { name: "Gus", email: "gus@example.org", password: "only here for the menu" };
  const guests = await join(page, browser, gus, "guest");
  await expect(guests).toHaveURL(/\/w\/family$/);
  await openSwitcher(guests);
  await expect(guests.getByRole("menuitem", { name: "Family" })).toBeVisible();
  await expect(newWorkspace(guests)).toHaveCount(0);
  const refused = await call(guests, "POST /api/workspaces", {
    body: { name: "Own", slug: "own" },
  });
  expect(refused.status).toBe(403);

  const { id } = await whoAmI(guests);
  const path = { workspace_id: await workspaceId(guests, "family"), user_id: id };
  const left = await call(guests, "DELETE /api/workspaces/{workspace_id}/members/{user_id}", {
    path,
  });
  expect(left.status).toBe(204);
  await guests.goto("/");
  await expect(guests).toHaveURL(/\/no-workspace$/);
  await expect(
    guests.getByText(/only ever invited as a guest cannot make a workspace/),
  ).toBeVisible();
  await expect(guests.getByRole("button", { name: "Create workspace" })).toHaveCount(0);
  await expectAccessibleAtEverySize(guests);
  await guests.context().close();
});
