import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import type { SessionState } from "@/api/types";
import { leaveFor } from "@/lib/leave";
import { PATIENCE } from "@/lib/patience";
import { apiFailure, mockApi } from "@/test/api-mock";
import { aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";

import { queryClient } from "./query-client";
import { latestSession, SESSION_WAIT, watchPerson } from "./session";
import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const never = () => new Promise<SessionState>(() => undefined);
const asGuest = signedIn({ workspaces: [aWorkspace({ role: "guest" })] });

/** A page whose person is known, and whose session something has just marked as out of date. */
async function knownAndStale(
  next: () => SessionState | Promise<SessionState> | ReturnType<typeof apiFailure>,
) {
  const api = mockApi({ "GET /api/session": () => signedIn() });
  await latestSession();
  api.mock({ "GET /api/session": next });
  await queryClient.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
  return api;
}

beforeEach(() => {
  watchPerson()();
  freshQueryClient();
  vi.mocked(leaveFor).mockReset();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("the session before a screen, while nobody is known yet", () => {
  it("is asked for and waited for", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    await expect(latestSession()).resolves.toEqual(signedIn());
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("is a failure when it cannot be had: there is nobody to draw the app for", async () => {
    mockApi({ "GET /api/session": () => apiFailure("unavailable") });
    await expect(latestSession()).rejects.toThrow();
  });

  it("is a failure when the server says nothing for too long", async () => {
    vi.useFakeTimers();
    mockApi({ "GET /api/session": never });
    const failed = expect(latestSession()).rejects.toThrow("did not answer in time");
    await vi.advanceTimersByTimeAsync(PATIENCE);
    await failed;
  });
});

describe("the session before a screen, while somebody is known", () => {
  it("is the known one, without a question, when nothing says it has changed", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    await latestSession();
    await expect(latestSession()).resolves.toEqual(signedIn());
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("is the new one when the answer comes in time", async () => {
    await knownAndStale(() => asGuest);
    await expect(latestSession()).resolves.toEqual(asGuest);
  });

  it("stays the known one when the question fails, and the app goes on", async () => {
    const api = await knownAndStale(() => apiFailure("unavailable"));
    await expect(latestSession()).resolves.toEqual(signedIn());
    // Still out of date: the next screen asks again.
    api.mock({ "GET /api/session": () => asGuest });
    await expect(latestSession()).resolves.toEqual(asGuest);
  });

  it("stays the known one when the answer does not come, after a short wait and then at once", async () => {
    vi.useFakeTimers();
    const api = await knownAndStale(never);
    let answered: SessionState | null = null;
    void latestSession().then((session) => (answered = session));
    await vi.advanceTimersByTimeAsync(SESSION_WAIT - 1);
    expect(answered).toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(answered).toEqual(signedIn());

    // The same question is still on its way: the next screens do not wait for it again.
    await expect(latestSession()).resolves.toEqual(signedIn());
    expect(api.calls("GET /api/session")).toHaveLength(2);

    // It is given up in the end, and asked anew before the screen after that.
    await vi.advanceTimersByTimeAsync(PATIENCE);
    api.mock({ "GET /api/session": () => asGuest });
    await expect(latestSession()).resolves.toEqual(asGuest);
  });

  it("asks to sign in again when the late answer says that the session has ended", async () => {
    vi.useFakeTimers();
    let answer: (session: SessionState) => void = () => undefined;
    await knownAndStale(() => new Promise<SessionState>((resolve) => (answer = resolve)));
    const going = latestSession();
    await vi.advanceTimersByTimeAsync(SESSION_WAIT);
    await expect(going).resolves.toEqual(signedIn());
    expect(signInPrompt.isOpen()).toBe(false);

    answer({ state: "anonymous" });
    await vi.advanceTimersByTimeAsync(0);
    expect(signInPrompt.isOpen()).toBe(true);
    // The page is still drawn for the person it was drawn for.
    expect(queryClient.getQueryData(keys.session)).toEqual(signedIn());
  });
});
