import { expect, request, test, type APIRequestContext, type Page } from "@playwright/test";

import { claim, newPerson, ORIGIN, read } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import {
  known,
  NAME,
  signInAtProvider,
  startProvider,
  type Provider,
  type Who,
} from "./support/provider.ts";

/**
 * The provider's own list of people and groups (SCIM): an admin turns it on, the provider sends
 * it, and people have what it gives before they come. What authentik sends is in
 * `crates/oidc-mock/src/scim.rs`; here it is a few requests like those.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

let provider: Provider | null = null;

test.beforeAll(async () => {
  provider = await startProvider();
});
test.afterAll(async () => {
  await provider?.stop();
});

const people = (page: Page) => page.getByRole("region", { name: `People from ${NAME}` });

/** The provider's side of it. */
async function theProvider(address: string, secret: string): Promise<APIRequestContext> {
  return request.newContext({
    baseURL: `${address}/`,
    extraHTTPHeaders: {
      authorization: `Bearer ${secret}`,
      "content-type": "application/scim+json",
    },
  });
}

async function made(sends: APIRequestContext, path: string, data: object): Promise<string> {
  const answer = await sends.post(path, { data });
  expect(answer.status(), await answer.text()).toBe(201);
  return read(await answer.json(), "id");
}

const person = (subject: string, name: string, email: string, active = true) => ({
  externalId: subject,
  userName: name.toLowerCase(),
  displayName: name,
  emails: [{ value: email, primary: true }],
  active,
});

const atProvider = (who: Who, active = true) =>
  person(`test-${who}`, known[who].name, known[who].email, active);

test("an admin turns it on, and people come and go as the provider says", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  await page.goto("/admin/sso");
  await expect(people(page)).toContainText("It is off.");
  const address = await people(page).getByLabel("Address").inputValue();
  expect(address).toBe(`${ORIGIN}/api/scim/v2`);
  await people(page).getByRole("button", { name: "Turn on" }).click();
  const dialog = page.getByRole("dialog", { name: "Copy the secret for the provider" });
  const secret = await dialog.getByLabel("Secret").inputValue();
  await expectAccessibleAtEverySize(page);
  await dialog.getByRole("button", { name: "I have copied it" }).click();
  await expect(people(page)).toContainText(`${NAME} has not sent anybody yet.`);

  // Sam is let in, although nobody has invited him, and has his workspace when he comes.
  const sends = await theProvider(address, secret);
  const sam = await made(sends, "Users", atProvider("sam"));
  const cooks = await made(sends, "Groups", {
    externalId: "g1",
    displayName: "cooks",
    members: [{ value: sam }],
  });
  await page.reload();
  await expect(people(page)).toContainText("1 person and 1 group on its list");
  const sams = await newPerson(browser);
  await sams.goto("/login");
  await sams.getByRole("button", { name: `Continue with ${NAME}`, exact: true }).click();
  await signInAtProvider(sams, "sam");
  await expect(sams).toHaveURL(/\/w\/family/);

  // Deactivated, he is out of the page that he has open.
  const answer = await sends.put(`Users/${sam}`, { data: atProvider("sam", false) });
  expect(answer.status()).toBe(200);
  await expect(sams.getByRole("button", { name: `Continue with ${NAME}` })).toBeVisible();
  const session: unknown = await (await sams.request.get("/api/session")).json();
  expect(session).toEqual({ state: "anonymous" });

  // Many at once look like a mistake, and wait for Ana. Sam leaves the group first, and is one of the three who may.
  const others = ["dee", "eve", "finn", "gil"] as const;
  const ids: string[] = [];
  for (const who of others) {
    ids.push(await made(sends, "Users", atProvider(who)));
  }
  const members = async (all: string[]) => {
    const operation = { op: "replace", path: "members", value: all.map((value) => ({ value })) };
    const answered = await sends.patch(`Groups/${cooks}`, { data: { Operations: [operation] } });
    expect(answered.status()).toBe(204);
  };
  const gil = async (isThere: boolean) => {
    await expect(async () => {
      await page.goto("/w/family/settings/members");
      await expect(page.getByRole("heading", { name: "Members", exact: true })).toBeVisible();
      await expect(page.getByText("Gil", { exact: true })).toHaveCount(isThere ? 1 : 0);
    }).toPass();
  };
  await members(ids);
  await gil(true);
  // Only whoever has used their account has something to lose.
  for (const who of others) {
    const theirs = await newPerson(browser);
    await theirs.goto("/login");
    await theirs.getByRole("button", { name: `Continue with ${NAME}`, exact: true }).click();
    await signInAtProvider(theirs, who);
    await expect(theirs).toHaveURL(/\/w\/family/);
    await theirs.context().close();
  }
  await members([]);
  await page.goto("/admin/sso");
  const held = people(page).getByRole("list", { name: "Who would lose what" });
  await expect(held.getByRole("listitem")).toHaveCount(2);
  await expect(held).toContainText("Gil loses what rules gave for the group cooks.");
  await expectAccessibleAtEverySize(page);
  await people(page).getByRole("button", { name: "They have gone…" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Take it from them" }).click();
  await expect(held).toBeHidden();
  await gil(false);
  await page.goto("/admin/users");
  await expect(page.getByRole("row", { name: /^Sam/ })).toContainText(
    "Disabled by the sign-in provider",
  );
  await sends.dispose();
  await sams.context().close();
});
