import { devices, expect, test, type Page } from "@playwright/test";

import {
  FRAME,
  goInto,
  openHtml,
  openRunning,
  result,
  runHtml,
  sourceOf,
  writeHtml,
} from "./blocks-html-page.ts";
import {
  copy,
  holdParts,
  lines,
  openAnother,
  openAsReader,
  openPage,
  openSame,
  pasteCopied,
  shown,
} from "./blocks-page.ts";
import { expectSaved } from "./coedit-page.ts";
import { call, expectFits, read, workspaceId } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { pageIdOf } from "./support/pages.ts";

const actions = (page: Page) => page.getByRole("button", { name: "HTML actions" });
const height = (page: Page) => page.getByRole("slider", { name: "Height" });

/** The background that somebody sees where a source paints nothing, as the picture has it. */
async function ground(page: Page): Promise<string> {
  const shot = await page.locator(FRAME).screenshot();
  const png = `data:image/png;base64,${shot.toString("base64")}`;
  return page.evaluate(
    `(async () => {
      const image = new Image();
      image.src = ${JSON.stringify(png)};
      await image.decode();
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      const context = canvas.getContext("2d");
      context.drawImage(image, 0, 0);
      return [...context.getImageData(image.width - 20, image.height - 5, 1, 1).data].join();
    })()`,
  );
}

test("HTML with styles and scripts is shown, and its source opens, changes it and closes", async ({
  page,
}) => {
  await openRunning(
    page,
    `<style>h1 { color: rgb(1, 2, 3) }</style><h1>Trip</h1><button>Count</button><i>0</i>
<script>
let n = 0;
document.querySelector("button").onclick = () => document.querySelector("i").textContent = ++n;
</script>`,
  );
  const heading = result(page).getByRole("heading", { name: "Trip" });
  await expect(heading).toHaveCSS("color", "rgb(1, 2, 3)");
  await goInto(page);
  await result(page).getByRole("button", { name: "Count" }).click();
  await expect(result(page).locator("i")).toHaveText("1");
  await page.getByRole("button", { name: "Hide source" }).click();
  await expect(sourceOf(page)).toBeHidden();
  await page.getByRole("button", { name: "Edit source" }).click();
  await expect(sourceOf(page)).toBeVisible();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("<h2>More</h2>");
  await expect(result(page).getByRole("heading", { name: "More" })).toBeVisible();
  await expect(page.locator(FRAME)).toHaveCount(1);
});

test("a source that uses jQuery has it, and one that does not is given nothing", async ({
  page,
}) => {
  await openPage(page);
  await runHtml(page, `<p>a</p><script>$(() => $("p").text("jQuery " + $.fn.jquery))</script>`);
  await expect(result(page).locator("p")).toHaveText("jQuery 3.8.0");
  await openAnother(page);
  await runHtml(page, `<p>a</p><script>document.querySelector("p").append(typeof $)</script>`);
  await expect(result(page).locator("p")).toHaveText("aundefined");
});

test("it is as high as what it shows, as high as somebody drags it, and one undo takes that back", async ({
  page,
}) => {
  await openHtml(page, `<style>body { margin: 0 }</style><div style="height: 200px"></div>`);
  await expect(height(page)).toHaveAttribute("aria-valuenow", "200");
  const box = await height(page).boundingBox();
  if (!box) throw new Error("The handle is not drawn");
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  // Over the frame and back: the pointer stays with the handle.
  await page.mouse.move(x, y - 100, { steps: 5 });
  await page.mouse.move(x, y + 100, { steps: 5 });
  await page.mouse.up();
  const dragged = Number(await height(page).getAttribute("aria-valuenow"));
  expect(Math.abs(dragged - 300)).toBeLessThan(15);
  await sourceOf(page).click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(height(page)).toHaveAttribute("aria-valuenow", "200");
});

test("a source that names no colours stands on white, and one that can be dark is", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await openHtml(page, `<p>plain</p>`);
  await expect(result(page).getByText("plain")).toBeVisible();
  await expect.poll(() => ground(page)).toBe("255,255,255,255");
  await openAnother(page);
  await writeHtml(page, `<meta name="color-scheme" content="light dark"><p>dark</p>`);
  await expect(result(page).getByText("dark")).toBeVisible();
  // The ground of the page.
  await expect.poll(() => ground(page)).toBe("28,27,26,255");
});

test("two people write one source at once, and both see what it makes", async ({ page }) => {
  await openHtml(page, "<b>start</b>", "html");
  await expect(result(page).locator("b")).toHaveText("start");
  const other = await openSame(page, "html");
  await expect(result(other).locator("b")).toHaveText("start");
  // Open or closed is a matter of each of them.
  await expect(sourceOf(other)).toBeHidden();
  await other.getByRole("button", { name: "Edit source" }).click();
  await other.keyboard.press("ControlOrMeta+End");
  await page.bringToFront();
  await sourceOf(page).click();
  await page.keyboard.press("Home");
  await Promise.all([
    page.keyboard.type("<i>ana</i>", { delay: 10 }),
    other.keyboard.type("<u>bob</u>", { delay: 10 }),
  ]);
  for (const tab of [page, other]) {
    await expect(sourceOf(tab)).toHaveText("<i>ana</i><b>start</b><u>bob</u>");
    await tab.bringToFront();
    await expect(result(tab).locator("body")).toHaveText("anastartbob");
  }
});

