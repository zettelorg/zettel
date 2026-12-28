import { expect, it } from "vitest";

import { allFetched, fetched } from "./fetched-code";

const soon = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

it("fetches when it is called, each time, and gives what was fetched", async () => {
  let times = 0;
  const code = fetched(() => Promise.resolve({ Screen: (times += 1) }));
  expect(times).toBe(0);
  expect(await code()).toEqual({ Screen: 1 });
  expect(await code()).toEqual({ Screen: 2 });
});

it("is waited for until it is there, with what it asks for when it arrives", async () => {
  const arrived: string[] = [];
  const tree = fetched(() => soon(20).then(() => arrived.push("tree")));
  const shell = fetched(async () => {
    await soon(10);
    arrived.push("shell");
    void tree();
  });
  void shell();
  await allFetched();
  expect(arrived).toEqual(["shell", "tree"]);
});

it("is over when it fails, and whoever asked hears of that", async () => {
  const code = fetched(() => soon(10).then(() => Promise.reject(new Error("offline"))));
  const asked = code();
  asked.catch(() => undefined);
  await allFetched();
  await expect(asked).rejects.toThrow("offline");
});
