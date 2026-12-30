import { Buffer } from "node:buffer";
import { existsSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";

import { expect, test, type Page } from "@playwright/test";

import { call, claim, fetchAs, ORIGIN, read, whoAmI, workspaceId } from "../support/app.ts";
import {
  makePage,
  menuOf,
  pageAddress,
  pageIdOf,
  row,
  teamSpace,
  titleField,
} from "../support/pages.ts";
import { searchFor } from "../support/search.ts";

/**
 * Somebody who has a page open while the server's backup is made and later put back. Not one of the specs
 * of `mise run test:e2e`: `scripts/ci/restore-drill.sh` runs it, and does to the server what
 * docs/backup.md says while this types. Each tells the other how far it is with a file in this container.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const W = "/api/workspaces/{workspace_id}";
const P = `${W}/pages/{page_id}`;

/** Longer than anything here takes: how fast the machine is must not decide. */
const PATIENCE = 10 * 60 * 1000;
test.setTimeout(3 * PATIENCE);
const patiently = expect.configure({ timeout: PATIENCE });

const file = (step: string): string => `/tmp/drill-${step}`;
const tell = (step: "ready" | "typed" | "seen"): void => {
  writeFileSync(file(step), "");
};
const isTold = (step: "dumped" | "restored"): boolean => existsSync(file(step));

/** The server at the address that the browser knows, which stays when the server's container does not. */
async function relay(): Promise<void> {
  const { port } = new URL(ORIGIN);
  const relayed = createServer((near) => {
    const far = connect(8080, "zettel");
    near.pipe(far).pipe(near);
    near.on("error", () => far.destroy());
    far.on("error", () => near.destroy());
  });
  await new Promise<void>((resolve) => {
    relayed.listen(Number(port), "localhost", resolve);
  });
}

const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });

/** Types a line and waits until the server has said that it is stored. */
async function typeLine(page: Page, line: string): Promise<void> {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
  await patiently(page.locator("[data-save-state]")).toHaveAttribute("title", "Saved");
}

const markdownOf = async (page: Page, page_id: string): Promise<string> => {
  const path = { workspace_id: await workspaceId(page, "family"), page_id };
  const { status, body } = await call(page, `GET ${P}/markdown`, { path });
  expect(status, JSON.stringify(body)).toBe(200);
  return JSON.stringify(body);
};

/** The lines "line 1" and so on that are in a text. */
const linesIn = (all: string): Set<string> => new Set(all.match(/line \d+/g));

test("a backup that is put back has all that was saved before it, and offers what came after", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: ORIGIN });
  await relay();
  await claim(page, ana, "Family");
  const workspace_id = await workspaceId(page, "family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;

  // A page with a file, which is deleted for good after the backup.
  const deleted = await makePage(page, "Harbour", general);
  const about = { path: { workspace_id, page_id: deleted } };
  const files = `/api/workspaces/${workspace_id}/pages/${deleted}/files`;
  // More than one piece of what the server stores.
  const chart = Buffer.alloc(700_000, "low water at six, high water at noon. ");
  const sent = await page.request.post(`${files}?name=chart.bin`, {
    data: chart,
    headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
  });
  expect(sent.status(), await sent.text()).toBe(201);
  const chartAt = `${files}/${read(await sent.json(), "id")}`;
  await page.goto(pageAddress(deleted));
  await text(page).click();
  await typeLine(page, "Quartz lanterns along the pier");

  // One that stays open all the time. She types while the backup is made.
  await menuOf(page, "General", "New page");
  await patiently(titleField(page)).toBeFocused();
  await page.keyboard.type("Log");
  await page.keyboard.press("Enter");
  await text(page).click();
  const open = pageIdOf(page);
  let typed = 0;
  const typeNext = () => typeLine(page, `line ${++typed}`);
  while (typed < 5) await typeNext();
  // Something of what else there is to back up.
  const favourite = {
    path: { workspace_id, page_id: open },
    body: { order: { to: "last" as const } },
  };
  expect((await call(page, `PUT ${P}/favorite`, favourite)).status).toBeLessThan(300);
  const before = typed;
  tell("ready");
  do await typeNext();
  while (!isTold("dumped"));
  // Whether these are in the backup nobody can know. What comes now is not.
  const maybe = typed;
  while (typed < maybe + 3) await typeNext();
  await typeLine(page, "Written after the backup");
  expect((await call(page, `POST ${P}/trash`, about)).status).toBeLessThan(300);
  expect((await call(page, `DELETE ${P}`, about)).status).toBeLessThan(300);
  await patiently(row(page, "Harbour")).toHaveCount(0);
  tell("typed");

  // The page is still open. She is told by itself, and the text that the server does not have is all there.
  await expect.poll(() => isTold("restored"), { timeout: PATIENCE }).toBe(true);
  const title = "This page was restored to an earlier state. Your copy has text it does not have";
  const offer = page.getByRole("region", { name: title });
  await patiently(offer).toBeVisible();
  await offer.getByRole("button", { name: "Copy text" }).click();
  await expect(offer.getByRole("status")).toHaveText("Copied");
  const copied: unknown = await page.evaluate("navigator.clipboard.readText()");
  expect(linesIn(String(copied)).size).toBe(typed);
  expect(copied).toContain("Written after the backup");

  // What was saved before the backup is on the page, and she can go on.
  await expect(text(page)).not.toContainText("Written after the backup");
  const restored = linesIn(await markdownOf(page, open));
  for (let line = 1; line <= before; line += 1) expect(restored).toContain(`line ${line}`);
  expect(restored.size).toBeLessThanOrEqual(maybe);
  await offer.getByRole("button", { name: "Close, and drop this text" }).click();
  await text(page).click();
  await page.keyboard.press("Control+End");
  await typeLine(page, "Written on the restored server");
  await page.reload();
  await patiently(text(page)).toContainText("Written on the restored server");

  // What was deleted since is back, with its file.
  await patiently(row(page, "Harbour")).toBeVisible();
  expect(await markdownOf(page, deleted)).toContain("Quartz lanterns along the pier");
  const downloaded = await fetchAs(page, chartAt);
  expect(downloaded.status()).toBe(200);
  expect(chart.equals(await downloaded.body())).toBe(true);
  expect((await whoAmI(page)).id).not.toBe("");

  // The index is as it was when that page was gone, and has the text that is gone now. It has to follow.
  const search = async (text: string) => {
    const { body } = await call(page, `POST ${W}/search`, {
      path: { workspace_id },
      body: searchFor(text),
    });
    return JSON.stringify(body);
  };
  await expect.poll(() => search("quartz lanterns"), { timeout: PATIENCE }).toContain(deleted);
  await expect.poll(() => search("restored server"), { timeout: PATIENCE }).toContain(open);
  expect(await search("backup")).not.toContain(open);
  tell("seen");
});
