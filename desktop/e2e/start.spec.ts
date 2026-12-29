import { readFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

import { dataWith, run, World } from "./support/app.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("--version prints the version and opens nothing", async () => {
  const server = await world.server();
  const ended = await run(await dataWith([server.origin]), ["--version"]);
  const manifest: unknown = JSON.parse(
    readFileSync(new URL("../package.json", import.meta.url), "utf8"),
  );
  expect(ended.code).toBe(0);
  expect(manifest).toMatchObject({ version: ended.out.trim() });
  expect(server.asked).toEqual([]);
});

for (const wall of [
  "--no-sandbox",
  "--disable-web-security",
  "--ignore-certificate-errors",
  "--allow-running-insecure-content",
]) {
  test(`the app does not start with ${wall}`, async () => {
    const server = await world.server();
    const ended = await run(await dataWith([server.origin]), [wall]);
    expect(ended.code).toBe(2);
    expect(ended.err).toContain(`Zettel does not start with ${wall}`);
    expect(server.asked).toEqual([]);
  });
}