test("somebody who may only read sees the result and can open the source", async ({
  browser,
  page,
}) => {
  await openHtml(page, "<b>for all</b>", "reader");
  await expect(result(page).locator("b")).toBeVisible();
  const reader = await openAsReader(browser, page, "reader");
  await expect(result(reader).locator("b")).toHaveText("for all");
  await expect(height(reader)).toHaveCount(0);
  await reader.getByRole("button", { name: "Show source" }).click();
  await expect(sourceOf(reader)).toBeVisible();
  await actions(reader).click();
  await expect(reader.getByRole("menuitem")).toHaveText(["Show again"]);
  await reader.context().close();
});

test("the keyboard reaches all of it, and a caret opens the source", async ({ page }) => {
  await openPage(page);
  await lines(page, "above", "");
  await writeHtml(page, `<button>inside</button>`);
  await page.getByRole("button", { name: "Hide source" }).click();
  await expect(sourceOf(page)).toBeHidden();
  // The block is chosen as a whole now. Enter leads into it, and Escape out again.
  await page.getByRole("textbox", { name: "Page text" }).focus();
  await page.keyboard.press("Enter");
  await expect(sourceOf(page)).toBeVisible();
  await page.keyboard.type("<i>x</i>");
  await expect(sourceOf(page)).toHaveText("<button>inside</button><i>x</i>");
  await expect(result(page).locator("i")).toBeVisible();
  await page.getByRole("button", { name: "Hide source" }).focus();
  await page.keyboard.press("Enter");
  await expect(sourceOf(page)).toBeHidden();
  await page.keyboard.press("Tab");
  await expect(actions(page)).toBeFocused();
  // Tab goes to a button of ours that says how to go in, and past the block.
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: /^Use this block. Escape/ })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(height(page)).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  await expect(result(page).getByRole("button", { name: "inside" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
  await height(page).focus();
  const before = Number(await height(page).getAttribute("aria-valuenow"));
  await page.keyboard.press("ArrowDown");
  await expect(height(page)).toHaveAttribute("aria-valuenow", String(before + 20));
  await expectAccessible(page);
});

test("it fits a phone", async ({ browser, page }) => {
  await openHtml(page, `<table><tr><td>${"wide ".repeat(80)}</td></tr></table>`, "phone");
  await expectSaved(page);
  const phone = await browser.newContext({
    ...devices["Pixel 7"],
    storageState: await page.context().storageState(),
  });
  const small = await phone.newPage();
  await small.goto(page.url());
  await expect(result(small).getByText(/^wide wide/)).toBeVisible();
  await expectFits(small);
  await small.getByRole("button", { name: "Edit source" }).tap();
  await expect(sourceOf(small)).toBeVisible();
  await expectAccessible(small);
  await phone.close();
});

test("it is copied, duplicated and printed like any block", async ({ page }) => {
  await openHtml(page, `<style>body{margin:0}</style><div style="height:900px">long</div>`);
  await expect(height(page)).toHaveAttribute("aria-valuenow", "600");
  await page.keyboard.press("Escape");
  await copy(page);
  await page.keyboard.press("ControlOrMeta+d");
  await expect(page.locator(FRAME)).toHaveCount(2);
  await openAnother(page);
  await pasteCopied(page);
  await expect(result(page).getByText("long")).toBeVisible();
  // On paper nobody can scroll in it.
  await page.emulateMedia({ media: "print" });
  await expect(page.locator(FRAME)).toHaveCSS("height", "900px");
});

test("a program reads and writes it as Markdown, and a search finds what it shows", async ({
  page,
}) => {
  await openHtml(page, `<style>.hidden-word {}</style><h1>Lighthouse</h1>`);
  await expectSaved(page);
  const id = pageIdOf(page);
  const path = { workspace_id: await workspaceId(page, "family"), page_id: id };
  const route = "/api/workspaces/{workspace_id}/pages/{page_id}/markdown" as const;
  const text = await call(page, `GET ${route}`, { path });
  const markdown = read(text.body, "markdown");
  expect(markdown).toContain("```html preview\n");
  const written = await call(page, `PUT ${route}`, {
    path,
    body: {
      mode: "exchange",
      pieces: [{ old: "Lighthouse", new: "Harbour" }],
      expected: read(text.body, "version"),
    },
  });
  expect(written.status).toBe(200);
  await expect(result(page).getByRole("heading", { name: "Harbour" })).toBeVisible();
  const find = async (words: string) => {
    const { body } = await call(page, "POST /api/workspaces/{workspace_id}/search", {
      path: { workspace_id: path.workspace_id },
      body: { text: words, typing: "complete", filters: [], sort: "best" },
    });
    return JSON.stringify(body).includes(id);
  };
  await expect.poll(() => find("harbour")).toBe(true);
  expect(await find("hidden-word")).toBe(false);
});

test("the source is typed at once, before what shows it has come", async ({ page }) => {
  const release = await holdParts(page);
  await openPage(page);
  await page.keyboard.type("/html");
  await page.keyboard.press("Enter");
  await page.keyboard.type("<b>early</b>");
  expect(await shown(page)).toEqual(["codeBlock:<b>early</b>"]);
  await expect(page.locator(FRAME)).toHaveCount(0);
  await release();
  await expect(result(page).locator("b")).toHaveText("early");
  await page.keyboard.type("!");
  expect(await shown(page)).toEqual(["codeBlock:<b>early</b>!"]);
});
