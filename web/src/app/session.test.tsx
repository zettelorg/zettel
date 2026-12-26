import { act, renderHook, waitFor } from "@testing-library/react";
import { Suspense, type ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { NoAnswer } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { onErase } from "@/lib/erasers";
import { leaveFor, reload } from "@/lib/leave";
import { markSignOutOwed, signOutOwed } from "@/lib/signed-out";
import { readStored, writeStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { Providers } from "./providers";
import { queryClient } from "./query-client";
import {
  addWorkspace,
  completeSignIn,
  sessionQuery,
  signOut,
  useMe,
  useSession,
  watchPerson,
} from "./session";
import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <Providers>
    <Suspense>{children}</Suspense>
  </Providers>
);

beforeEach(() => {
  // A new page: nothing of what the last one was doing.
  watchPerson()();
  freshQueryClient();
  vi.mocked(leaveFor).mockReset();
  vi.mocked(reload).mockReset();
});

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

describe("a workspace the person just made or joined", () => {
  const named = (name: string, n: number) => aWorkspace({ id: testId("WorkspaceId", n), name });

  it("is theirs at once, in its place by name, without asking the server", async () => {
    const api = mockApi({
      "GET /api/session": () => signedIn({ workspaces: [named("Family", 1), named("Work", 2)] }),
    });
    const { result } = renderHook(() => useMe(), { wrapper });
    await waitFor(() => expect(result.current.workspaces).toHaveLength(2));

    addWorkspace(named("Garden", 3));
    await waitFor(() =>
      expect(result.current.workspaces.map(({ name }) => name)).toEqual([
        "Family",
        "Garden",
        "Work",
      ]),
    );
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("replaces what was known of it, as after a change of role", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    const { result } = renderHook(() => useMe(), { wrapper });
    await waitFor(() => expect(result.current.workspaces).toHaveLength(1));

    addWorkspace(aWorkspace({ role: "owner" }));
    await waitFor(() => expect(result.current.workspaces).toEqual([aWorkspace({ role: "owner" })]));
  });

  it("is nobody's while nobody is signed in", () => {
    addWorkspace(aWorkspace());
    expect(queryClient.getQueryData(keys.session)).toBeUndefined();
  });
});

const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });
const bobsSession = () => ({ state: "authenticated", me: bob }) as const;

describe("another person in the same browser", () => {
  it("never gets the first one's data: everything is erased and the app starts again", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    const { result } = renderHook(() => useMe(), { wrapper });
    await waitFor(() => expect(result.current).toEqual(aPerson()));
    queryClient.setQueryData(keys.tree(aWorkspace().id), "Ana's titles");
    writeStored("last-workspace", "family");
    const socket = vi.fn();
    onErase(socket);

    api.mock({ "GET /api/session": bobsSession });
    act(() => void queryClient.invalidateQueries({ queryKey: keys.session }));

    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(queryClient.getQueryData(keys.tree(aWorkspace().id))).toBeUndefined();
    expect(readStored("last-workspace")).toBeNull();
    expect(socket).toHaveBeenCalledOnce();
    // Until the new page is there, nothing of Bob appears among what is left of Ana's.
    expect(result.current).toEqual(aPerson());
  });

  it("starts without what the first one saved, also on a new page", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    await queryClient.query(sessionQuery);
    writeStored("last-workspace", "family");
    freshQueryClient();
    mockApi({ "GET /api/session": bobsSession });
    await queryClient.query(sessionQuery);
    expect(readStored("last-workspace")).toBeNull();
    expect(leaveFor).not.toHaveBeenCalled();
  });
});

describe("completeSignIn", () => {
  it("takes the person in when nobody was", async () => {
    queryClient.setQueryData(keys.session, { state: "anonymous" });
    await completeSignIn(bob);
    expect(queryClient.getQueryData(keys.session)).toEqual(bobsSession());
    expect(leaveFor).not.toHaveBeenCalled();
  });

  it("closes the dialog for the same person, and loads again what had failed", async () => {
    queryClient.setQueryData(keys.session, signedIn());
    queryClient.setQueryData(["x"], 1);
    signInPrompt.open();
    await completeSignIn(aPerson({ display_name: "Ana B." }));
    expect(signInPrompt.isOpen()).toBe(false);
    expect(queryClient.getQueryData(["x"])).toBe(1);
    expect(queryClient.getQueryState(["x"])?.isInvalidated).toBe(true);
    expect(leaveFor).not.toHaveBeenCalled();
  });

  it("starts again for someone else", async () => {
    queryClient.setQueryData(keys.session, signedIn());
    queryClient.setQueryData(["x"], 1);
    await completeSignIn(bob);
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/");
  });
});

it("leaves even when erasing never ends", async () => {
  vi.useFakeTimers();
  mockApi({ "POST /api/auth/logout": () => null });
  onErase(() => new Promise(() => undefined));
  void signOut();
  await vi.advanceTimersByTimeAsync(5000);
  vi.useRealTimers();
  expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
});

