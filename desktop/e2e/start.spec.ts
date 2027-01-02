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

test("what the test's tool reads in the main process is there before the app begins", async () => {
  const app = await world.start(await dataWith([]));
  const loaded = await app.evaluate(() => {
    const names: unknown = Reflect.get(process, "moduleLoadList");
    return Array.isArray(names) ? names.map(String) : [];
  });
  // In the order in which Node was done with them. The second one is a module that the app asks for.
  const [read, asked] = ["NativeModule perf_hooks", "NativeModule fs/promises"];
  expect(loaded).toEqual(expect.arrayContaining([read, asked]));
  expect(loaded.indexOf(read)).toBeLessThan(loaded.indexOf(asked));
});

test("nothing follows an argument of a start that looks like an address", async () => {
  const app = await world.start(await dataWith([]));
  // As Electron tells it, which ends at once for such a start, but on Windows alone. There the program is
  // started through a shell, whose arguments these are, and that it has started is the proof.
  const address = /^[a-z][^\s:]+:/i;
  expect(
    app
      .process()
      .spawnargs.slice(0, -1)
      .filter((argument) => address.test(argument)),
  ).toEqual([]);
});
