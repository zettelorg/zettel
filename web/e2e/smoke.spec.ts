import { expect, test } from "@playwright/test";

import { expectAccessible } from "./support/axe.ts";

test("the first page loads without an error and is accessible", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(`${message.text()} (${message.location().url})`);
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto("/");
  await expect(page).toHaveTitle(/Zettel/);
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();

  // The title search is WebAssembly, which the page's Content-Security-Policy has to allow. These eight
  // bytes are the smallest module there is.
  const smallest = "WebAssembly.compile(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0)).then(String)";
  expect(await page.evaluate(smallest)).toBe("[object WebAssembly.Module]");

  await expectAccessible(page);
  expect(errors).toEqual([]);
});

/** Loads pictures as the browser does for an `img`, and says how large each of them is. */
const sizesOf = (
  addresses: readonly string[],
) => `Promise.all(${JSON.stringify(addresses)}.map(async (address) => {
  const picture = new Image();
  picture.src = address;
  await picture.decode();
  return picture.naturalWidth + "x" + picture.naturalHeight;
}))`;

/**
 * The server answers an address that it does not know with the page itself. So an icon that is
 * missing, or that the browser cannot read, would be an error that nobody is told of.
 */
test("the icon is there for the tab, for a home screen and on the page of the API", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(`${message.text()} (${message.location().url})`);
  });

  await page.goto("/");
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toBeVisible();
  // Beside the name of the app, drawn by the page itself.
  await expect(
    main.locator("p", { hasText: "Zettel" }).locator('svg[viewBox="0 0 512 512"]'),
  ).toBeVisible();

  // What the page names, each as the kind of file that it is.
  const tab = await page.locator('link[rel="icon"]').getAttribute("href");
  const home = await page.locator('link[rel="apple-touch-icon"]').getAttribute("href");
  const manifest = await page.locator('link[rel="manifest"]').getAttribute("href");
  expect([tab, home, manifest]).toEqual([
    "/favicon.ico",
    "/apple-touch-icon.png",
    "/manifest.webmanifest",
  ]);
  for (const [address, kind] of [
    ["/favicon.ico", /^image\//],
    ["/apple-touch-icon.png", /^image\/png$/],
    ["/icon.svg", /^image\/svg\+xml/],
    ["/manifest.webmanifest", /json/],
  ] as const) {
    const answer = await page.request.get(address);
    expect(answer.headers()["content-type"], address).toMatch(kind);
  }

  // The browser reads the manifest and every picture in it, under the page's Content-Security-Policy.
  const cdp = await page.context().newCDPSession(page);
  const read = await cdp.send("Page.getAppManifest");
  expect(read.errors).toEqual([]);
  expect(read.url).toBe(new URL("/manifest.webmanifest", page.url()).href);
  const pictures =
    "fetch('/manifest.webmanifest').then((answer) => answer.json()).then(({ icons }) => icons.map(({ src }) => src))";
  const named = ["/icon.svg", "/icon-192.png", "/icon-512.png", "/icon-maskable-512.png"];
  expect(await page.evaluate(pictures)).toEqual(named);
  expect(await page.evaluate(sizesOf(named.slice(1)))).toEqual(["192x192", "512x512", "512x512"]);
  expect(
    await page.evaluate(sizesOf(["/icon.svg", "/favicon.ico", "/apple-touch-icon.png"])),
  ).toEqual([
    expect.stringMatching(/^[1-9]\d*x[1-9]\d*$/),
    expect.stringMatching(/^(16x16|32x32|48x48)$/),
    "180x180",
  ]);
  expect(errors).toEqual([]);

  // The page of the API's documentation asks for the icon of its tab at two addresses of its own.
  await page.goto("/api/docs/");
  const links = await page.locator('link[rel="icon"]').all();
  const asked = await Promise.all(links.map((link) => link.getAttribute("href")));
  expect(asked).toEqual(["./favicon-32x32.png", "./favicon-16x16.png"]);
  expect(await page.evaluate(sizesOf(["./favicon-32x32.png", "./favicon-16x16.png"]))).toEqual([
    "32x32",
    "16x16",
  ]);
});

/** Makes a box lower and measures it in the same breath: how high it was, and how high it is at once. */
const LOWERED = `(() => {
  const box = document.createElement("div");
  box.style.blockSize = "120px";
  document.body.append(box);
  const before = box.getBoundingClientRect().height;
  box.style.blockSize = "40px";
  const atOnce = box.getBoundingClientRect().height;
  box.remove();
  return [before, atOnce];
})()`;

/**
 * Every test here asks for less motion, so that nothing is measured or pressed half way through a
 * move. A transition with any time, however short, would keep a box as it was until the next frame,
 * and a handle that is read in between would be pressed where it no longer is.
 */
test("where somebody asks for less motion, what changes is as it stays at once", async ({
  page,
}) => {
  await page.goto("/");
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
  expect(await page.evaluate("matchMedia('(prefers-reduced-motion: reduce)').matches")).toBe(true);
  expect(await page.evaluate(LOWERED)).toEqual([120, 40]);
});
