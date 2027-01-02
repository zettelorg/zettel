import { expect, test, type Locator, type Page } from "@playwright/test";

import { sourceOf } from "./blocks-html-page.ts";
import { paste } from "./blocks-clipboard.ts";
import { lines, openPage, openSame } from "./blocks-page.ts";
import { expectFits } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

const picture = (page: Page) => page.getByRole("button", { name: /Show it large/ });

/** The text of the picture, which is an image: its address holds it. */
const drawn = async (page: Page): Promise<string> =>
  decodeURIComponent((await picture(page).locator("img").getAttribute("src")) ?? "");

const widthOf = async (image: Locator): Promise<number> => (await image.boundingBox())?.width ?? 0;

async function openDiagram(page: Page, source: string, room?: string): Promise<void> {
  await openPage(page, room);
  await page.keyboard.type("/diagram");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Describe a diagram below/)).toBeVisible();
  await paste(page, "", source);
  await expect(picture(page)).toBeVisible();
}

const FLOW = "flowchart LR\nA[Start] --> B[Done]";

test("a diagram is drawn as it is written, and its last picture stays while there is a mistake", async ({
  page,
}) => {
  const fetched: string[] = [];
  page.on("request", (request) => fetched.push(new URL(request.url()).origin));
  await openDiagram(page, FLOW);
  expect(await drawn(page)).toContain(">Done<");
  expect(await widthOf(picture(page).locator("img"))).toBeGreaterThan(100);
  await page.keyboard.type(" -->");
  await expect(page.getByText(/^Line 2: Expected a node id/)).toBeVisible();
  expect(await drawn(page)).toContain(">Done<");
  await page.keyboard.type(" C[End]");
  await expect(page.getByText(/^Line 2/)).toHaveCount(0);
  await expect.poll(() => drawn(page)).toContain(">End<");
  // Drawn from our own files.
  expect([...new Set(fetched)].filter((origin) => origin !== "null")).toHaveLength(1);
  await expectAccessible(page);
});

test("a diagram that takes too long to draw leaves the page to its writer, and says so", async ({
  page,
}) => {
  // A few thousand characters that the library is busy with for minutes.
  const endless = `venn-beta\n${Array.from({ length: 300 }, (_, set) => `set S${set}`).join("\n")}`;
  await openPage(page);
  await page.keyboard.type("/diagram");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Describe a diagram below/)).toBeVisible();
  await paste(page, "", endless);
  await expect(sourceOf(page)).toContainText("set S299");
  // It is being drawn now, and the page does what its writer asks all the while.
  await page.getByRole("button", { name: "Diagram actions" }).click();
  await expect(page.getByRole("menuitem").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem")).toHaveCount(0);
  const words = page.getByText("This diagram takes too long to draw.");
  await expect(words).toHaveCount(0);
  // Then it is ended, and the source is still there to be changed.
  await expect(words).toBeVisible({ timeout: 40_000 });
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("button", { name: "Try again" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Try again" })).toBeEnabled({ timeout: 40_000 });
  await expect(picture(page)).toHaveCount(0);
  await expect(sourceOf(page)).toBeVisible();
});

test("a page without a diagram never asks for what draws one", async ({ page }) => {
  const files: string[] = [];
  page.on("request", (request) => files.push(new URL(request.url()).pathname));
  await openPage(page);
  await lines(page, "one", "```let a");
  await expect(page.getByRole("combobox", { name: "Language" })).toBeVisible();
  expect(files.filter((file) => /shownParts|useDrawing|mermaid|flowchart/i.test(file))).toEqual([]);
});

test("the diagram is made large, by a click and by the keyboard", async ({ page }) => {
  await openDiagram(page, `${FLOW}\naccTitle: The way`);
  const small = await widthOf(picture(page).locator("img"));
  await picture(page).click();
  const dialog = page.getByRole("dialog", { name: "The way" });
  const large = dialog.getByRole("img", { name: "The way" });
  await expect(large).toBeVisible();
  expect(await widthOf(large)).toBeGreaterThan(small);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await picture(page).focus();
  await page.keyboard.press("Enter");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("button", { name: /Show it larger/ })).toBeFocused();
  await page.setViewportSize({ width: 390, height: 844 });
  await expectFits(page);
  const fits = await widthOf(large);
  await page.keyboard.press("Enter");
  await expect.poll(() => widthOf(large)).toBeGreaterThan(fits * 1.5);
  await expectAccessible(page);
});

test("it is copied as SVG and as a picture", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await openDiagram(page, FLOW);
  const choose = async (item: string) => {
    await page.getByRole("button", { name: "Diagram actions" }).click();
    await page.getByRole("menuitem", { name: item }).click();
  };
  await choose("Copy as SVG");
  await expect(page.getByText("SVG copied")).toBeVisible();
  expect(await page.evaluate("navigator.clipboard.readText()")).toMatch(/^<svg [^]*<\/svg>$/);
  await choose("Copy as picture");
  await expect(page.getByText("Picture copied")).toBeVisible();
  const size = await page.evaluate(`(async () => {
    const [item] = await navigator.clipboard.read();
    const image = await createImageBitmap(await item.getType("image/png"));
    return image.width;
  })()`);
  expect(size).toBeGreaterThan(200);
});

test("two people write one diagram, and what one of them had wrong the other sees too", async ({
  page,
}) => {
  await openDiagram(page, FLOW, "diagram");
  const other = await openSame(page, "diagram");
  await expect(picture(other)).toBeVisible();
  await expect(sourceOf(other)).toBeHidden();
  await page.keyboard.type(" -->");
  await expect(other.getByText(/^Line 2/)).toBeVisible();
  await page.keyboard.type(" C[Both]");
  for (const tab of [page, other]) {
    await expect.poll(() => drawn(tab)).toContain(">Both<");
    await expect(tab.getByText(/^Line 2/)).toHaveCount(0);
  }
});

test("a diagram is dark in the dark", async ({ page }) => {
  await openDiagram(page, FLOW);
  const light = await drawn(page);
  await page.emulateMedia({ colorScheme: "dark" });
  await expect.poll(() => drawn(page)).not.toBe(light);
  expect(await drawn(page)).toContain("#edebe6");
});
