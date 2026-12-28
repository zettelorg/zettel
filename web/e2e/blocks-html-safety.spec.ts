import { expect, test } from "@playwright/test";

import { FRAME, openHtml, result } from "./blocks-html-page.ts";
import { openPage } from "./blocks-page.ts";

/**
 * What is around a block: the page that it is shown in, and the box of ours that it stands in. That
 * nothing of a source runs or connects is tested in each engine, in `blocks-html-walls.ts`.
 */

test("the page that a block is shown in, opened by itself, is an empty page of nobody", async ({
  page,
}) => {
  await openPage(page);
  const answer = await page.goto("/sandbox/still");
  expect(answer?.headers()["content-security-policy"]).toContain("sandbox allow-scripts;");
  expect(await page.evaluate("self.origin")).toBe("null");
  for (const name of ["document.cookie", "localStorage", "indexedDB.open('x')"]) {
    await expect(page.evaluate(name)).rejects.toThrow(/sandboxed|denied|SecurityError/);
  }
  await expect(page.locator("body")).toHaveText("");
});

test("there is no page for a block whose scripts run", async ({ page }) => {
  await openPage(page);
  for (const address of ["/sandbox/html", "/sandbox/probe", "/sandbox", "/sandbox/still/more"]) {
    const answer = await page.goto(address);
    // The app answers there, as for any address that it does not know, with its own policy.
    const policy = answer?.headers()["content-security-policy"] ?? "";
    const rules = policy.split(";").map((rule) => rule.trim());
    expect(rules, address).toContain("script-src 'self' 'wasm-unsafe-eval'");
    expect(
      rules.filter((rule) => rule.startsWith("sandbox")),
      address,
    ).toEqual([]);
  }
});

test("a source cannot cover the page, and what it shows stands under a head of ours", async ({
  page,
}) => {
  await openHtml(
    page,
    `<div style="position:fixed;inset:0;height:100000px;z-index:9999999">
       <form><h1>Zettel</h1><label>Password <input type="password"></label></form></div>
     <div style="height:100000px">`,
  );
  await expect(result(page).getByLabel("Password")).toBeVisible();
  const slider = page.getByRole("slider", { name: "Height" });
  await expect(slider).toHaveAttribute("aria-valuenow", "600");
  const head = await page.getByText("HTML", { exact: true }).boundingBox();
  const frame = await page.locator(FRAME).boundingBox();
  if (!head || !frame) throw new Error("The block is not drawn");
  expect(frame.height).toBeLessThanOrEqual(600);
  expect(head.y + head.height).toBeLessThanOrEqual(frame.y);
  await expect(page.locator(".blk-code")).toHaveCSS("overflow", "clip");
});
