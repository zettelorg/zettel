import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { completeSignIn } from "@/app/session";
import { leaveFor } from "@/lib/leave";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testSlug } from "@/test/ids";
import { aPerson, signedIn } from "@/test/people";
import { passwordOnly } from "@/test/sign-in";

import { anInvite, anonymous, heading, open, toAna, toAnyone, token, work } from "./invite-testing";
import { inviteLink } from "./use-invite";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  inviteLink.forget();
});

describe("an invite opened by someone who is signed in", () => {
  it("joins with the account that is signed in, and opens the workspace", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": toAna,
      "POST /api/auth/invites/accept": () => work,
    });
    const { user, router } = await open();
    expect(heading()).toHaveTextContent("Join Work");
    await user.click(screen.getByRole("button", { name: "Join as Ana" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(api.calls("POST /api/auth/invites/accept")).toEqual([
      { path: null, query: {}, body: { token, account: { kind: "current" } } },
    ]);
    // The new workspace is known without asking who is signed in once more.
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("has a way out for somebody else at this browser, and one for not joining now", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": toAna,
      "POST /api/auth/logout": () => null,
    });
    const { user } = await open();
    expect(screen.getByText(/Not Ana\?/)).toBeInTheDocument();
    // Signing out forgets the link, which the page says before anybody does it.
    expect(screen.getByText(/open the invite link again/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Zettel without joining" })).toHaveAttribute(
      "href",
      "/",
    );

    await user.click(screen.getByRole("button", { name: "Sign out" }));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(api.calls("POST /api/auth/invites/accept")).toEqual([]);
  });

  it("leaves someone where they went when the answer to joining comes late", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": toAna,
      "POST /api/auth/invites/accept": async () => {
        await answer.promise;
        return work;
      },
    });
    const { user, router } = await open();
    await user.click(screen.getByRole("button", { name: "Join as Ana" }));
    await waitFor(() => expect(api.calls("POST /api/auth/invites/accept")).toHaveLength(1));
    await user.click(screen.getByRole("link", { name: "Open Zettel without joining" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    // Until the screen they went to is drawn, the invite is still what they see.
    await screen.findByRole("button", { name: /^Family/ });

    await act(async () => {
      answer.resolve();
      await answer.promise;
    });
    // They are a member all the same, and still where they chose to go.
    await user.click(await screen.findByRole("button", { name: /^Family/ }));
    expect(await screen.findByRole("menuitem", { name: "Work" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/w/family");
  });

  it("asks about the invite again as whoever signs in meanwhile", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
    });
    await open();
    await screen.findByLabelText("Your name");

    api.mock({ "POST /api/auth/invites/preview": toAna });
    await act(() => completeSignIn(aPerson()));
    expect(await screen.findByRole("button", { name: "Join as Ana" })).toBeInTheDocument();
    expect(api.calls("POST /api/auth/invites/preview")).toHaveLength(2);
  });

  it("asks to sign in again when the session ended meanwhile, and joins nothing by itself", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": toAna,
      "POST /api/auth/invites/accept": () => apiFailure("unauthenticated"),
      "POST /api/auth/login": () => aPerson(),
    });
    const { user } = await open();
    await user.click(screen.getByRole("button", { name: "Join as Ana" }));

    const dialog = await screen.findByRole("dialog", { name: "Sign in again" });
    expect(dialog).toBeInTheDocument();
    expect(api.calls("POST /api/auth/invites/accept")).toHaveLength(1);
  });

  it("shows the workspace to someone who is in it already", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": () =>
        anInvite({ viewer: "member", slug: testSlug("family") }, { workspace_name: "Family" }),
    });
    await open();
    expect(heading()).toHaveTextContent("You are already in Family");
    expect(screen.getByRole("link", { name: "Open Family" })).toHaveAttribute("href", "/w/family");
  });

  it("finds out that the person became a member meanwhile", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": toAna,
      "POST /api/auth/invites/accept": () => apiFailure("conflict"),
    });
    const { user } = await open();
    api.mock({
      "POST /api/auth/invites/preview": () => anInvite({ viewer: "member", slug: work.slug }),
    });
    await user.click(screen.getByRole("button", { name: "Join as Ana" }));
    expect(
      await screen.findByRole("heading", { level: 1, name: "You are already in Work" }),
    ).toBeInTheDocument();
    expect(screen.queryByText(/mocked conflict/i)).not.toBeInTheDocument();
  });
});