describe("signOut", () => {
  beforeEach(() => {
    queryClient.setQueryData(keys.session, signedIn());
    writeStored("last-workspace", "family");
  });

  it("erases this browser's copy first, then tells the server, and leaves for the login page", async () => {
    const api = mockApi({
      "POST /api/auth/logout": () => {
        // Nothing of the person is left when the server is asked.
        expect(readStored("last-workspace")).toBeNull();
        expect(queryClient.getQueryData(keys.session)).toBeUndefined();
        return null;
      },
    });

    await signOut();

    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
    await waitFor(() => expect(signOutOwed()).toBe(false));
  });

  it("leaves the note that every tab reads, after the erasing that would take it along", async () => {
    mockApi({ "POST /api/auth/logout": () => null });
    writeStored("last-workspace", "family");
    await signOut();
    expect(readStored("last-workspace")).toBeNull();
    expect(readStored("signed-out")).toBe("yes");
  });

  it("signs the person out here when the server cannot be told, and notes what it is owed", async () => {
    const api = mockApi({ "POST /api/auth/logout": () => apiFailure("unavailable") });

    await signOut();

    expect(readStored("last-workspace")).toBeNull();
    expect(queryClient.getQueryData(keys.session)).toBeUndefined();
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
    await waitFor(() => expect(api.calls("POST /api/auth/logout")).toHaveLength(1));
    expect(signOutOwed()).toBe(true);
  });

  it("leaves at once, and waits for no answer of the server", async () => {
    const api = mockApi({ "POST /api/auth/logout": () => new Promise<null>(() => undefined) });
    await signOut();
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(readStored("last-workspace")).toBeNull();
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
    expect(signOutOwed()).toBe(true);
  });
});

describe("a sign-out that the server has not heard of", () => {
  const login = () =>
    request("POST /api/auth/login", {
      body: { email: "ana@example.org", password: "correct horse", kind: "browser" },
    });

  beforeEach(() => {
    markSignOutOwed();
  });

  it("is told by the next page, which is drawn for nobody at once and waits for no answer", async () => {
    const api = mockApi({
      "POST /api/auth/logout": () => new Promise<null>(() => undefined),
      // The server would still take the cookie for a session.
      "GET /api/session": () => signedIn(),
    });
    await expect(queryClient.query(sessionQuery)).resolves.toEqual({ state: "anonymous" });
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(api.calls("GET /api/session")).toHaveLength(0);
  });

  it("is settled once the server has answered", async () => {
    mockApi({ "POST /api/auth/logout": () => null });
    await queryClient.query(sessionQuery);
    await waitFor(() => expect(signOutOwed()).toBe(false));
  });

  it("counts as told when the server says that nobody is signed in", async () => {
    mockApi({ "POST /api/auth/logout": () => apiFailure("unauthenticated") });
    await queryClient.query(sessionQuery);
    await waitFor(() => expect(signOutOwed()).toBe(false));
  });

  it("keeps the person signed out here while the server cannot be told, whatever cookie is left", async () => {
    const api = mockApi({
      "POST /api/auth/logout": () => apiFailure("unavailable"),
      "GET /api/session": () => signedIn(),
    });
    await expect(queryClient.query(sessionQuery)).resolves.toEqual({ state: "anonymous" });
    await waitFor(() => expect(api.calls("POST /api/auth/logout")).toHaveLength(1));
    expect(api.calls("GET /api/session")).toHaveLength(0);
    expect(signOutOwed()).toBe(true);
  });

  it("is told again before anybody signs in, and the sign-in waits for it", async () => {
    const asked: string[] = [];
    const api = mockApi({
      "POST /api/auth/logout": () => apiFailure("unavailable"),
      "POST /api/auth/login": () => {
        asked.push("sign in");
        return aPerson();
      },
    });
    await queryClient.query(sessionQuery);
    await waitFor(() => expect(api.calls("POST /api/auth/logout")).toHaveLength(1));
    // The server is back.
    api.mock({
      "POST /api/auth/logout": () => {
        asked.push("sign out");
        return null;
      },
    });
    await expect(login()).resolves.toEqual(aPerson());
    expect(asked).toEqual(["sign out", "sign in"]);
    expect(signOutOwed()).toBe(false);
  });

  it("lets nobody sign in while the server still cannot be told", async () => {
    const api = mockApi({
      "POST /api/auth/logout": () => apiFailure("unavailable"),
      "POST /api/auth/login": () => aPerson(),
    });
    await expect(login()).rejects.toMatchObject({ code: "unavailable" });
    expect(api.calls("POST /api/auth/login")).toHaveLength(0);
    expect(signOutOwed()).toBe(true);
  });

  it("gives the server five seconds, and tries again the next time", async () => {
    vi.useFakeTimers();
    const api = mockApi({
      "POST /api/auth/logout": () => new Promise<null>(() => undefined),
      "POST /api/auth/login": () => aPerson(),
    });
    const refused = expect(login()).rejects.toBeInstanceOf(NoAnswer);
    await vi.advanceTimersByTimeAsync(5000);
    await refused;
    vi.useRealTimers();
    expect(api.calls("POST /api/auth/login")).toHaveLength(0);
    api.mock({ "POST /api/auth/logout": () => null });
    await expect(login()).resolves.toEqual(aPerson());
    expect(api.calls("POST /api/auth/logout")).toHaveLength(2);
  });
});

describe("a sign-in in a browser where nobody signed out", () => {
  it("asks the server nothing first", async () => {
    const api = mockApi({ "POST /api/auth/login": () => aPerson() });
    await request("POST /api/auth/login", {
      body: { email: "ana@example.org", password: "correct horse", kind: "browser" },
    });
    expect(api.calls("POST /api/auth/logout")).toHaveLength(0);
  });
});
