import { expect, test } from "@playwright/test";

import {
  call,
  expectFits,
  fillAccount,
  fillSignIn,
  newPerson,
  pathOf,
  read,
  setupLink,
  signIn,
  whoAmI,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const newPassword = "a much better passphrase";

test("Ana sets the server up, signs out, and signs in again", async ({ page }) => {
  await page.goto(setupLink());
  await expect(page.getByRole("heading", { level: 1, name: "Set up Zettel" })).toBeVisible();
  // The token is read and then leaves the address.
  await expect(page).toHaveURL(/\/setup$/);
  await expectAccessible(page);

  await fillAccount(page, ana);
  await page.getByLabel("Workspace name").fill("Family");
  await expect(page.getByText("/w/family")).toBeVisible();
  await page.getByRole("button", { name: "Set up Zettel" }).click();

  await expect(page).toHaveURL(/\/w\/family$/);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1, name: "Family" })).toBeVisible();
  await expectAccessible(page);

  await page.getByRole("button", { name: "Account: Ana" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login\?signed_out/);
  await expect(page.getByText("You are signed out of Zettel.")).toBeVisible();
  await expectAccessible(page);

  // A page of the app now leads to the sign-in page, and back afterwards.
  await page.goto("/w/family/settings/members");
  await expect(page.getByRole("heading", { level: 1, name: "Sign in" })).toBeVisible();

  await fillSignIn(page, { ...ana, password: "not her password" });
  await expect(page.getByRole("alert")).toContainText("do not match");
  await expect(page.getByLabel("Email address")).toHaveValue(ana.email);
  await expectAccessible(page);

  await fillSignIn(page, ana);
  await expect(page).toHaveURL(/\/w\/family\/settings\/members$/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Members" }),
  ).toBeVisible();
});

test("the setup link stops working once the server is set up", async ({ page }) => {
  await page.goto(setupLink());
  await expect(
    page.getByRole("heading", { level: 1, name: "Zettel is already set up" }),
  ).toBeVisible();
  await expect(page.getByText(/no longer valid/)).toBeVisible();
  await expect(page.getByRole("link", { name: "Sign in" })).toBeVisible();
  await expectAccessible(page);
});

test("a reset link sets a new password once, and ends the sessions that were open", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Family" }),
  ).toBeVisible();
  const { id } = await whoAmI(page);
  const made = await call(page, "POST /api/admin/users/{user_id}/reset-link", {
    path: { user_id: id },
  });
  expect(made.status).toBe(201);
  const link = pathOf(read(made.body, "url"));

  // She has a dialog open, with a name typed into it, when her session ends under her.
  await page.getByRole("button", { name: /switch workspace$/ }).click();
  await page.getByRole("menuitem", { name: "New workspace…" }).click();
  const dialog = page.getByRole("dialog", { name: "New workspace" });
  await dialog.getByLabel("Name").fill("Garden");

  const elsewhere = await newPerson(browser);
  await elsewhere.goto(link);
  await expect(
    elsewhere.getByRole("heading", { level: 1, name: "Choose a new password" }),
  ).toBeVisible();
  await expect(elsewhere).toHaveURL(/\/reset$/);
  await expectAccessible(elsewhere);

  await elsewhere.getByLabel("New password").fill("short");
  await elsewhere.getByRole("button", { name: "Change password" }).click();
  await expect(elsewhere.getByText("This one has 5.")).toBeVisible();

  await elsewhere.getByLabel("New password").fill(newPassword);
  await elsewhere.getByRole("button", { name: "Change password" }).click();
  await expect(
    elsewhere.getByRole("heading", { level: 1, name: "Your password is changed" }),
  ).toBeVisible();
  await expect(elsewhere.getByText(/API tokens were deleted too/)).toBeVisible();
  await expectAccessible(elsewhere);

  // Used up: the same link leads to the form, and the server refuses what it sends.
  const again = await newPerson(browser);
  await again.goto(link);
  await again.getByLabel("New password").fill("yet another passphrase");
  await again.getByRole("button", { name: "Change password" }).click();
  await expect(
    again.getByRole("heading", { level: 1, name: "This reset link no longer works" }),
  ).toBeVisible();
  await expectAccessible(again);

  // Ana's page is still open, on a session that the reset has ended. The workspace's socket tells
  // it so at once: it asks her to sign in above the dialog, without her doing anything, and the
  // dialog keeps what she typed.
  const prompt = page.getByRole("dialog", { name: "Sign in again" });
  await expect(prompt).toBeVisible();
  await expect(prompt.getByLabel("Email address")).toHaveValue(ana.email);
  await expectAccessible(page);

  await prompt.getByLabel("Password", { exact: true }).fill(ana.password);
  await prompt.getByRole("button", { name: "Sign in" }).click();
  await expect(prompt.getByRole("alert")).toContainText("do not match");

  await prompt.getByLabel("Password", { exact: true }).fill(newPassword);
  await prompt.getByRole("button", { name: "Sign in" }).click();
  await expect(prompt).toBeHidden();
  // The dialog is as she left it, and nothing was sent by itself: the workspace is made when she asks.
  await expect(dialog.getByLabel("Name")).toHaveValue("Garden");
  await expect(page).toHaveURL(/\/w\/family$/);
  await dialog.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).toHaveURL(/\/w\/garden$/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Garden" }),
  ).toBeVisible();
});

