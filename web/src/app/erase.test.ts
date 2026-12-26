import { clear } from "idb-keyval";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { onErase } from "@/lib/erasers";
import { choseToStay, markSignedOut, rememberStay, signedOutHere } from "@/lib/signed-out";
import { readStored, writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";
import { aPerson, signedIn } from "@/test/people";

import {
  claimBrowser,
  comparePerson,
  diskOwner,
  eraseLocalData,
  eraseMemory,
  eraseSavedData,
} from "./erase";
import { queryClient } from "./query-client";

vi.mock("idb-keyval", () => ({ clear: vi.fn(() => Promise.resolve()) }));

const ana = aPerson();
const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });

/** A browser whose database opens, or fails to open as named. */
function database(failure?: string) {
  const open = () => {
    const request = Object.assign(new EventTarget(), {
      result: { close: vi.fn() },
      error: failure === undefined ? null : new DOMException("no", failure),
    });
    queueMicrotask(() => request.dispatchEvent(new Event(failure ? "error" : "success")));
    return request;
  };
  vi.stubGlobal("indexedDB", { open, deleteDatabase: vi.fn() });
}

beforeEach(async () => {
  vi.mocked(clear).mockReset().mockResolvedValue();
  database();
  await claimBrowser(ana);
  vi.mocked(clear).mockClear();
  queryClient.setQueryData(keys.session, signedIn());
  writeStored("last-workspace", "family");
});

describe("eraseLocalData", () => {
  it("erases memory, IndexedDB, local storage and what features registered", async () => {
    const drafts = vi.fn();
    onErase(drafts);
    await eraseLocalData();
    expect(drafts).toHaveBeenCalledOnce();
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(clear).toHaveBeenCalledOnce();
    expect(Object.keys(window.localStorage)).toEqual([]);
  });

  it.each(["InvalidStateError", "SecurityError"])(
    "erases the rest when the browser has no database to open (%s)",
    async (name) => {
      database(name);
      await eraseLocalData();
      expect(clear).not.toHaveBeenCalled();
      expect(readStored("last-workspace")).toBeNull();
    },
  );

  it("does the same when there is no IndexedDB at all", async () => {
    vi.unstubAllGlobals();
    await eraseLocalData();
    expect(readStored("last-workspace")).toBeNull();
  });

  it("fails when a database is there and could not be emptied", async () => {
    vi.mocked(clear).mockRejectedValue(new DOMException("closing", "InvalidStateError"));
    await expect(eraseLocalData()).rejects.toThrow("closing");
    expect(queryClient.getQueryCache().getAll()).toEqual([]);

    database("UnknownError");
    await expect(eraseLocalData()).rejects.toMatchObject({ name: "UnknownError" });
  });
});

describe("eraseMemory", () => {
  it("leaves the disk to whoever it belongs to", async () => {
    const socket = vi.fn();
    onErase(socket);
    await eraseMemory();
    expect(socket).toHaveBeenCalledOnce();
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(readStored("last-workspace")).toBe("family");
    expect(clear).not.toHaveBeenCalled();
  });
});

describe("comparePerson", () => {
  it.each([
    [null, null, "nobody"],
    [null, "ana", "arrived"],
    ["ana", "ana", "same"],
    ["ana", null, "gone"],
    ["ana", "bob", "replaced"],
  ] as const)("a page for %j in a browser that is now %j's: %s", (mine, now, outcome) => {
    expect(comparePerson(mine, now)).toBe(outcome);
  });
});

describe("claimBrowser", () => {
  it("leaves the same person's data alone", async () => {
    await claimBrowser(ana);
    expect(readStored("last-workspace")).toBe("family");
    expect(clear).not.toHaveBeenCalled();
  });

  it("ends the notes about staying signed out, also when the same person comes back", async () => {
    // Ana's session ran out. She said "Stay here" and then signed in again in this tab.
    markSignedOut();
    rememberStay();
    await claimBrowser(ana);
    expect(signedOutHere()).toBe(false);
    expect(choseToStay()).toBe(false);
    expect(readStored("last-workspace")).toBe("family");
  });

  it("erases what another person left, before anything of it can be read", async () => {
    await claimBrowser(bob);
    expect(readStored("last-workspace")).toBeNull();
    expect(clear).toHaveBeenCalledOnce();
    writeStored("last-workspace", "work");
    await claimBrowser(bob);
    expect(readStored("last-workspace")).toBe("work");
  });

  // A tab of the last person that was slow to go, for example.
  it("erases what was written after an erase, when the disk was nobody's", async () => {
    await eraseLocalData();
    writeStored("last-workspace", "late");
    vi.mocked(clear).mockClear();
    await claimBrowser(bob);
    expect(readStored("last-workspace")).toBeNull();
    expect(clear).toHaveBeenCalledOnce();
    expect(diskOwner()).toBe(bob.user_id);
  });

  it("tries again next time when it could not erase", async () => {
    vi.mocked(clear).mockRejectedValueOnce(new Error("disk"));
    await expect(claimBrowser(bob)).rejects.toThrow("disk");
    await claimBrowser(bob);
    expect(clear).toHaveBeenCalledTimes(2);
  });

  it("still knows the person after a sign-out that did not reach the server", async () => {
    await eraseSavedData();
    expect(readStored("last-workspace")).toBeNull();
    vi.mocked(clear).mockClear();
    await claimBrowser(bob);
    expect(clear).toHaveBeenCalledOnce();
  });
});
