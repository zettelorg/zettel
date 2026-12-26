import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { waitFor } from "@testing-library/react";

import { keys } from "@/api/keys";
import { onErase } from "@/lib/erasers";
import { leaveFor } from "@/lib/leave";
import { signOutOwed } from "@/lib/signed-out";
import { apiFailure, mockApi } from "@/test/api-mock";
import { aPerson, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { claimBrowser } from "./erase";
import { queryClient } from "./query-client";
import { signOut, watchPerson } from "./session";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

/**
 * When one tab signs out, every tab erases the person's data and goes to the login page, each in its own
 * time. A login page that does not find the note finds the session, and goes straight back in.
 */
describe("the note that the server has not heard of a sign-out", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;
  beforeEach(async () => {
    freshQueryClient();
    vi.mocked(leaveFor).mockReset();
    stop = watchPerson();
    otherTab = new BroadcastChannel("zettel");
    queryClient.setQueryData(keys.session, signedIn());
    await claimBrowser(aPerson());
  });
  afterEach(() => {
    stop();
    otherTab.close();
  });

  it("is there when the other tabs hear of the sign-out, however long this one erases", async () => {
    const owed: boolean[] = [];
    otherTab.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
      if (data["person"] === null) owed.push(signOutOwed());
    });
    const api = mockApi({ "POST /api/auth/logout": () => null });
    let finish: () => void = () => undefined;
    const erased = new Promise<void>((resolve) => {
      finish = resolve;
    });
    onErase(() => erased);
    const signedOut = signOut();
    await waitFor(() => expect(owed).toHaveLength(1));
    finish();
    await signedOut;
    expect(owed).toEqual([true]);
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
  });

  describe("in a browser that keeps nothing", () => {
    beforeEach(() => {
      vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
        throw new DOMException("full", "QuotaExceededError");
      });
    });
    afterEach(() => {
      vi.restoreAllMocks();
    });

    it("cannot be left, so the server hears of it before any tab goes to the login page", async () => {
      const order: string[] = [];
      otherTab.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
        if (data["person"] === null) order.push("the other tabs");
      });
      vi.mocked(leaveFor).mockImplementation(() => void order.push("this tab leaves"));
      let answer: (ended: null) => void = () => undefined;
      const api = mockApi({
        "POST /api/auth/logout": () =>
          new Promise<null>((resolve) => {
            answer = resolve;
          }),
      });
      const signedOut = signOut();
      await waitFor(() => expect(api.calls("POST /api/auth/logout")).toHaveLength(1));
      // As long as an announcement takes to arrive.
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(order).toEqual([]);
      order.push("the server");
      answer(null);
      await signedOut;
      await waitFor(() => expect(order).toHaveLength(3));
      expect(order[0]).toBe("the server");
      expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
      expect(signOutOwed()).toBe(false);
    });

    it("erases the person's data also when the server cannot be told", async () => {
      const api = mockApi({ "POST /api/auth/logout": () => apiFailure("unavailable") });
      const erased = vi.fn(() => Promise.resolve());
      onErase(erased);
      await signOut();
      expect(erased).toHaveBeenCalled();
      expect(leaveFor).toHaveBeenCalledWith("/login?signed_out");
      expect(api.calls("POST /api/auth/logout").length).toBeGreaterThan(0);
    });
  });
});
