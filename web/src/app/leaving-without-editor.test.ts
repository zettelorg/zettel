import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { holdWork, unsavedWork } from "@/editor";
import { leaveFor } from "@/lib/leave";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { othersLetGo } from "./pages-closed";
import { queryClient } from "./query-client";
import { mayDeleteAccount, signOut } from "./session";
import { askTabs } from "./tabs";

// The server has another version by now, or the connection is gone: the file never comes.
vi.mock("@/editor/editor", () => {
  throw new TypeError("Failed to fetch dynamically imported module");
});
vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));
vi.mock("./tabs", async (original) => ({ ...(await original()), askTabs: vi.fn() }));

const nowhere = { pages: 0, uploads: 0, silent: 0 };
const page = testId("PageId", 1);
const value = { page, text: "12" };

/** What the browser asks, and what the person answers. */
const confirm = vi.fn<(question?: string) => boolean>();

beforeEach(() => {
  freshQueryClient();
  queryClient.setQueryData(keys.session, signedIn());
  mockApi({ "POST /api/auth/logout": () => null });
  vi.mocked(leaveFor).mockReset();
  vi.mocked(askTabs).mockReset().mockResolvedValue(nowhere);
  confirm.mockReset();
  vi.stubGlobal("confirm", confirm);
});

/** Each way out of the browser, with whether the person has gone it. */
const ways = [
  [
    "signs out",
    /If you sign out now/,
    async () => {
      await signOut();
      return vi.mocked(leaveFor).mock.calls.length > 0;
    },
  ],
  ["deletes their account", /If you delete your account now/, mayDeleteAccount],
  ["signs in after somebody else", /somebody else/, othersLetGo],
] as const;

describe.each(ways)("whoever %s without the code of the editor", (_way, question, go) => {
  const unsaved = [
    ["a value of this tab", () => holdWork("a value", value)],
    [
      "something in another tab",
      () => void vi.mocked(askTabs).mockResolvedValue({ ...nowhere, pages: 1 }),
    ],
    [
      "something in a tab that does not answer",
      () => void vi.mocked(askTabs).mockResolvedValue({ ...nowhere, silent: 1 }),
    ],
  ] as const;

  it.each(unsaved)("is asked about %s, and can stay", async (_what, leave) => {
    leave();
    confirm.mockReturnValue(false);
    expect(await go()).toBe(false);
    expect(confirm).toHaveBeenCalledExactlyOnceWith(expect.stringMatching(question));
    expect(leaveFor).not.toHaveBeenCalled();
    holdWork("a value", null);
  });

  it.each(unsaved)("is asked about %s, and can go", async (_what, leave) => {
    leave();
    confirm.mockReturnValue(true);
    expect(await go()).toBe(true);
    expect(confirm).toHaveBeenCalledTimes(1);
    holdWork("a value", null);
  });

  it("is asked nothing when nothing is unsaved", async () => {
    expect(await go()).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("is asked nothing when it is saved a moment later", async () => {
    holdWork("a value", value);
    const gone = go();
    setTimeout(() => holdWork("a value", null), 50);
    expect(await gone).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });
});

it("another tab is told what is unsaved here", () => {
  expect(unsavedWork()).toEqual({ pages: 0, uploads: 0 });
  holdWork("a value", value);
  holdWork("another value", value);
  expect(unsavedWork()).toEqual({ pages: 1, uploads: 0 });
  holdWork("a value", null);
  holdWork("another value", null);
  expect(unsavedWork()).toEqual({ pages: 0, uploads: 0 });
});

it("whoever has signed out all the same is not asked once more by the tab", async () => {
  holdWork("a value", value);
  confirm.mockReturnValue(true);
  await signOut();
  expect(leaveFor).toHaveBeenCalledTimes(1);
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  expect(leaving.defaultPrevented).toBe(false);
});
