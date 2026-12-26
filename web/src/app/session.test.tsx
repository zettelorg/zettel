import { act, renderHook, waitFor } from "@testing-library/react";
import { Suspense, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { leaveFor } from "@/lib/leave";
import { readStored, writeStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { aPerson, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { Providers } from "./providers";
import { queryClient } from "./query-client";
import { signOut, useMe, useSession } from "./session";
import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn() }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <Providers>
    <Suspense>{children}</Suspense>
  </Providers>
);

beforeEach(() => {
  freshQueryClient();
  vi.mocked(leaveFor).mockClear();
});
afterEach(() => signInPrompt.close());

describe("useSession and useMe", () => {
  it("give the session and the person, asking once", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    const { result } = renderHook(() => ({ session: useSession(), me: useMe() }), { wrapper });
    await waitFor(() => expect(result.current.me).toEqual(aPerson()));
    expect(result.current.session.state).toBe("authenticated");
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("keep the person on the page when the session ends, and ask to sign in again", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    const { result } = renderHook(() => useMe(), { wrapper });
    await waitFor(() => expect(result.current).toEqual(aPerson()));

    api.mock({ "GET /api/session": () => ({ state: "anonymous" }) });
    await act(() => queryClient.invalidateQueries({ queryKey: keys.session }));

    expect(result.current).toEqual(aPerson());
    expect(signInPrompt.isOpen()).toBe(true);
  });
});

describe("signOut", () => {
  beforeEach(() => {
    queryClient.setQueryData(keys.session, signedIn());
    writeStored("last-workspace", "family");
  });

  it("tells the server, then erases this browser's copy, then leaves for the login page", async () => {
    vi.mocked(leaveFor).mockImplementation(() => {
      expect(readStored("last-workspace")).toBeNull();
      expect(queryClient.getQueryData(keys.session)).toBeUndefined();
    });
    const api = mockApi({ "POST /api/auth/logout": () => null });

    await signOut();

    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login");
  });

  it("does not pretend when the server was not reached, but leaves nothing stored", async () => {
    mockApi({ "POST /api/auth/logout": () => apiFailure("unavailable") });

    await expect(signOut()).rejects.toMatchObject({ code: "unavailable" });

    expect(readStored("last-workspace")).toBeNull();
    expect(leaveFor).not.toHaveBeenCalled();
    // Still signed in, so the page on screen keeps working.
    expect(queryClient.getQueryData(keys.session)).toEqual(signedIn());
  });
});