test("names that are one long word fit a narrow screen", async ({ page, browser }) => {
  const long = "W".repeat(60);
  const longPerson = { name: "N".repeat(60), email: "n@example.org", password: newPassword };
  const invite = async (workspace: string) => {
    const made = await call(page, "POST /api/workspaces/{workspace_id}/invites", {
      path: { workspace_id: workspace },
      body: { role: "member", label: "", lifetime: "day" },
    });
    expect(made.status).toBe(201);
    return pathOf(read(made.body, "link", "url"));
  };

  await page.setViewportSize({ width: 390, height: 800 });
  await signIn(page, { ...ana, password: newPassword });
  const made = await call(page, "POST /api/workspaces", { body: { name: long, slug: "wide" } });
  expect(made.status).toBe(201);
  const toWide = await invite(read(made.body, "id"));
  const toFamily = await invite(await workspaceId(page, "family"));

  await page.goto("/w/wide");
  await expect(page.getByRole("main").getByRole("heading", { level: 1, name: long })).toBeVisible();
  // What somebody new is told names the workspace too, here and in the sidebar.
  await expect(page.getByRole("region", { name: "Where pages go" })).toBeVisible();
  await expectFits(page);
  await page.getByRole("button", { name: "Open sidebar" }).click();
  await page.getByRole("button", { name: "About spaces" }).click();
  const about = page.getByRole("dialog", { name: "About spaces" });
  await expect(about).toContainText(long);
  await expectFits(page);
  await about.getByRole("button", { name: "New space…" }).click();
  await expect(page.getByRole("dialog", { name: "New space" })).toContainText(long);
  await expectFits(page);

  // To a member: the page that names the workspace twice, once on its button.
  await page.goto(toWide);
  await expect(page.getByRole("link", { name: `Open ${long}` })).toBeVisible();
  await expectFits(page);

  // To a stranger: the heading, and the form under it.
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  const stranger = await context.newPage();
  await stranger.goto(toWide);
  await expect(stranger.getByRole("heading", { level: 1, name: `Join ${long}` })).toBeVisible();
  await expect(stranger.getByRole("button", { name: "Create account and join" })).toBeVisible();
  await expectFits(stranger);

  // To somebody who is signed in, with a name as long: on the button, and in the lines around it.
  await stranger.goto(toFamily);
  await fillAccount(stranger, longPerson);
  await stranger.getByRole("button", { name: "Create account and join" }).click();
  await expect(stranger).toHaveURL(/\/w\/family$/);
  await stranger.goto(toWide);
  await expect(stranger.getByRole("button", { name: `Join as ${longPerson.name}` })).toBeVisible();
  await expect(stranger.getByText(`Not ${longPerson.name}?`, { exact: false })).toBeVisible();
  await expect(stranger.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expectFits(stranger);
});
