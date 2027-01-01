import { Buffer } from "node:buffer";
import { crc32, deflateSync } from "node:zlib";

import { expect, type Locator, type Page } from "@playwright/test";

import { upload, write } from "./public-links-page.ts";
import { call, claim, signIn, workspaceId } from "./support/app.ts";
import { startThreadOn } from "./support/comments.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

/**
 * A page that is much longer than the window, with one thing of each kind far down, and how the tests of
 * `view-stays` tell that its view has not moved: not by so much as a part of a pixel, and not for a moment either.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** Brings Ana to her workspace. The first test of a server sets it up. */
export async function arrive(page: Page): Promise<void> {
  const { body } = await call(page, "GET /api/session");
  if (JSON.stringify(body).includes("setup_required")) await claim(page, ana, "Family");
  else await signIn(page, ana);
}

const big = (value: number): Buffer => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(value);
  return bytes;
};

/** A grey picture of this size. */
function picture(width: number, height: number): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    return Buffer.concat([big(data.length), body, big(crc32(body))]);
  };
  const line = Buffer.concat([Buffer.alloc(1), Buffer.alloc(width, 150)]);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", Buffer.concat([big(width), big(height), Buffer.from([8, 0, 0, 0, 0])])),
    chunk("IDAT", deflateSync(Buffer.concat(Array.from({ length: height }, () => line)))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const lines = (name: string, many: number): string[] =>
  Array.from({ length: many }, (_, n) => `Line ${name}${n} of many, which says nothing else.`);

export const COMMENTED = "some words with a comment";

/** Makes the page, and answers with its address. */
export async function longPage(page: Page): Promise<string> {
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const other = await makePage(page, "Elsewhere", space);
  const id = await makePage(page, "A long page", space);
  const photo = await upload(page, id, "photo.png", picture(600, 300), "image/png");
  const notes = await upload(page, id, "notes.txt", Buffer.from("Notes"), "text/plain");
  await write(
    page,
    id,
    [
      ...lines("a", 40),
      `![A lake](zettel:file/${photo})`,
      `[notes.txt](zettel:file/${notes})`,
      "---",
      `[Elsewhere](zettel:page/${other})`,
      "```js\nlet first = 1;\nlet second = 2;\n```",
      "- [ ] Water the plants",
      "| Who | What |\n| --- | --- |\n| Ana | Milk |\n| Bob | Bread |",
      "```mermaid\ngraph TD; Begin-->End\n```",
      "```html preview\n<h1>Shown</h1>\n```",
      '[A film](https://www.youtube.com/watch?v=aqz-KE-bpKQ "embed")',
      `Here are ${COMMENTED} on them.`,
      "> Somebody said so",
      ...lines("b", 40),
    ].join("\n\n"),
  );
  const workspace_id = await workspaceId(page, "family");
  await startThreadOn(page, { workspace_id, page_id: id }, COMMENTED, "Which ones?");
  return pageAddress(id);
}

export const text = (page: Page) => page.getByRole("textbox", { name: "Page text" });
export const block = (page: Page, kind: string) =>
  page.locator(`.ProseMirror > [data-block="${kind}"]`);
export const kindOf = (page: Page, kind: string) =>
  page.locator(`.ProseMirror > [data-kind="${kind}"]`);

/** Opens the page as somebody does who comes to read: nothing of it has had the focus. */
export async function read(page: Page, address: string): Promise<void> {
  await page.goto("about:blank");
  await page.goto(address);
  await expect(text(page)).toContainText("Line b39");
  // The last things that are drawn.
  await expect(block(page, "codeBlock").locator("img, svg, iframe").first()).toBeVisible();
}

/** What scrolls. As text, like all that runs in the page: these tests know no types of a browser. */
const MAIN = "document.querySelector('main')";

/**
 * In the page: `seen.y()` is where on the screen the first block stands that begins in the window. That says where
 * the view is also when a panel opens beside the text, which makes its lines longer and the page higher.
 */
const LOOK = `(() => {
  const main = ${MAIN};
  const top = main.getBoundingClientRect().top;
  const blocks = [...document.querySelectorAll(".ProseMirror > *")];
  const block = blocks.find((one) => one.getBoundingClientRect().top >= top) ?? main;
  window.seen?.end();
  const places = [];
  const y = () => block.getBoundingClientRect().top;
  const hear = () => places.push(y());
  main.addEventListener("scroll", hear);
  window.seen = { y, places, end: () => main.removeEventListener("scroll", hear) };
})()`;

/** Waits until that has been in the same place for so many pictures of the page. */
const STILL = `new Promise((end) => {
  let [was, same] = [NaN, 0];
  const look = () => {
    const now = window.seen.y();
    same = now === was ? same + 1 : 0;
    was = now;
    if (same === 20) end(now);
    else requestAnimationFrame(look);
  };
  look();
})`;

/**
 * Brings a thing to the middle of the window, as somebody does who reads on. It does so until nothing is left to
 * do: what is above it may be drawn for the first time meanwhile.
 */
export async function goTo(thing: Locator): Promise<void> {
  const page = thing.page();
  await expect(async () => {
    const box = await thing.boundingBox();
    if (box === null) throw new Error("It is not drawn");
    const by = Math.round(box.y + box.height / 2 - (page.viewportSize()?.height ?? 0) / 2);
    await page.evaluate(`${MAIN}.scrollTop += ${by}`);
    await page.evaluate(LOOK);
    await page.evaluate(STILL);
    expect(Math.abs(by)).toBeLessThan(2);
  }).toPass({ timeout: 15_000 });
}

/**
 * Does something, and answers with how many pixels the text was away from where it stood, each time that the page
 * scrolled and at the end: nothing, if the view stayed.
 */
export async function movesDuring(page: Page, act: () => Promise<void>): Promise<number[]> {
  await page.evaluate(LOOK);
  const before = Number(await page.evaluate(STILL));
  const top = Number(await page.evaluate(`${MAIN}.scrollTop`));
  expect(top, "the page has to be scrolled, or nothing could move it").toBeGreaterThan(300);
  await act();
  const after = Number(await page.evaluate(STILL));
  const places = await page.evaluate<number[]>("window.seen.places");
  return [...places, after].map((y) => y - before).filter((by) => by !== 0);
}

/**
 * Presses as a hand does, which takes longer than the browser needs to give the focus and to tell where its caret is. A
 * button that is down and up in no time leaves that no moment to go wrong in.
 */
export async function press(thing: Locator): Promise<void> {
  const page = thing.page();
  await thing.hover();
  await page.mouse.down();
  await page.evaluate(STILL);
  await page.mouse.up();
}
