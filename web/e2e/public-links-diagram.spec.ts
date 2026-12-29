import { expect, test, type Page } from "@playwright/test";

import {
  afterTheSameRoad,
  elsewhere,
  fence,
  ofTheApi,
  picture,
  visitMarkdown,
} from "./public-links-shown.ts";
import { expectAccessible } from "./support/axe.ts";
import { Sink } from "./support/sink.ts";

const FLOW = "flowchart LR\nA[Start] --> B[Done]";

/** The text of the picture, which is an image: its address holds it. */
const drawn = async (page: Page): Promise<string> =>
  decodeURIComponent((await picture(page).locator("img").getAttribute("src")) ?? "");

/** The files that show a diagram or HTML, by their names. Only a page with such a block asks for one. */
const SHOWS = /shownParts|useDrawing|mermaid|sandbox/i;

/** The colour of text in each theme, which a picture is drawn in. */
const INK = { light: "#201f1c", dark: "#edebe6" };

test("a visitor without an account sees a diagram as its picture, in the light and in the dark, and large by a press", async ({
  page,
  browser,
}) => {
  const {
    page: theirs,
    asked,
    sockets,
  } = await visitMarkdown(page, browser, fence(`${FLOW}\naccTitle: The way`));
  const text = theirs.getByRole("main");
  const small = picture(theirs);
  await expect(small).toBeVisible();
  // It has a name for a screen reader and a size, and the browser could read it as a picture.
  await expect(small).toHaveAccessibleName("The way. Show it large.");
  const image = small.locator("img");
  await expect(image).toHaveJSProperty("complete", true);
  const width = await theirs.evaluate(`document.querySelector("main img").naturalWidth`);
  expect(width).toBeGreaterThan(100);
  const box = await image.boundingBox();
  expect(box?.width).toBeGreaterThan(100);
  expect(box?.height).toBeGreaterThan(20);
  expect(await drawn(theirs)).toContain(">Done<");
  // An image, and not its source. Nothing of the picture is a part of the page.
  await expect(text.locator("pre")).toHaveCount(0);
  await expect(text.locator("svg, iframe, a, script")).toHaveCount(0);
  await expect(theirs.getByRole("button", { name: /actions|source|code/i })).toHaveCount(0);

  // In the colours of the reader's theme, and drawn anew when that changes.
  await theirs.emulateMedia({ colorScheme: "light" });
  await expect.poll(() => drawn(theirs)).toContain(INK.light);
  await theirs.emulateMedia({ colorScheme: "dark" });
  await expect.poll(() => drawn(theirs)).toContain(INK.dark);
  await expectAccessible(theirs);

  await small.click();
  const dialog = theirs.getByRole("dialog", { name: "The way" });
  await expect(dialog.getByRole("img", { name: "The way" })).toBeVisible();
  await expectAccessible(theirs);
  await theirs.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // Drawn from the files of this server, which was asked for the page of the link and nothing more.
  expect(asked.some((url) => SHOWS.test(url))).toBe(true);
  expect(asked.filter((url) => url.includes("/sandbox/"))).toEqual([]);
  expect(elsewhere(asked)).toEqual([]);
  expect(ofTheApi(asked)).toEqual(["/api/shared/{secret}"]);
  expect(sockets).toEqual([]);
});

test("a source that names another site is a picture that asks for nothing, and one with a mistake is its source", async ({
  page,
  browser,
}) => {
  const sink = await Sink.open();
  try {
    const held = `${sink.address}/held`;
    const smuggling = [
      `%%{init: {"securityLevel": "loose", "htmlLabels": true, "themeCSS": "@import url(${held}/sheet)"}}%%`,
      "flowchart LR",
      `A["<img src=${held}/picture onerror=document.title='ran'>"] --> B["<script>document.title='ran'</script>"]`,
      `B --> C["<foreignObject><iframe src=${held}/frame></iframe></foreignObject>"]`,
      `D@{ img: "${held}/shape", label: "D" } --> A`,
      "click A call alert()",
      `click B href "javascript:document.title='ran'"`,
      `click C href "${held}/link" _blank`,
    ].join("\n");
    const wrong = `${FLOW} -->`;
    const {
      page: theirs,
      asked,
      opened,
    } = await visitMarkdown(page, browser, [fence(smuggling), fence(wrong)].join("\n\n"));
    const text = theirs.getByRole("main");
    await expect(picture(theirs)).toHaveCount(1);
    // The one that cannot be drawn: its source, one line, and nothing to try.
    await expect(
      text.getByText("This diagram has a mistake in it, so it cannot be drawn."),
    ).toBeVisible();
    await expect(text.locator("pre code")).toHaveText(wrong);
    await expect(theirs.getByRole("button", { name: "Try again" })).toHaveCount(0);

    // A press on the picture shows it large, and a press on that makes it larger. Neither leads anywhere.
    const address = theirs.url();
    await picture(theirs).click();
    const large = theirs.getByRole("dialog").getByRole("button", { name: /Show it larger/ });
    await large.click();
    await expect(theirs.getByRole("dialog").locator("img")).toBeVisible();
    await expect(
      theirs.locator("main, [role=dialog]").locator("a, script, iframe, foreignObject, [onerror]"),
    ).toHaveCount(0);

    // A page of that server reaches it. Whatever the picture was going to ask for, it asked before.
    await afterTheSameRoad(
      theirs,
      sink,
      `<img src="${sink.address}/free/picture">`,
      "/free/picture",
    );
    expect(sink.heard.filter((heard) => heard.startsWith("/held"))).toEqual([]);
    expect(await theirs.title()).not.toBe("ran");
    expect(theirs.url()).toBe(address);
    expect(opened).toEqual([]);
    expect(elsewhere(asked)).toEqual([]);
  } finally {
    sink.close();
  }
});

