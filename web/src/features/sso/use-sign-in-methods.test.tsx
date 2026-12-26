import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { StartSso } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { leaveForProvider } from "./leave";
import { freshQueryClient } from "@/test/render-app";

import { authorize, hookWrapper, inviteToken } from "./testing";
import { useSignInMethods, useStartSso } from "./use-sign-in-methods";

vi.mock("./leave");

const START = "POST /api/auth/sso/{provider}/start";

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
});

const link = { provider: "oidc", name: "authentik", purpose: { purpose: "link" } } as const;
const busy = (hook: { current: ReturnType<typeof useStartSso> }) => hook.current.busyWith !== null;

function startHook() {
  return renderHook(() => useStartSso(), { wrapper: hookWrapper() });
}

describe("starting a sign-in at the provider", () => {
  const purposes: StartSso[] = [
    { purpose: "sign_in", return_to: "/w/family" },
    { purpose: "again", return_to: "/account/security" },
    { purpose: "invite", token: inviteToken },
    { purpose: "link" },
    { purpose: "password_link", email: "ana@home.example", password: " two  spaces " },
  ];

  it.each(purposes)(
    "sends exactly $purpose, and leaves for the address in the answer",
    async (purpose) => {
      const api = mockApi({ [START]: () => ({ url: authorize }) });
      const { result } = startHook();

      act(() => result.current.start({ ...link, purpose, how: "assign" }));

      await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
      expect(api.calls(START)).toEqual([{ path: { provider: "oidc" }, query: {}, body: purpose }]);
      const [to, how] = vi.mocked(leaveForProvider).mock.calls[0] ?? [];
      expect(to?.href).toBe(authorize);
      expect(how).toBe("assign");
      expect(result.current.failure).toBeNull();
    },
  );

  it("is busy from the click until the page is gone, so that nothing starts twice", async () => {
    const answer = deferred();
    const api = mockApi({
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    const { result } = startHook();
    expect(busy(result)).toBe(false);

    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() => expect(busy(result)).toBe(true));
    act(() => result.current.start({ ...link, how: "assign" }));

    answer.resolve();
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    // The browser is on its way out. A second click must not ask for a second attempt.
    expect(busy(result)).toBe(true);
    act(() => result.current.start({ ...link, how: "assign" }));
    expect(api.calls(START)).toHaveLength(1);
  });

  it.each(["javascript:alert(document.cookie)", "http://sso.example.org/authorize", "/authorize"])(
    "does not follow %s, and says that the address was refused",
    async (url) => {
      mockApi({ [START]: () => ({ url }) });
      const { result } = startHook();

      act(() => result.current.start({ ...link, how: "assign" }));

      await waitFor(() => expect(result.current.failure).toMatch(/not a safe address/));
      expect(result.current.failure).not.toContain(url);
      expect(leaveForProvider).not.toHaveBeenCalled();
      expect(busy(result)).toBe(false);
    },
  );

  it("says that the provider does not answer, and can be tried again", async () => {
    const api = mockApi({ [START]: () => apiFailure("unavailable") });
    const { result } = startHook();

    act(() => result.current.start({ ...link, how: "assign" }));

    await waitFor(() =>
      expect(result.current.failure).toMatch(/^Right now authentik does not answer\./),
    );
    expect(leaveForProvider).not.toHaveBeenCalled();
    expect(busy(result)).toBe(false);

    api.mock({ [START]: () => ({ url: authorize }) });
    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(result.current.failure).toBeNull();
  });

  it("says a failure nobody foresaw next to the button as well, and leaves a session that ended to the dialog", async () => {
    const api = mockApi({ [START]: () => apiFailure("internal") });
    const { result } = startHook();
    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() =>
      expect(result.current.failure).toBe("Something went wrong on the server. Try again."),
    );

    api.mock({ [START]: () => apiFailure("rate_limited", { retryAfter: 30 }) });
    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() =>
      expect(result.current.failure).toBe("Too many attempts. Wait 30 seconds, then try again."),
    );

    api.mock({ [START]: () => apiFailure("reauthenticate") });
    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() => expect(result.current.refusal).toBe("reauthenticate"));
    expect(result.current.failure).toBeNull();
  });

  it("does not leave once the person has said to stay", async () => {
    const answer = deferred();
    const api = mockApi({
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    const { result } = startHook();

    act(() => result.current.start({ ...link, how: "replace" }));
    await waitFor(() => expect(busy(result)).toBe(true));
    act(() => result.current.stay());
    await waitFor(() => expect(busy(result)).toBe(false));
    answer.resolve();
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    // Long enough for the answer to have been followed, had it still been wanted.
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(leaveForProvider).not.toHaveBeenCalled();
    expect(busy(result)).toBe(false);
  });

  it("says nothing of a failure that comes after the person has said to stay", async () => {
    const answer = deferred();
    mockApi({
      [START]: async () => {
        await answer.promise;
        return apiFailure("unavailable");
      },
    });
    const { result } = startHook();
    act(() => result.current.start({ ...link, how: "replace" }));
    await waitFor(() => expect(busy(result)).toBe(true));
    act(() => result.current.stay());

    answer.resolve();
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(result.current.failure).toBeNull();
    expect(result.current.tried).toBe(false);
  });

  it("is ready again when Back brings the page out of the browser's memory", async () => {
    mockApi({ [START]: () => ({ url: authorize }) });
    const { result } = startHook();
    act(() => result.current.start({ ...link, how: "assign" }));
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(busy(result)).toBe(true);

    act(() => void window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));

    await waitFor(() => expect(busy(result)).toBe(false));
  });

  it("keeps a typed password out of the cache of requests, while it asks and afterwards", async () => {
    const answer = deferred();
    mockApi({
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    const wrapper = hookWrapper();
    const cache = freshQueryClient().getMutationCache();
    const kept = () => JSON.stringify(cache.getAll().map(({ state }) => state));
    const { result } = renderHook(() => useStartSso(), { wrapper });
    const purpose = {
      purpose: "password_link",
      email: "ana@home.example",
      password: "hunter2 hunter2",
    } as const;

    act(() => result.current.start({ ...link, purpose, how: "assign" }));
    await waitFor(() => expect(busy(result)).toBe(true));
    expect(kept()).not.toContain("hunter2");

    answer.resolve();
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(kept()).not.toContain("hunter2");
    // Nothing of the request outlives it.
    await waitFor(() => expect(cache.getAll()).toEqual([]));
    expect(busy(result)).toBe(true);
  });

  it("runs what has to be forgotten just before the page is left", async () => {
    mockApi({ [START]: () => ({ url: authorize }) });
    const { result } = startHook();
    const forget = vi.fn(() => expect(leaveForProvider).not.toHaveBeenCalled());

    act(() => result.current.start({ ...link, how: "assign", beforeLeaving: forget }));

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(forget).toHaveBeenCalledOnce();
  });
});

describe("what the sign-in page offers", () => {
  it("is asked once, and not again while the answer is fresh", async () => {
    const api = mockApi({
      "GET /api/auth/methods": () => ({
        password: "everyone",
        new_accounts: "invited",
        providers: [],
        redirect_to: null,
      }),
    });
    const wrapper = hookWrapper();
    const first = renderHook(() => useSignInMethods(), { wrapper });
    await waitFor(() => expect(first.result.current.data?.password).toBe("everyone"));
    renderHook(() => useSignInMethods(), { wrapper });
    expect(api.calls("GET /api/auth/methods")).toHaveLength(1);
  });
});
