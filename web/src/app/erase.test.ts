import { clear } from "idb-keyval";
import { beforeEach, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { readStored, writeStored } from "@/lib/storage";
import { signedIn } from "@/test/people";

import { eraseLocalData } from "./erase";
import { queryClient } from "./query-client";

vi.mock("idb-keyval", () => ({ clear: vi.fn(() => Promise.resolve()) }));

beforeEach(() => {
  queryClient.setQueryData(keys.session, signedIn());
  writeStored("last-workspace", "family");
});

it("erases the query cache, IndexedDB and what is stored under the prefix", async () => {
  await eraseLocalData();
  expect(queryClient.getQueryCache().getAll()).toEqual([]);
  expect(clear).toHaveBeenCalledOnce();
  expect(readStored("last-workspace")).toBeNull();
});

it("erases the rest when there is no IndexedDB, as in a private window", async () => {
  vi.mocked(clear).mockRejectedValueOnce(new DOMException("no database", "InvalidStateError"));
  await eraseLocalData();
  expect(queryClient.getQueryCache().getAll()).toEqual([]);
  expect(readStored("last-workspace")).toBeNull();
});