test("a public page without such a block never asks for what shows one", async ({
  page,
  browser,
}) => {
  const { page: theirs, asked } = await visitMarkdown(page, browser, "```js\nlet a = 1\n```");
  await expect(theirs.getByRole("main").locator("pre code")).toHaveText("let a = 1");
  // A request of the test's own, after the page was drawn: what the page asked for by itself came before.
  expect(await theirs.evaluate("fetch(location.href).then((answer) => answer.status)")).toBe(200);
  expect(asked.filter((url) => SHOWS.test(url))).toEqual([]);
});

test("a visitor reads code in the colours of the editor, and folds a toggle", async ({
  page,
  browser,
}) => {
  const markdown = [
    "```js\nlet a = 1\n```",
    "<details><summary>More</summary>\n\nBelow it\n\n</details>",
    "After it",
  ].join("\n\n");
  const { page: theirs } = await visitMarkdown(page, browser, markdown);
  const text = theirs.getByRole("main");
  // The words of the language are pieces of their kind, and the code is what was typed.
  const code = text.locator("pre code");
  await expect(code.locator(".tok-keyword")).toHaveText("let");
  await expect(code).toHaveText("let a = 1");
  // A toggle begins open. A press folds what is below it, and nothing else.
  const twist = text.getByRole("button", { name: "Show what is below" });
  await expect(twist).toHaveAttribute("aria-expanded", "true");
  await expect(text.getByText("Below it")).toBeVisible();
  await twist.click();
  await expect(twist).toHaveAttribute("aria-expanded", "false");
  await expect(text.getByText("Below it")).toBeHidden();
  await expect(text.getByText("After it")).toBeVisible();
  await expectAccessible(theirs);
  await twist.press("Enter");
  await expect(text.getByText("Below it")).toBeVisible();
});

test("where what draws a diagram cannot be fetched, the visitor has its source and can try again", async ({
  page,
  browser,
}) => {
  const { page: theirs } = await visitMarkdown(page, browser, fence(FLOW));
  await expect(picture(theirs)).toBeVisible();
  // The same page once more, on a network that loses the file.
  await theirs.route(/shownParts/, (route) => route.abort());
  await theirs.reload();
  const text = theirs.getByRole("main");
  await expect(text.getByText("This diagram could not be drawn.")).toBeVisible();
  await expect(text.locator("pre code")).toHaveText(FLOW);
  await expect(picture(theirs)).toHaveCount(0);
  await theirs.unroute(/shownParts/);
  await theirs.getByRole("button", { name: "Try again" }).click();
  await expect(picture(theirs)).toBeVisible();
  await expect(text.locator("pre")).toHaveCount(0);
});

test("the file of each worker comes with the policy of the app's own pages", async ({
  page,
  browser,
}) => {
  // A worker has no policy but the one that its own file is served with. A page with a diagram and
  // with code starts both: the one that draws and the one that reads code.
  const markdown = [fence(FLOW), "```js\nlet a = 1\n```"].join("\n\n");
  const { page: theirs } = await visitMarkdown(page, browser, markdown);
  await expect(picture(theirs)).toBeVisible();
  await expect(theirs.getByRole("main").locator("pre code .tok-keyword")).toHaveText("let");
  const files = theirs.workers().map((worker) => new URL(worker.url()).pathname);
  expect(new Set(files).size).toBe(2);

  const policyOf = async (path: string): Promise<string | undefined> => {
    const answer = await theirs.request.get(path);
    expect(answer.status(), path).toBe(200);
    return answer.headers()["content-security-policy"];
  };
  const ours = await policyOf(new URL(theirs.url()).pathname);
  expect(ours).toContain("default-src 'self'");
  for (const file of files) {
    expect(file).toMatch(/^\/assets\/worker-/);
    expect(await policyOf(file), file).toBe(ours);
  }
});
