import { expect, test, type Page } from "@playwright/test";

import { call, claim, newPerson, ORIGIN, read, whoAmI, workspaceId } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import {
  NAME,
  signInAtProvider,
  startProvider,
  type Provider,
  type Who,
} from "./support/provider.ts";

/**
 * A server that asks the provider about people again. When they are asked about by themselves is
 * for the journeys: here the provider tells that sessions ended, which makes the server ask at once.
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

/** Signs in for the first time, or once more, and has a workspace of their own. */
async function arrive(page: Page, who: Who): Promise<void> {
  await page.goto("/login");
  await page.getByRole("button", { name: `Continue with ${NAME}`, exact: true }).click();
  await signInAtProvider(page, who);
}

const changes = (page: Page) => page.getByRole("region", { name: `Changes at ${NAME}` });

test("whoever is deactivated at the provider is out, and back once it lets them in", async ({
  page,
  browser,
}) => {
  test.setTimeout(240_000);
  await claim(page, ana, "Family");
  // Somebody else has to be known to the provider, or its refusal could be about everybody.
  const sams = await newPerson(browser);
  await arrive(sams, "sam");
  await expect(sams).toHaveURL(/\/no-workspace$/);
  const cys = await newPerson(browser);
  await arrive(cys, "cy");
  await expect(cys).toHaveURL(/\/no-workspace$/);
  await cys.getByRole("button", { name: "Create workspace" }).click();
  await expect(cys).toHaveURL(/\/w\//);
  const workspace = new URL(cys.url()).pathname.split("/")[2] ?? "";
  const id = await workspaceId(cys, workspace);
  const made = await call(cys, "POST /api/workspaces/{workspace_id}/tokens", {
    path: { workspace_id: id },
    body: {
      name: "script",
      scope: "read",
      lifetime: "week",
      reach: { kind: "workspace", mcp: "refused" },
    },
  });
  expect(made.status).toBe(201);
  const program = async () => {
    const headers = { authorization: `Bearer ${read(made.body, "secret")}` };
    const answer = await fetch(`${ORIGIN}/api/workspaces/${id}/spaces`, { headers });
    return answer.status;
  };
  expect(await program()).toBe(200);

  await page.goto("/admin/sso");
  await expect(changes(page)).toContainText("asks authentik about 2 people every few minutes");
  await expectAccessibleAtEverySize(page);

  expect(await provider?.deactivate("cy")).toBe(204);
  await expect(cys.getByRole("dialog", { name: "Sign in again" })).toBeVisible();
  // The server asks twice, a minute apart.
  await expect.poll(program, { timeout: 120_000 }).toBe(401);
  expect((await whoAmI(sams)).id).not.toBe("");

  await page.goto("/admin/users");
  await expect(page.getByRole("row", { name: /^Cy/ })).toContainText(
    "Disabled by the sign-in provider",
  );
  await expectAccessibleAtEverySize(page);
  await page.goto("/admin/audit");
  await expect(
    page.getByText("The account of Cy was disabled, because the sign-in provider let them go."),
  ).toBeVisible();
  await page.goto("/admin/sso");
  await expect(changes(page)).toContainText("about 1 person every few minutes");

  provider?.letIn("cy");
  const again = await newPerson(browser);
  await arrive(again, "cy");
  await expect(again).toHaveURL(new RegExp(`/w/${workspace}`));
  expect(await program()).toBe(200);
});
