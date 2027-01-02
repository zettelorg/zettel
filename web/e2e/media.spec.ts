import { Buffer } from "node:buffer";

import { expect, test, type Page } from "@playwright/test";

import { link, upload, visitor, write } from "./public-links-page.ts";
import { claim } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** Two seconds of a quiet tone: a sound that every browser plays, written out here. */
function tone(): Buffer {
  const [rate, seconds] = [8000, 2];
  const data = Buffer.alloc(rate * seconds * 2);
  for (let at = 0; at < rate * seconds; at += 1) {
    data.writeInt16LE(Math.round(Math.sin(at / 5) * 300), at * 2);
  }
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

/** Plays it from its middle to its end, muted, which a browser lets a page do by itself. Answers with how long it is. */
async function play(page: Page, name: string): Promise<number> {
  const length = await page.evaluate(`new Promise((done, fail) => {
    const sound = document.querySelector('audio[aria-label="${name}"]');
    sound.muted = true;
    sound.addEventListener("error", () => fail(new Error("It cannot be played")));
    sound.addEventListener("ended", () => done(sound.duration));
    sound.currentTime = 1.5;
    sound.play().catch(fail);
  })`);
  return Number(length);
}

test("a sound that was uploaded plays in the page, for who writes it and for a visitor", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const id = await makePage(page, "Memos", space);
  const sound = await upload(page, id, "memo.wav", tone(), "audio/wav");
  // One that says it is a sound by its first bytes, and has none.
  const broken = await upload(page, id, "broken.mp3", Buffer.from("ID3 and nothing"), "audio/mpeg");
  const text = `Two memos\n\n[memo.wav](zettel:file/${sound})\n\n[broken.mp3](zettel:file/${broken})`;
  await write(page, id, text);
  await page.goto(pageAddress(id));
  const player = page.getByLabel("memo.wav", { exact: true });
  await expect(player).toBeVisible();
  expect(await play(page, "memo.wav")).toBeCloseTo(2, 1);
  await expect(page.getByText("This file could not be played here")).toHaveCount(1);
  await expect(page.getByRole("link", { name: "Download broken.mp3" })).toBeVisible();
  await expectAccessible(page);

  const { address } = await link(page, id, "page");
  const theirs = await visitor(browser);
  await theirs.page.goto(address);
  const shared = theirs.page.getByLabel("memo.wav", { exact: true });
  await expect(shared).toBeVisible();
  expect(await play(theirs.page, "memo.wav")).toBeCloseTo(2, 1);
  expect(theirs.asked.filter((one) => one.includes(sound)).length).toBeGreaterThan(0);
  await theirs.page.context().close();
});
