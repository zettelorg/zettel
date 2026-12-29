import { expect, it } from "vitest";

import { deferred } from "@/test/deferred";

import { allFetched, fetched } from "./fetched-code";

/** Whether `waiting` is over, after every promise that is ready has been followed. */
async function isOver(waiting: Promise<void>): Promise<boolean> {
  let over = false;
  void waiting.then(() => (over = true));
  await new Promise((resolve) => setTimeout(resolve, 0));
  return over;
}

it("fetches when it is called, each time, and gives what was fetched", async () => {
  let times = 0;
  const code = fetched(() => Promise.resolve({ Screen: (times += 1) }));
  expect(times).toBe(0);
  expect(await code()).toEqual({ Screen: 1 });
  expect(await code()).toEqual({ Screen: 2 });
});

it("is waited for until it is there, with what it asks for when it arrives", async () => {
  const arrived: string[] = [];
  const [shellArrives, treeArrives] = [deferred(), deferred()];
  const tree = fetched(() => treeArrives.promise.then(() => arrived.push("tree")));
  const shell = fetched(async () => {
    await shellArrives.promise;
    arrived.push("shell");
    void tree();
  });
  void shell();
  const all = allFetched();
  expect(await isOver(all)).toBe(false);
  shellArrives.resolve();
  // The shell is there, and what it has asked for is not.
  expect(await isOver(all)).toBe(false);
  treeArrives.resolve();
  await all;
  expect(arrived).toEqual(["shell", "tree"]);
});

it("is over when it fails, and whoever asked hears of that", async () => {
  const arrives = deferred();
  const code = fetched(() => arrives.promise);
  const asked = code();
  asked.catch(() => undefined);
  const all = allFetched();
  expect(await isOver(all)).toBe(false);
  arrives.reject(new Error("offline"));
  await all;
  await expect(asked).rejects.toThrow("offline");
});
