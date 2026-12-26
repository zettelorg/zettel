import { expect, test, type Page } from "@playwright/test";

import { at, call, claim, newPerson, read, signIn, workspaceId } from "./support/app.ts";
import { pageAddress, pageIdOf, titleField, tree } from "./support/pages.ts";
import { slowProxy, type SlowProxy } from "./support/slow-proxy.ts";

/**
 * When a connection that Chrome had kept breaks after the server has done a request and before its
 * answer, Chrome sends the request again by itself, and no script hears of it. One click made two pages
 * that way. These tests break such a connection between the browser and the real server.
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

/** The ids or names in a list of the server's. */
async function listed(page: Page, what: "tree" | "tokens"): Promise<string[]> {
  const path = { workspace_id: await workspaceId(page, "family") };
  if (what === "tokens") {
    const { body } = await call(page, `GET ${W}/tokens`, { path });
    return (Array.isArray(body) ? body : []).map((token) => read(token, "name"));
  }
  const { body } = await call(page, `GET ${W}/tree`, { path });
  const pages = at(body, "pages");
  return (Array.isArray(pages) ? pages : []).map((node) => read(node, "id"));
}

test("one click makes one page, also when the answer gets lost and Chrome asks again", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  await expect(tree(tab)).toBeVisible();
  const before = await listed(tab, "tree");

  line.cut("/pages");
  await tab.getByRole("button", { name: "New page", exact: true }).first().click();
  // As if nothing had happened: the new page is open, and ready to be named.
  await expect(titleField(tab)).toBeVisible();
  expect(line.times("/pages"), "Chrome did not send it again, so this shows nothing").toBe(2);
  const made = (await listed(tab, "tree")).filter((id) => !before.includes(id));
  expect(made).toEqual([pageIdOf(tab)]);
  await expect(tab).toHaveURL(new RegExp(`${pageAddress(pageIdOf(tab)).slice(-32)}$`));

  // The next click is another page.
  await tab.getByRole("button", { name: "New page", exact: true }).first().click();
  await expect.poll(async () => (await listed(tab, "tree")).length).toBe(before.length + 2);
  await tab.context().close();
});

test("a token whose secret got lost is taken back before there is another", async ({ browser }) => {
  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  await tab.goto("/w/family/settings/tokens");
  await tab.getByRole("button", { name: "New token" }).click();
  const form = tab.getByRole("dialog", { name: "New token" });
  await form.getByLabel("Name").fill("Backup");
  await form.getByRole("combobox", { name: "Where may it go?" }).click();
  await tab.getByRole("option", { name: "The whole workspace" }).click();

  line.cut("/tokens");
  await form.getByRole("button", { name: "Create token" }).click();
  await expect(form.getByText(/^The token was made, but it got lost on the way/)).toBeVisible();
  expect(line.times("/tokens")).toBe(2);
  expect(await listed(tab, "tokens")).toEqual(["Backup"]);

  await form.getByRole("button", { name: "Take it back and make another" }).click();
  await expect(tab.getByRole("dialog", { name: "Copy your new token" })).toBeVisible();
  // The one that nobody has seen is gone.
  expect(await listed(tab, "tokens")).toEqual(["Backup"]);
  await tab.context().close();
});

test("a password is changed, and the browser stays signed in, when the new session got lost", async ({
  browser,
}) => {
  const tab = await newPerson(browser, { baseURL: line.origin });
  await signIn(tab, ana);
  await tab.goto("/account/security");
  await tab.getByLabel("Current password").fill(ana.password);
  await tab.getByLabel("New password").fill("tidy otter marmalade");
  line.cut("/api/me/password");
  await tab.getByRole("button", { name: "Change password" }).click();
  await expect(tab.getByText(/^Password changed\./)).toBeVisible();
  expect(line.times("/api/me/password")).toBe(2);
  await tab.reload();
  await expect(tab.getByLabel("Current password")).toBeVisible();
  await tab.context().close();
});
