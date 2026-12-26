import { afterEach, expect, it, vi } from "vitest";

import { onErase, runErasers } from "./erasers";

afterEach(() => runErasers().catch(() => undefined));

it("runs each eraser once, and waits for it", async () => {
  const done: string[] = [];
  onErase(async () => {
    await Promise.resolve();
    done.push("drafts");
  });
  onErase(() => done.push("socket"));
  await runErasers();
  expect(done.sort()).toEqual(["drafts", "socket"]);
  await runErasers();
  expect(done).toHaveLength(2);
});

it("does not run one that was taken back", async () => {
  const eraser = vi.fn();
  onErase(eraser)();
  await runErasers();
  expect(eraser).not.toHaveBeenCalled();
});

it("runs the others when one fails, and then says so", async () => {
  const other = vi.fn();
  onErase(() => Promise.reject(new Error("disk")));
  onErase(() => {
    throw new Error("bug");
  });
  onErase(other);
  await expect(runErasers()).rejects.toThrow("disk");
  expect(other).toHaveBeenCalledOnce();
});
