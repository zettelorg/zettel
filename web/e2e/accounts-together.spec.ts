import { expect, test, type Page } from "@playwright/test";

import type { GroupInput } from "../src/api/types.ts";
import {
  at,
  call,
  entriesOf,
  expectWorkspaces,
  fetchAs,
  fillAccount,
  fillSignIn,
  itemsIn,
  keep,
  listen,
  newPerson,
  ORIGIN,
  pathOf,
  type Plain,
  read,
  setupLink,
  signIn,
  whoAmI,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const bobsNewPassword = "a much better passphrase";
const bobsLastPassword = "the third and last passphrase";

/**
 * The second workspace, which Bob is never in. Its name and address are words that nothing else on
 * the server contains, so that finding either in what Bob was sent is a leak and nothing else.
 */
const other = { name: "Quartz Ledger", slug: "quartz-ledger" };

const W = "/api/workspaces/{workspace_id}";
const notFound = /does not exist, or you may not see it/;

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { family: "", other: "", bob: "", invite: "" };

/** Every answer the server gave Bob, in any of his browsers and to his token, from his first page on. */
const bobHeard: string[] = [];

function expectNothingOfTheOther(): void {
  const all = bobHeard.join("\n");
  expect(all).toContain("Family");
  expect(all).not.toContain(other.name);
  expect(all).not.toContain(other.slug);
}

/**
 * The page asks to sign in. It does so in a dialog above what it kept of the workspace, if it was open long
 * enough to keep something, and on the login page otherwise. The form is the same.
 */
async function expectSignedOut(page: Page): Promise<void> {
  await expect(page.getByRole("heading", { name: /^Sign in( again)?$/ })).toBeVisible();
}

async function expectNotFound(page: Page, path: string): Promise<string> {
  await page.goto(path);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1, name: "Not found" })).toBeVisible();
  await expect(main.getByText(notFound)).toBeVisible();
  return main.innerText();
}

test("1. Ana claims the server with the workspace Family, and the link is then used up", async ({
  page,
  browser,
}) => {
  await page.goto(setupLink());
  await fillAccount(page, ana);
  await page.getByLabel("Workspace name").fill("Family");
  await page.getByRole("button", { name: "Set up Zettel" }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Family" }),
  ).toBeVisible();
  await expectAccessible(page);

  const stranger = await newPerson(browser);
  await stranger.goto(setupLink());
  await expect(stranger.getByText(/no longer valid/)).toBeVisible();
});

test("2. Ana makes a second workspace, and an invite for Bob whose link is shown once", async ({
  page,
}) => {
  await signIn(page, ana);
  await page.getByRole("button", { name: /switch workspace$/ }).click();
  await page.getByRole("menuitem", { name: "New workspace…" }).click();
  const dialog = page.getByRole("dialog", { name: "New workspace" });
  await dialog.getByLabel("Name").fill(other.name);
  await expect(dialog.getByLabel("Address")).toHaveValue(other.slug);
  await expectAccessible(page);
  await dialog.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).toHaveURL(new RegExp(`/w/${other.slug}$`));
  await expectWorkspaces(page, ["Family", other.name]);

  known.family = await workspaceId(page, "family");
  known.other = await workspaceId(page, other.slug);
  const made = await call(page, `POST ${W}/invites`, {
    path: { workspace_id: known.family },
    body: { role: "member", label: "Bob", lifetime: "week" },
  });
  expect(made.status).toBe(201);
  known.invite = pathOf(read(made.body, "link", "url"));
  const token = known.invite.split("#").at(-1) ?? "";
  expect(token).toMatch(/^[0-9a-f]{64}$/);

  // Shown once: the list of invites does not have it.
  const listed = await call(page, `GET ${W}/invites`, { path: { workspace_id: known.family } });
  expect(listed.status).toBe(200);
  expect(JSON.stringify(listed.body)).toContain("Bob");
  expect(JSON.stringify(listed.body)).not.toContain(token);
});

