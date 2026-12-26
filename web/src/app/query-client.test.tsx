import { onlineManager, useMutation, useQuery } from "@tanstack/react-query";
import { act, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { request } from "@/api/request";
import { apiFailure, mockApi } from "@/test/api-mock";
import { freshQueryClient } from "@/test/render-app";

import { Providers } from "./providers";
import { queryClient } from "./query-client";
import { signInPrompt, useSignInPrompt } from "./sign-in-prompt";

type Failure = ReturnType<typeof apiFailure>;
type Meta = NonNullable<Parameters<typeof useMutation>[0]["meta"]>;

async function failingWrite(failure: Failure, meta: Meta = {}) {
  mockApi({ "POST /api/auth/logout": () => failure });
  const { result } = renderHook(
    () => useMutation({ mutationFn: () => request("POST /api/auth/logout", {}), meta }),
    { wrapper: Providers },
  );
  act(() => result.current.mutate());
  await waitFor(() => expect(result.current.isError).toBe(true));
  return result.current.error;
}

async function failingRead(failure: Failure, meta: Meta = {}) {
  mockApi({ "GET /api/session": () => failure });
  const queryFn = () => request("GET /api/session", {});
  const { result } = renderHook(() => useQuery({ queryKey: ["x"], queryFn, meta }), {
    wrapper: Providers,
  });
  await waitFor(() => expect(result.current.isError).toBe(true));
}

/** What fails is a refetch, of something that is on the screen. */
const failingRefetch = (failure: Failure, meta: Meta = {}) => {
  queryClient.setQueryData(["x"], "old");
  return failingRead(failure, meta);
};

/** A toast's title. The text is on the page a second time, for screen readers. */
const toasts = (title: string) => screen.queryAllByRole("heading", { name: title, hidden: true });

afterEach(() => {
  onlineManager.setOnline(true);
});

describe("a failed request", () => {
  it.each([failingRead, failingWrite])(
    "opens the sign-in dialog when signed out (%o)",
    async (fail) => {
      freshQueryClient();
      await fail(apiFailure("unauthenticated"));
      expect(signInPrompt.isOpen()).toBe(true);
      expect(screen.queryByText(/mocked/i)).not.toBeInTheDocument();
    },
  );

  it("asks for fresh proof when an action wants the person to sign in once more", async () => {
    freshQueryClient();
    const { result } = renderHook(() => useSignInPrompt());
    await failingWrite(apiFailure("reauthenticate"));
    expect(result.current).toBe("fresh");
    act(() => signInPrompt.close());

    await failingWrite(apiFailure("unauthenticated"));
    expect(result.current).toBe("any");
  });

  it.each([failingRefetch, failingWrite])(
    "says so in a toast when nobody else will (%o)",
    async (fail) => {
      freshQueryClient();
      await fail(apiFailure("forbidden", { message: "only an owner may do this" }));
      await waitFor(() => expect(toasts("Only an owner may do this")).toHaveLength(1));
      expect(signInPrompt.isOpen()).toBe(false);
    },
  );

  it("leaves an inline error to the form, which still gets it", async () => {
    freshQueryClient();
    const error = await failingWrite(apiFailure("slug_taken", { message: "that slug is taken" }));
    expect(error).toMatchObject({ code: "slug_taken" });
    expect(toasts("That slug is taken")).toHaveLength(0);
  });

  it("leaves 'not found' to the screen when reading, and shows a toast when writing", async () => {
    freshQueryClient();
    await failingRead(apiFailure("not_found", { message: "no such page" }));
    expect(toasts("No such page")).toHaveLength(0);

    await failingWrite(apiFailure("not_found", { message: "no such group" }));
    await waitFor(() => expect(toasts("No such group")).not.toHaveLength(0));
  });

  it("leaves a first load to the screen that waits for it", async () => {
    freshQueryClient();
    await failingRead(apiFailure("forbidden", { message: "only an owner may see this" }));
    expect(toasts("Only an owner may see this")).toHaveLength(0);
  });

  it.each([[["conflict"] as const], ["all" as const]])(
    "stays quiet when %j is handled",
    async (handles) => {
      freshQueryClient();
      await failingWrite(apiFailure("conflict", { message: "already claimed" }), { handles });
      expect(toasts("Already claimed")).toHaveLength(0);
    },
  );

  it("still opens the sign-in dialog for a form that shows every failure but that one", async () => {
    freshQueryClient();
    const meta = { handles: "form" } as const;
    await failingWrite(apiFailure("unauthenticated"), meta);
    expect(signInPrompt.isOpen()).toBe(true);

    await failingWrite(apiFailure("forbidden", { message: "only an owner may do this" }), meta);
    expect(toasts("Only an owner may do this")).toHaveLength(0);
  });

  it("shows the same message once, however many requests fail with it", async () => {
    freshQueryClient();
    mockApi({
      "GET /api/session": () => apiFailure("unavailable"),
      "POST /api/auth/logout": () => apiFailure("unavailable"),
    });
    const send = () => request("POST /api/auth/logout", {});
    const read = () => request("GET /api/session", {});
    queryClient.setQueryData(["x"], "old");
    renderHook(() => useQuery({ queryKey: ["x"], queryFn: read }), { wrapper: Providers });
    const cache = queryClient.getMutationCache();
    const write = () => cache.build(queryClient, { mutationFn: send }).execute(undefined);
    await act(() => Promise.allSettled([write(), write()]));
    const message = "Something went wrong on the server. Try again.";
    await waitFor(() => expect(toasts(message)).toHaveLength(1));
  });
});

describe("without a network", () => {
  beforeEach(() => {
    freshQueryClient();
    onlineManager.setOnline(false);
  });

  it("a write fails at once, and is not sent later behind the person's back", async () => {
    const error = await failingWrite(apiFailure("unavailable"));
    expect(error).toMatchObject({ code: "unavailable" });
    expect(queryClient.isMutating()).toBe(0);
  });

  it("a read fails at once, and is tried again when the network is back", async () => {
    await failingRead(apiFailure("unavailable"));
    const api = mockApi({ "GET /api/session": () => ({ state: "anonymous" }) });
    act(() => onlineManager.setOnline(true));
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(1));
  });
});
