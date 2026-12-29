import { expect, test } from "@playwright/test";

import { openWith, result, STILL } from "./blocks-html-page.ts";
import { P, path, visitor } from "./public-links-page.ts";
import { call, ORIGIN, pathOf, read } from "./support/app.ts";
import { pageIdOf } from "./support/pages.ts";
import { Sink } from "./support/sink.ts";

/** A block with a script, a handler, what a browser fetches by itself and two links, with another server at `to`. */
const SOURCE = (to: string): string =>
  [
    `<p id="said">still</p>`,
    `<script>document.title = "ran"; fetch("${to}/fetch", { mode: "no-cors" })</script>`,
    `<link rel="preconnect" href="${to}"><img src="${to}/picture" onerror="document.title = 'ran'">`,
    `<a id="out" href="${to}/link">out</a> <a id="in" href="/w/family">into the app</a>`,
  ].join("");

test("a visitor reads the source of an HTML block: nothing of it is drawn, runs, connects or is a link", async ({
  page,
  browser,
}) => {
  const sink = await Sink.open();
  try {
    const source = SOURCE(sink.address);
    await openWith(page, [{ line: "Above" }, { html: source }]);
    // Whoever is in the workspace sees it drawn, in the frame that runs nothing.
    await expect(result(page).locator("#said")).toHaveText("still");
    await expect(page.getByText(STILL)).toBeVisible();
    const made = await call(page, `POST ${P}/public-links`, {
      path: await path(page, pageIdOf(page)),
      body: { name: null, shows: "page", ends_at: null },
    });
    expect(made.status, JSON.stringify(made.body)).toBe(201);
    // The member leaves the page, so nobody has it open.
    await page.goto("/w/family/settings/links");
    await expect(page.getByRole("heading", { name: "Public links" })).toBeVisible();

    const { page: theirs, asked } = await visitor(browser);
    const opened: string[] = [];
    theirs.context().on("page", (other) => opened.push(other.url()));
    await theirs.goto(pathOf(read(made.body, "address")));
    const text = theirs.getByRole("main");
    // A visitor reads what is settled, which a page that is open becomes a moment after it was written.
    await expect(async () => {
      await theirs.reload();
      await expect(text.getByText("Above")).toBeVisible({ timeout: 2_000 });
    }).toPass({ timeout: 40_000 });
    // The source as its letters, in one block of code.
    await expect(text.locator("pre code")).toHaveText(source);
    // Nothing was made of it: no frame, nothing that the source names, and no link to press.
    await expect(theirs.locator("iframe, #said, #out, #in")).toHaveCount(0);
    await expect(text.locator("script, link, img, a")).toHaveCount(0);
    expect(theirs.frames()).toHaveLength(1);
    await theirs.evaluate(
      "new Promise((end) => requestAnimationFrame(() => setTimeout(end, 300)))",
    );
    expect(await theirs.title()).not.toBe("ran");
    // The visitor's browser asked this server alone, and never for the page that blocks are drawn in.
    expect(asked.filter((url) => !url.startsWith(`${ORIGIN}/`))).toEqual([]);
    expect(asked.filter((url) => url.includes("/sandbox/"))).toEqual([]);
    expect(opened).toEqual([]);
    expect(sink.heard).toEqual([]);
    expect(sink.connected).toBe(0);
  } finally {
    sink.close();
  }
});