test("3 to 5. Bob joins Family by the invite, and learns nothing of the other workspace", async ({
  page,
}) => {
  listen(page, bobHeard);
  await page.goto(known.invite);
  await expect(page.getByRole("heading", { level: 1, name: "Join Family" })).toBeVisible();
  await expect(page.getByText(/Ana invited you as a member/)).toBeVisible();
  await expect(page).toHaveURL(/\/invite$/);
  await expectAccessible(page);

  await fillAccount(page, bob);
  await page.getByRole("button", { name: "Create account and join" }).click();
  await expect(page).toHaveURL(/\/w\/family$/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Family" }),
  ).toBeVisible();
  await expectWorkspaces(page, ["Family"]);
  known.bob = (await whoAmI(page)).id;

  // Both are members now. The list is the server's; the screen that shows it has tests of its own.
  const members = await call(page, `GET ${W}/members`, { path: { workspace_id: known.family } });
  expect(members.status).toBe(200);
  const names = itemsIn(members.body).map((one) => read(one, "display_name"));
  expect(names).toEqual(["Ana", "Bob"]);
  await page.goto("/w/family/settings/members");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Members" }),
  ).toBeVisible();

  // A workspace he is not in looks exactly like one that does not exist.
  const missing = await expectNotFound(page, "/w/nonexistent");
  expect(await expectNotFound(page, `/w/${other.slug}`)).toBe(missing);
  expect(await expectNotFound(page, `/w/${other.slug}/settings/members`)).toBe(missing);
  await expectAccessible(page);

  // Every read below the other workspace's id that the API documents.
  const document: unknown = await (await page.request.get("/api/openapi.json")).json();
  const reads = entriesOf(at(document, "paths"))
    .filter(([path, operations]) => path.startsWith(W) && at(operations, "get") !== undefined)
    .map(([path]) => path);
  expect(reads.length).toBeGreaterThan(5);
  const someId = "01900000-0000-7000-8000-000000000001";
  for (const path of reads) {
    const address = path.replace("{workspace_id}", known.other).replace(/\{\w+\}/g, someId);
    const answer = await fetchAs(page, address);
    expect(answer.status(), `GET ${path}`).toBe(404);
  }
  expectNothingOfTheOther();
});

test("6. Bob becomes an admin and then an owner, and only then can Ana leave", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const anaAccount = await whoAmI(page);
  const family = { workspace_id: known.family };
  const bobs = await newPerson(browser);
  listen(bobs, bobHeard);
  await signIn(bobs, bob);
  await expect(bobs.getByRole("link", { name: /^Your account/ })).toBeVisible();
  await expect(bobs.getByRole("link", { name: /^Invite people/ })).toBeHidden();
  const refused = await call(bobs, `POST ${W}/invites`, {
    path: family,
    body: { role: "guest", label: "", lifetime: "day" },
  });
  expect(refused.status).toBe(403);

  const promoted = await call(page, `PATCH ${W}/members/{user_id}`, {
    path: { ...family, user_id: known.bob },
    body: { role: "admin" },
  });
  expect(promoted.status).toBe(200);
  await bobs.reload();
  await expect(bobs.getByRole("link", { name: /^Invite people/ })).toBeVisible();
  const allowed = await call(bobs, `POST ${W}/invites`, {
    path: family,
    body: { role: "guest", label: "", lifetime: "day" },
  });
  expect(allowed.status).toBe(201);

  const mine = { ...family, user_id: anaAccount.id };
  const last = await call(page, `DELETE ${W}/members/{user_id}`, { path: mine });
  expect(last.status).toBe(409);
  expect(read(last.body, "code")).toBe("last_owner");

  const shared = await call(page, `PATCH ${W}/members/{user_id}`, {
    path: { ...family, user_id: known.bob },
    body: { role: "owner" },
  });
  expect(shared.status).toBe(200);
  expect((await call(page, `DELETE ${W}/members/{user_id}`, { path: mine })).status).toBe(204);

  // Family is gone from Ana's browser: its address is "not found", and the switcher has one left.
  await expectNotFound(page, "/w/family");
  await page.goto("/");
  await expect(page).toHaveURL(new RegExp(`/w/${other.slug}$`));
  await expectWorkspaces(page, [other.name]);
  expectNothingOfTheOther();
});

