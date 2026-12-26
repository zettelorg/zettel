import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mockApi } from "@/test/api-mock";
import { testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";

import {
  anInvite,
  anonymous,
  createButton,
  fillIn,
  heading,
  open,
  toPage,
  token,
  work,
} from "./invite-testing";
import { inviteLink } from "./use-invite";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  inviteLink.forget();
});

const guestSees = /As a guest you see that page and the pages under it, and nothing else/;

describe("an invite to a single page", () => {
  it("tells a new person that they join as a guest, and what a guest sees", async () => {
    let session = anonymous();
    const api = mockApi({
      "GET /api/session": () => session,
      "POST /api/auth/invites/preview": () => toPage({ viewer: "anonymous" }),
      "POST /api/auth/invites/accept": () => {
        session = signedIn({ display_name: "Cy", workspaces: [{ ...work, role: "guest" }] });
        return { ...work, role: "guest" };
      },
    });
    const { user, router } = await open();
    expect(heading()).toHaveTextContent("Join Work as a guest");
    expect(screen.getByText(/Bob invited you to a page in this workspace\./)).toBeInTheDocument();
    expect(screen.getByText(guestSees)).toBeInTheDocument();
    expect(screen.getByText(/2027/)).toBeInTheDocument();
    // Nothing on the page says, or could say, which page it is.

    await fillIn(user);
    await user.click(createButton());
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(api.calls("POST /api/auth/invites/accept")[0]?.body).toMatchObject({
      token,
      account: { kind: "new" },
    });
  });

  it("tells somebody who is signed in and not a member the same", async () => {
    mockApi({
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": () => toPage({ viewer: "signed_in", display_name: "Ana" }),
    });
    await open();
    expect(heading()).toHaveTextContent("Join Work as a guest");
    expect(screen.getByText(guestSees)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Join as Ana" })).toBeInTheDocument();
  });

  it("lets a member accept it, says what that changes, and opens the workspace", async () => {
    const both = () => signedIn({ workspaces: [aWorkspace(), work] });
    const api = mockApi({
      "GET /api/session": both,
      "POST /api/auth/invites/preview": () => toPage({ viewer: "member", slug: work.slug }),
      "POST /api/auth/invites/accept": () => work,
    });
    const { user, router } = await open();
    expect(heading()).toHaveTextContent("A page in Work is shared with you");
    expect(
      screen.getByText(/Bob invited you to a page in Work, where you are a member already\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/Your role stays as it is\./)).toBeInTheDocument();
    // There is something to accept, so nothing says otherwise.
    expect(screen.queryByText(/nothing to join/)).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Work without accepting" })).toHaveAttribute(
      "href",
      "/w/work",
    );

    await user.click(screen.getByRole("button", { name: "Accept the invite" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(api.calls("POST /api/auth/invites/accept")).toEqual([
      { path: null, query: {}, body: { token, account: { kind: "current" } } },
    ]);
  });
});

describe("an invite to the workspace, opened by a member", () => {
  it("still has nothing to accept", async () => {
    mockApi({
      "GET /api/session": () => signedIn(),
      "POST /api/auth/invites/preview": () =>
        anInvite({ viewer: "member", slug: testSlug("family") }, { workspace_name: "Family" }),
    });
    await open();
    expect(heading()).toHaveTextContent("You are already in Family");
    expect(screen.getByText(/There is nothing to join/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Accept the invite" })).not.toBeInTheDocument();
  });
});
