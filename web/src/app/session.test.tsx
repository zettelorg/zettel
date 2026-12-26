import { act, renderHook, waitFor } from "@testing-library/react";
import { Suspense, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { onErase } from "@/lib/erasers";
import { leaveFor, reload } from "@/lib/leave";
import { readStored, writeStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { claimBrowser, eraseLocalData } from "./erase";
import { Providers } from "./providers";
import { queryClient } from "./query-client";
import { completeSignIn, sessionQuery, signOut, useMe, useSession, watchPerson } from "./session";
import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <Providers>
    <Suspense>{children}</Suspense>
  </Providers>
);

beforeEach(() => {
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

describe("other tabs", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;
  const heard = vi.fn();
  beforeEach(() => {
    stop = watchPerson();
    heard.mockClear();
    otherTab = new BroadcastChannel("zettel");
    otherTab.addEventListener("message", ({ data }: MessageEvent<unknown>) => void heard(data));
    queryClient.setQueryData(keys.session, signedIn());
    queryClient.setQueryData(["x"], 1);
  });
  afterEach(() => stop());

  it("hear of a sign-out and of a sign-in", async () => {
    mockApi({ "POST /api/auth/logout": () => null });
    await signOut();
    expect(heard).toHaveBeenLastCalledWith({ person: null });
    await completeSignIn(bob);
    expect(heard).toHaveBeenLastCalledWith({ person: bob.user_id });
  });

  it("sign out with the one that did, and do not sign in again by themselves", async () => {
    otherTab.postMessage({ person: null });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(heard).not.toHaveBeenCalled();
  });

  it("start again when someone else signed in", async () => {
    otherTab.postMessage({ person: bob.user_id });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
  });

  it("leave alone what the new person has saved since", async () => {
    await claimBrowser(bob);
    writeStored("last-workspace", "bobs");
    otherTab.postMessage({ person: bob.user_id });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(readStored("last-workspace")).toBe("bobs");
  });

  // A single sign-on provider leads back to a new page, which never calls completeSignIn.
  it("hear of a sign-in that only shows in the session", async () => {
    await claimBrowser(aPerson());
    freshQueryClient();
    mockApi({ "GET /api/session": bobsSession });
    await queryClient.query(sessionQuery);
    expect(heard).toHaveBeenCalledExactlyOnceWith({ person: bob.user_id });
    freshQueryClient();
    await queryClient.query(sessionQuery);
    expect(heard).toHaveBeenCalledOnce();
  });

  it("close their dialog when the same person signed in again", async () => {
    signInPrompt.open();
    otherTab.postMessage({ person: aPerson().user_id });
    await waitFor(() => expect(signInPrompt.isOpen()).toBe(false));
    expect(queryClient.getQueryState(["x"])?.isInvalidated).toBe(true);
    expect(leaveFor).not.toHaveBeenCalled();
  });

  it("stay where they are when nobody was signed in there, and ask anew when they move on", () => {
    queryClient.setQueryData(keys.session, { state: "anonymous" });
    otherTab.postMessage({ person: null });
    otherTab.postMessage({ person: bob.user_id });
    otherTab.postMessage("from another version");
    expect(leaveFor).not.toHaveBeenCalled();
    expect(queryClient.getQueryState(keys.session)?.isInvalidated).toBe(true);
  });

  it("show nothing old when Back brings a page out of the browser's cache", async () => {
    const back = () =>
      window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
    await claimBrowser(aPerson());
    back();
    expect(reload).not.toHaveBeenCalled();
    await eraseLocalData();
    queryClient.setQueryData(keys.session, signedIn());
    back();
    expect(reload).toHaveBeenCalledOnce();
    expect(document.documentElement.hidden).toBe(true);
    document.documentElement.hidden = false;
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

  it("tells the server, then erases this browser's copy, then leaves for the login page", async () => {
    vi.mocked(leaveFor).mockImplementation(() => {
      expect(readStored("last-workspace")).toBeNull();
      expect(queryClient.getQueryData(keys.session)).toBeUndefined();
    });
    const api = mockApi({ "POST /api/auth/logout": () => null });

    await signOut();

    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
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