test("7. A new password signs Bob's other browser out, and a reset link every browser", async ({
  page,
  browser,
}) => {
  listen(page, bobHeard);
  await signIn(page, bob);
  const second = await newPerson(browser);
  listen(second, bobHeard);
  await signIn(second, bob);
  await expect(
    second.getByRole("main").getByRole("heading", { level: 1, name: "Family" }),
  ).toBeVisible();

  const changed = await call(page, "PUT /api/me/password", {
    body: { current: bob.password, new: bobsNewPassword },
  });
  expect(changed.status).toBe(204);
  await page.reload();
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Family" }),
  ).toBeVisible();
  await second.goto("/");
  await expectSignedOut(second);

  const admin = await newPerson(browser);
  await signIn(admin, ana);
  const made = await call(admin, "POST /api/admin/users/{user_id}/reset-link", {
    path: { user_id: known.bob },
  });
  expect(made.status).toBe(201);
  const link = pathOf(read(made.body, "url"));

  const reset = async (password: string) => {
    const fresh = await newPerson(browser);
    listen(fresh, bobHeard);
    await fresh.goto(link);
    await fresh.getByLabel("New password").fill(password);
    await fresh.getByRole("button", { name: "Change password" }).click();
    return fresh;
  };
  const once = await reset(bobsLastPassword);
  await expect(
    once.getByRole("heading", { level: 1, name: "Your password is changed" }),
  ).toBeVisible();
  const twice = await reset("one passphrase too many");
  await expect(
    twice.getByRole("heading", { level: 1, name: "This reset link no longer works" }),
  ).toBeVisible();

  await page.goto("/");
  await expectSignedOut(page);
  await fillSignIn(page, { ...bob, password: bobsNewPassword });
  await expect(page.getByRole("alert")).toContainText("do not match");
  await fillSignIn(page, { ...bob, password: bobsLastPassword });
  await expect(page).toHaveURL(/\/w\/family$/);
  expectNothingOfTheOther();
});

test("8. Bob's read token reads Family and nothing else, until his account is disabled", async ({
  page,
  browser,
  playwright,
}) => {
  listen(page, bobHeard);
  await signIn(page, { ...bob, password: bobsLastPassword });
  const family = { workspace_id: known.family };
  const made = await call(page, `POST ${W}/tokens`, {
    path: family,
    body: {
      name: "backup",
      scope: "read",
      reach: { kind: "workspace" },
      lifetime: "week",
    },
  });
  expect(made.status).toBe(201);
  const withToken = await playwright.request.newContext({
    baseURL: ORIGIN,
    extraHTTPHeaders: { authorization: `Bearer ${read(made.body, "secret")}` },
  });
  const familyAddress = `/api/workspaces/${known.family}`;

  const readable = await keep(bobHeard, await withToken.get(familyAddress));
  expect(readable.status()).toBe(200);
  expect(await readable.text()).toContain("Family");
  const parents: Plain<GroupInput> = { name: "Parents" };
  const group = await withToken.post(`${familyAddress}/groups`, { data: parents });
  expect((await keep(bobHeard, group)).status()).toBe(403);
  const hidden = await keep(bobHeard, await withToken.get(`/api/workspaces/${known.other}`));
  expect(hidden.status()).toBe(404);

  const admin = await newPerson(browser);
  await signIn(admin, ana);
  const disabled = await call(admin, "PATCH /api/admin/users/{user_id}", {
    path: { user_id: known.bob },
    body: { change: "disable" },
  });
  expect(disabled.status).toBe(200);
  expect((await keep(bobHeard, await withToken.get(familyAddress))).status()).toBe(401);
  expectNothingOfTheOther();
  await withToken.dispose();
});
