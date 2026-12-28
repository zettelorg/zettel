import { expect, test, type Page } from "@playwright/test";

import { goInto, question, result, sayYes, sourceOf } from "./blocks-html-page.ts";
import { openAsReader, openPage } from "./blocks-page.ts";
import { expectSaved } from "./coedit-page.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";

/**
 * What is asked before the scripts of a block run. The browser of these tests keeps a script from every
 * connection. To be one that cannot, it gets the page that asks it without the header that it obeys.
 */
async function forgetTheList(page: Page): Promise<void> {
  await page.route("**/sandbox/probe", async (route) => {
    const response = await route.fetch();
    const headers = response.headers();
    delete headers["connection-allowlist"];
    await route.fulfill({ response, headers });
  });
}

/** Typed on one line, which every browser does the same. */
async function typeHtml(page: Page, source: string): Promise<void> {
  await page.keyboard.type("/html");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Write or paste HTML/)).toBeVisible();
  await page.keyboard.type(source);
}

const SOURCE =
  `<h1 id="title">Trip</h1><button onclick="document.getElementById('title').append('!')">Go</button>` +
  `<script>document.getElementById("title").append(" by train")</script>`;

test("a block with scripts shows its HTML and runs none until somebody agrees, once", async ({
  page,
}) => {
  await openPage(page);
  await typeHtml(page, SOURCE);
  const title = result(page).locator("#title");
  await expect(question(page)).toContainText("lets them send it nowhere");
  await expect(question(page)).toContainText("They cannot reach your notes");
  await expect(title).toHaveText("Trip");
  await goInto(page);
  await result(page).getByRole("button", { name: "Go" }).click();
  await expect(title).toHaveText("Trip");
  await expectAccessibleAtEverySize(page);

  await sayYes(page);
  await expect(title).toHaveText("Trip by train");
  await goInto(page);
  await result(page).getByRole("button", { name: "Go" }).click();
  await expect(title).toHaveText("Trip by train!");
  await expect(question(page)).toHaveCount(0);
  await expectSaved(page);
  await page.reload();
  await expect(title).toHaveText("Trip by train");
  await expect(question(page)).toHaveCount(0);

  await page.getByRole("button", { name: "HTML actions" }).click();
  await page.getByRole("menuitem", { name: "Stop its scripts" }).click();
  await expect(title).toHaveText("Trip");
  await expect(question(page)).toBeVisible();
});

test("each person answers for themselves, in words that are true for their browser", async ({
  browser,
  page,
}) => {
  await openPage(page, "ask");
  await typeHtml(page, SOURCE);
  await sayYes(page);
  await expect(result(page).locator("#title")).toHaveText("Trip by train");
  const reader = await openAsReader(browser, page, "ask");
  await expect(question(reader)).toContainText("lets them send it nowhere");
  await forgetTheList(reader);
  await reader.reload();
  await expect(question(reader)).toContainText("could tell whoever wrote them that you looked");
  await expect(result(reader).locator("#title")).toHaveText("Trip");
  await reader.context().close();
});

test("what connects without a script is taken out, and nothing is asked for that", async ({
  page,
}) => {
  await openPage(page);
  await typeHtml(
    page,
    `<link rel="preconnect" href="https://a.example"><base href="https://a.example">` +
      `<meta http-equiv="refresh" content="0;url=https://a.example">` +
      `<p id="text" style="color: rgb(1, 2, 3)">kept</p><a id="away" href="https://a.example" ping="https://a.example">away</a>` +
      `<a id="below" href="#text">below</a><svg><a id="drawn" href="https://a.example"><animate attributeName="href" to="https://a.example"/></a></svg>` +
      `<form name="querySelectorAll"><input name="attributes"><input name="localName"></form><img name="documentElement" alt="">`,
  );
  await expect(result(page).locator("#text")).toHaveCSS("color", "rgb(1, 2, 3)");
  await expect(result(page).locator("#below")).toHaveAttribute("href", "#text");
  await expect(sourceOf(page)).toContainText("away</a>");
  await expect(
    result(page).locator(
      "link, base, meta, script, [ping], [href]:not([href^='#']), [attributeName]",
    ),
  ).toHaveCount(0);
  await expect(question(page)).toHaveCount(0);
});
