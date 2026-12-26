import { useMutation, useQuery } from "@tanstack/react-query";
import { act, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { request } from "@/api/request";
import { apiFailure, mockApi } from "@/test/api-mock";
import { freshQueryClient } from "@/test/render-app";
import { dismissToast } from "@/ui";

import { Providers } from "./providers";
import { queryClient } from "./query-client";
import { signInPrompt } from "./sign-in-prompt";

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

/** A toast's title. The text is on the page a second time, for screen readers. */
const toasts = (title: string) => screen.queryAllByRole("heading", { name: title, hidden: true });

/** Toasts leave after a while, not with the test that raised them. */
afterEach(() => {
  act(() => dismissToast());
  signInPrompt.close();
  freshQueryClient();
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

  it.each([failingRead, failingWrite])(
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

  it.each([[["conflict"] as const], ["all" as const]])(
    "stays quiet when %j is handled",
    async (handles) => {
      freshQueryClient();
      await failingWrite(apiFailure("conflict", { message: "already claimed" }), { handles });
      expect(toasts("Already claimed")).toHaveLength(0);
    },
  );

  it("shows the same message once, however many requests fail with it", async () => {
    freshQueryClient();
    mockApi({
      "GET /api/session": () => apiFailure("unavailable"),
      "POST /api/auth/logout": () => apiFailure("unavailable"),
    });
    const send = () => request("POST /api/auth/logout", {});
    const read = () => request("GET /api/session", {});
    renderHook(() => useQuery({ queryKey: ["x"], queryFn: read }), { wrapper: Providers });
    const cache = queryClient.getMutationCache();
    const write = () => cache.build(queryClient, { mutationFn: send }).execute(undefined);
    await act(() => Promise.allSettled([write(), write()]));
    const message = "Something went wrong on the server. Try again.";
    await waitFor(() => expect(toasts(message)).toHaveLength(1));
  });
});
