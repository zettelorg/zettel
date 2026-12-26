import { Buffer } from "node:buffer";

import { expect, test, type APIResponse, type Page } from "@playwright/test";

import { claim, ORIGIN, read, workspaceId } from "./support/app.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** Everything here would do the same if it could run: leave a mark in the app, as Ana. */
const attack =
  "localStorage.setItem('attacked', document.cookie || 'yes'); document.title = 'attacked'";

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20" onload="${attack}">
  <style>rect { fill: green }</style><rect width="30" height="20"/><script>${attack}</script></svg>`;
const html = `<!DOCTYPE html><title>A letter</title><script>${attack}</script>`;
/** Begins like an image, and is a page for a browser that guesses. */
const both = `GIF89a\u0001\u0000\u0001\u0000/*${html}*/`;
/** One pixel. */
const png = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

/** The address of a new page's files. */
async function filesOfNewPage(page: Page): Promise<string> {
  await page.getByRole("button", { name: "New page", exact: true }).click();
  await expect(page).toHaveURL(/\/p\/[0-9a-f]{32}$/);
  const id = page.url().slice(-32);
  const parts = [id.slice(0, 8), id.slice(8, 12), id.slice(12, 16), id.slice(16, 20), id.slice(20)];
  const workspace = await workspaceId(page, "family");
  return `/api/workspaces/${workspace}/pages/${parts.join("-")}/files`;
}

const post = (page: Page, address: string, data: Buffer, type: string): Promise<APIResponse> =>
  page.request.post(address, { data, headers: { origin: ORIGIN, "content-type": type } });

/** Uploads a file and gives the address that asks the browser to show it. */
async function upload(
  page: Page,
  files: string,
  name: string,
  content: string | Buffer,
  type: string,
): Promise<string> {
  const answer = await post(page, `${files}?name=${name}`, Buffer.from(content), type);
  expect(answer.status(), await answer.text()).toBe(201);
  return `${files}/${read(await answer.json(), "id")}?disposition=inline`;
}

/**
 * Run in the page, as text, because these tests are compiled without the browser's types: adds an element
 * that loads `address`, and says how that ended.
 */
const load = (tag: string, attribute: string, address: string): string =>
  `new Promise((resolve) => {
     const element = document.createElement(${JSON.stringify(tag)});
     element.onload = () => resolve("loaded " + (element.naturalWidth ?? ""));
     element.onerror = () => resolve("failed");
     if (${JSON.stringify(tag)} === "link") element.rel = "stylesheet";
     element[${JSON.stringify(attribute)}] = ${JSON.stringify(address)};
     document.body.append(element);
   })`;

test("a file that somebody uploaded cannot act for whoever opens it", async ({ page }) => {
  await claim(page, ana, "Family");
  const files = await filesOfNewPage(page);
  const addresses = {
    svg: await upload(page, files, "picture.svg", svg, "image/svg+xml"),
    html: await upload(page, files, "letter.html", html, "text/html"),
    both: await upload(page, files, "both.html", both, "text/html"),
    script: await upload(page, files, "code.js", attack, "text/javascript"),
    style: await upload(page, files, "look.css", "body { display: none }", "text/css"),
    png: await upload(page, files, "dot.png", png, "image/png"),
  };
  const isUnharmed = async () => {
    expect(await page.evaluate("localStorage.getItem('attacked')")).toBeNull();
    await expect(page).not.toHaveTitle("attacked");
  };

  // Pictures are shown where the app puts them, an SVG as well, though it is never opened as a page.
  expect(await page.evaluate(load("img", "src", addresses.svg))).toBe("loaded 30");
  expect(await page.evaluate(load("img", "src", addresses.png))).toBe("loaded 1");
  // Neither is code of the app, whatever its name says.
  expect(await page.evaluate(load("script", "src", addresses.script))).toBe("failed");
  expect(await page.evaluate(load("link", "href", addresses.style))).toBe("failed");
  await isUnharmed();

  // Whoever follows a link to one of these gets a file, and stays where they are.
  const app = page.url();
  for (const [address, name] of [
    [addresses.svg, "picture.svg"],
    [addresses.html, "letter.html"],
  ] as const) {
    const saved = page.waitForEvent("download");
    await page.evaluate(`location.href = ${JSON.stringify(address)}`);
    expect((await saved).suggestedFilename()).toBe(name);
    expect(page.url()).toBe(app);
    await isUnharmed();
  }

  // What is shown is shown as an image, in an origin of its own.
  for (const address of [addresses.both, addresses.png]) {
    const shown = await page.goto(address);
    expect(shown?.headers()["content-type"]).toMatch(/^image\//);
    expect(await page.evaluate("self.origin")).toBe("null");
    expect(await page.evaluate("document.title")).not.toBe("attacked");
  }
  await page.goto("/");
  await isUnharmed();
});
