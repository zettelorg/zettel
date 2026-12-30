import { expect, test, type Page } from "@playwright/test";

import { claim, newPerson, whoAmI } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { NAME, signInAtProvider, startProvider, type Provider } from "./support/provider.ts";

/**
 * Rules for the groups of the provider that an admin sets in the browser, without a restart, on a
 * server that asks the provider about people again.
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

const rules = (page: Page) => page.getByRole("region", { name: "Rules set here" });

/** Has the server show what a change does, and says yes to it once that was there for a moment. */
async function agree(page: Page, yes: string, shown: RegExp): Promise<void> {
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Show what it does" }).click();
  await expect(dialog.getByRole("region", { name: "What it does" })).toContainText(shown);
  await expectAccessibleAtEverySize(page);
  await expect(async () => {
    const button = dialog.getByRole("button", { name: yes });
    if (await button.isVisible()) await button.click();
    await expect(dialog).toBeHidden({ timeout: 500 });
  }).toPass();
}

test("a rule makes its workspace, and whoever is in the group is in it at once", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  provider?.regroup("sam", ["cooks"]);
  const sams = await newPerson(browser);
  await sams.goto("/login");
  await sams.getByRole("button", { name: `Continue with ${NAME}`, exact: true }).click();
  await signInAtProvider(sams, "sam");
  await expect(sams).toHaveURL(/\/no-workspace$/);

  await page.goto("/admin/sso");
  await expect(rules(page)).toContainText("No rule was set here.");
  await rules(page).getByRole("button", { name: "New rule…" }).click();
  const dialog = page.getByRole("dialog", { name: "New rule" });
  await dialog.getByLabel(`Group at ${NAME}`).fill("cooks");
  await dialog.getByLabel("Address of the workspace").fill("kitchen");
  await dialog.getByLabel("Make the workspace, with this name").fill("The kitchen");
  await agree(page, "Set the rule", /you are its owner.*Sam joins the workspace as a member/s);

  // Nobody signs in for that, and nobody waits for some minutes.
  const roles = async () => JSON.stringify((await whoAmI(sams)).workspaces);
  await expect.poll(roles, { timeout: 30_000 }).toContain('"slug":"kitchen"');
  await sams.goto("/w/kitchen");
  await expect(sams.getByRole("button", { name: /^The kitchen/ })).toBeVisible();

  const row = rules(page).getByRole("row", { name: /^Members of the group cooks/ });
  await expect(row).toContainText("Set by Ana");
  await row.getByRole("button", { name: /^Actions for/ }).click();
  await page.getByRole("menuitem", { name: "Change…" }).click();
  const change = page.getByRole("dialog", { name: "Change rule" });
  await change.getByRole("combobox", { name: "Role" }).click();
  await page.getByRole("option", { name: "Guest" }).click();
  await agree(page, "Change the rule", /Sam is a guest from then on, and no longer a member/);
  await expect.poll(roles, { timeout: 30_000 }).toContain('"role":"guest"');
  await expectAccessibleAtEverySize(page);

  await page.goto("/admin/audit");
  await expect(
    page.getByText("Sam joined kitchen as member, by the rule cooks=kitchen:member:follow."),
  ).toBeVisible();
});
