import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { SessionState } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId, testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });

/**
 * The app at Ana's workspace, with a server whose later answers about the session wait for the
 * test. Each answer is what the server knew when it was asked.
 */
async function open() {
  const waits = [deferred(), deferred(), deferred()];
  let known: SessionState = signedIn();
  let asked = 0;
  const api = mockApi({
    "GET /api/session": async () => {
      const answer = known;
      const turn = asked;
      asked += 1;
      if (turn > 0) await waits[turn - 1]?.promise;
      return answer;
    },
  });
  const app = renderApp("/w/family");
  await screen.findByRole("heading", { level: 1, name: "Family" });
  const invalidate = () => void app.queryClient.invalidateQueries({ queryKey: keys.session });
  return {
    ...app,
    api,
    invalidate,
    answer: (turn: number) =>
      act(() => {
        waits[turn - 1]?.resolve();
        return Promise.resolve();
      }),
    serverKnows: (next: SessionState) => {
      known = next;
    },
  };
}

describe("a question about the session that a newer one replaces", () => {
  it("does not leave a screen that waits for it on Loading: the newer answer is the answer", async () => {
    const { router, api, invalidate, answer } = await open();
    // Something has changed, and the person moves on: the next screen waits for who they are.
    act(invalidate);
    void router.navigate({ to: "/account/profile" });
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(2));

    // Something else changes before the answer is there, as an event about access does right
    // after a sign-in. The question is asked anew, and the one on its way is dropped.
    act(invalidate);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(3));
    await answer(2);

    expect(await screen.findByRole("heading", { level: 1, name: "Profile" })).toBeInTheDocument();
    expect(screen.queryByRole("status", { name: "Loading" })).not.toBeInTheDocument();
  });

  it("shows what the newest question was answered with, not what an older one was", async () => {
    const { router, api, invalidate, answer, serverKnows } = await open();
    act(invalidate);
    void router.navigate({ to: "/w/$slug", params: { slug: "work" } });
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(2));

    // Asked before Ana was let into Work, and answered late.
    serverKnows(signedIn({ workspaces: [aWorkspace(), work] }));
    act(invalidate);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(3));
    await answer(1);
    await answer(2);

    expect(await screen.findByRole("heading", { level: 1, name: "Work" })).toBeInTheDocument();
  });

  it("can be asked any number of times in a row", async () => {
    const { router, api, invalidate, answer } = await open();
    act(invalidate);
    void router.navigate({ to: "/account/profile" });
    act(invalidate);
    act(invalidate);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(4));
    await answer(3);
    expect(await screen.findByRole("heading", { level: 1, name: "Profile" })).toBeInTheDocument();
  });
});
