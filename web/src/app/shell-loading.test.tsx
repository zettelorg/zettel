import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { InvitePreview, InviteViewer, SessionState } from "@/api/types";
import { forgetLinkFragment } from "@/lib/link-fragment";
import { writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testTime } from "@/test/ids";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

/** How often each piece of code was asked for. A module is loaded once, so these only grow. */
const asked = vi.hoisted(() => ({ times: 0, entrance: 0 }));
vi.mock("./shell", async (load) => {
  asked.times += 1;
  return load();
});
vi.mock("@/features/auth", async (load) => {
  asked.entrance += 1;
  return load();
});

/** Every answer of the server waits for the test, so that it can see what is asked for together. */
function slowServer(session: () => SessionState, invite: () => InvitePreview) {
  const round = deferred();
  const after = async <Answer,>(answer: () => Answer) => {
    await round.promise;
    return answer();
  };
  const api = mockApi({
    "GET /api/session": () => after(session),
    "GET /api/auth/methods": () => after(passwordOnly),
    "POST /api/auth/invites/preview": () => after(invite),
  });
  const asked = () =>
    (["GET /api/session", "GET /api/auth/methods", "POST /api/auth/invites/preview"] as const)
      .filter((route) => api.calls(route).length > 0)
      .map((route) => `${route}: ${api.calls(route).length}`);
  return { api, asked, answerAll: round.resolve };
}

const invite = (viewer: InviteViewer): InvitePreview => ({
  workspace_name: "Work",
  grant: { kind: "workspace", role: "member" },
  invited_by: "Bob",
  expires_at: testTime("2027-01-03T12:00:00Z"),
  viewer,
});

describe("what the entrance asks the server", () => {
  afterEach(() => {
    forgetLinkFragment("/invite");
  });

  it("is asked in one round for the sign-in page: who is signed in, and the ways in", async () => {
    const { asked, answerAll } = slowServer(
      () => ({ state: "anonymous" }),
      () => invite({ viewer: "anonymous" }),
    );
    renderApp("/login");
    await waitFor(() =>
      expect(asked()).toEqual(["GET /api/session: 1", "GET /api/auth/methods: 1"]),
    );

    answerAll();
    await screen.findByLabelText("Email address");
    // And nothing is asked a second time.
    expect(asked()).toEqual(["GET /api/session: 1", "GET /api/auth/methods: 1"]);
  });

  it("is asked in one round at the start page too, which nearly always leads to the sign-in page", async () => {
    const both = ["GET /api/session: 1", "GET /api/auth/methods: 1"];
    const { asked, answerAll } = slowServer(
      () => ({ state: "anonymous" }),
      () => invite({ viewer: "anonymous" }),
    );
    const { router } = renderApp("/");
    await waitFor(() => expect(asked()).toEqual(both));

    answerAll();
    await screen.findByLabelText("Email address");
    expect(router.state.location.pathname).toBe("/login");
    expect(asked()).toEqual(both);
  });

  it.each([
    // A server that is set up already says on that page how accounts are made, and asks then.
    ["/setup", "setup_required"],
    ["/reset", "anonymous"],
  ] as const)("does not ask for the ways in at %s, which offers none", async (path, state) => {
    const { asked, answerAll } = slowServer(
      () => ({ state }),
      () => invite({ viewer: "anonymous" }),
    );
    renderApp(path);
    await waitFor(() => expect(asked()).toEqual(["GET /api/session: 1"]));
    answerAll();
    await screen.findByRole("heading", { level: 1 });
    expect(asked()).toEqual(["GET /api/session: 1"]);
  });

  it("is asked in one round for an invite: the invite itself as well", async () => {
    const all = [
      "GET /api/session: 1",
      "GET /api/auth/methods: 1",
      "POST /api/auth/invites/preview: 1",
    ];
    const { api, asked, answerAll } = slowServer(
      () => ({ state: "anonymous" }),
      () => invite({ viewer: "anonymous" }),
    );
    const { router } = renderApp(`/invite#${"1f".repeat(32)}`);
    await waitFor(() => expect(asked()).toEqual(all));
    // The token went to the server, and is in no address.
    expect(api.calls("POST /api/auth/invites/preview")[0]?.body).toEqual({
      token: "1f".repeat(32),
    });
    expect(router.state.location.href).toBe("/invite");

    answerAll();
    await screen.findByRole("heading", { level: 1, name: "Join Work" });
    await screen.findByLabelText("Your name");
    expect(asked()).toEqual(all);
  });

  it("asks about the invite once for somebody whose browser knows them", async () => {
    const all = ["GET /api/session: 1", "POST /api/auth/invites/preview: 1"];
    const { asked, answerAll } = slowServer(
      () => signedIn(),
      () => invite({ viewer: "signed_in", display_name: "Ana" }),
    );
    writeStored("person", aPerson().user_id);
    renderApp(`/invite#${"1f".repeat(32)}`);
    await waitFor(() => expect(asked()).toEqual(all));

    answerAll();
    await screen.findByRole("button", { name: "Join as Ana" });
    expect(asked()).toEqual(all);
  });
});

// In this order: once loaded, the code is there for the rest of the file.
describe("the code of the shell", () => {
  it("is not asked for by a browser that belongs to nobody, which gets the entrance early instead", async () => {
    const answer = deferred();
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": async () => {
        await answer.promise;
        return { state: "anonymous" };
      },
    });
    renderApp("/");
    // The pages before the app, next to the question of who is signed in and not after it.
    await waitFor(() => expect(asked.entrance).toBe(1));
    expect(screen.queryByRole("main")).not.toBeInTheDocument();

    answer.resolve();
    await screen.findByRole("heading", { name: "Sign in" });
    expect(asked.times).toBe(0);
  });

  it("is asked for next to the question of who is signed in, not after the answer", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/session": async () => {
        await answer.promise;
        return signedIn();
      },
    });
    // What a sign-in leaves behind in this browser.
    writeStored("person", aPerson().user_id);
    renderApp("/w/family");

    await waitFor(() => expect(asked.times).toBe(1));
    expect(api.calls("GET /api/session")).toHaveLength(1);
    expect(screen.queryByRole("main")).not.toBeInTheDocument();

    answer.resolve();
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });
});
