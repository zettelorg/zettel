import { expect, type Page, test } from "@playwright/test";

import { link, visitor, write } from "./public-links-page.ts";
import { claim } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

/**
 * **Nothing of a formula is where nobody can reach it:** in a line, in a heading, in a cell, and where it is the widest. Each
 * engine lays out formulas in its own way, so this runs in each, on a wide window and on a phone.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const SUM = `${Array.from({ length: 30 }, (_, at) => `a_{${at}}`).join("+")}=b`;
const ONE_WORD = String.raw`\text{${"word".repeat(40)}}`;
const MATRIX = String.raw`\begin{pmatrix}${Array.from({ length: 24 }, (_, at) => `x_{${at}}`).join("&")}\end{pmatrix}`;
/** Higher than a formula on a line of its own may be without scrolling. */
const HIGH = String.raw`\begin{matrix}${Array.from({ length: 50 }, (_, at) => `h_{${at}}`).join(String.raw`\\`)}\end{matrix}`;
/** What draws beside its own box, on each side. */
const BESIDE = [
  String.raw`\llap{left}x`,
  String.raw`x\rlap{right}`,
  String.raw`\smash{\frac{\frac{a}{b}}{\frac{c}{d}}}`,
  String.raw`\raise{3em}{u}v`,
  String.raw`\lower{3em}{u}v`,
  String.raw`\mathclap{both}`,
  String.raw`\hspace{-4em}back`,
];
const MISTAKEN = `${"x".repeat(200)}${String.raw`\nothing`}`;

const inLine = (source: string) => `$\`${source}\`$`;
const TEXT = [
  `# Sum ${inLine(SUM)}`,
  `So ${inLine(SUM)} it is.`,
  `So ${inLine(MATRIX)} it is.`,
  `So ${inLine(ONE_WORD)} it is.`,
  `So ${inLine(HIGH)} it is.`,
  ...BESIDE.map((source) => `So ${inLine(source)} it is.`),
  `So **${inLine(SUM)}** and ${inLine(MISTAKEN)} it is.`,
  `- ${inLine(SUM)}\n- ${inLine(MATRIX)}`,
  `> ${inLine(MATRIX)}`,
  `| One | Two |\n| --- | --- |\n| ${inLine(SUM)} | ${inLine(MATRIX)} |`,
  ...[SUM, MATRIX, HIGH, ...BESIDE].map((source) => `\`\`\`math\n${source}\n\`\`\``),
].join("\n\n");

/**
 * Everything that a formula says and that cannot be seen, wherever somebody scrolls: each sign is brought to the middle of what
 * scrolls it, and then has to be in the window and in everything around it that cuts something off.
 */
const OUT_OF_REACH = `(async () => {
  const lost = [];
  const cuts = (style) => style.overflowX !== "visible" || style.contain.includes("paint");
  for (const sign of document.querySelectorAll(".formula :is(mi, mn, mo, mtext), .formula > code")) {
    if (sign.textContent.trim() === "") continue;
    sign.scrollIntoView({ block: "center", inline: "center" });
    const own = sign.getBoundingClientRect();
    if (own.width < 1 || own.height < 1) continue;
    let [left, top, right, bottom] = [0, 0, innerWidth, innerHeight];
    for (let around = sign.parentElement; around; around = around.parentElement) {
      if (!cuts(getComputedStyle(around)) || around === document.documentElement) continue;
      const box = around.getBoundingClientRect();
      left = Math.max(left, box.left); right = Math.min(right, box.right);
      top = Math.max(top, box.top); bottom = Math.min(bottom, box.bottom);
    }
    const seen = [Math.min(right, own.right) - Math.max(left, own.left), Math.min(bottom, own.bottom) - Math.max(top, own.top)];
    const isLarge = own.width > innerWidth / 2;
    if ((!isLarge && seen[0] < own.width * 0.7) || seen[0] <= 0 || seen[1] < Math.min(own.height, innerHeight) * 0.6) {
      const formula = sign.closest(".formula");
      const place = formula.parentElement.closest("h1, li, td, th, .rb-blk, .blk");
      lost.push([sign.textContent.slice(0, 20), place?.textContent.slice(0, 30), formula.outerHTML.slice(0, 160), seen.map(Math.round), Math.round(own.width), Math.round(own.height)].join(" / "));
    }
  }
  return lost;
})()`;

async function expectInReach(page: Page): Promise<void> {
  await expect(page.locator(".formula math").first()).toBeVisible({ timeout: 30_000 });
  await expect(page.locator(".formula:not(:has(math)):not([data-mistaken])")).toHaveCount(0);
  await page.evaluate("document.fonts.ready.then(() => undefined)");
  await expect.poll(() => page.evaluate(OUT_OF_REACH), { timeout: 20_000 }).toEqual([]);
  // And the page itself is no wider than its window.
  expect(await page.evaluate("document.documentElement.scrollWidth - innerWidth")).toBeLessThan(1);
}

const PHONE = { width: 360, height: 740 };
const WIDE = { width: 1280, height: 800 };

export function formulasInReach(): void {
  test("all of a formula can be reached, by its writer and by a visitor, on a phone as well", async ({
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    await claim(page, ana, "Family");
    const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
    const id = await makePage(page, "Sums", space);
    await write(page, id, TEXT);
    const { address } = await link(page, id, "page");
    const theirs = await visitor(browser);
    for (const size of [WIDE, PHONE]) {
      await page.setViewportSize(size);
      await page.goto(pageAddress(id));
      await expectInReach(page);
      await theirs.page.setViewportSize(size);
      await theirs.page.goto(address);
      await expectInReach(theirs.page);
      await expectAccessible(theirs.page);
    }
    // Turned on its side, without a reload.
    await theirs.page.setViewportSize({ width: 740, height: 360 });
    await expectInReach(theirs.page);
    await theirs.page.context().close();
  });
}
