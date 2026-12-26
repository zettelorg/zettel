import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { InvitePreview, InviteViewer, SessionState } from "@/api/types";
import { completeSignIn } from "@/app/session";
import { leaveFor } from "@/lib/leave";
import { readStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId, testSlug, testTime } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

import { inviteLink } from "./use-invite";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const token = "1f".repeat(32);

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  inviteLink.forget();
});
const anonymous = (): SessionState => ({ state: "anonymous" });
const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });

function anInvite(viewer: InviteViewer, changes: Partial<InvitePreview> = {}): InvitePreview {
  return {
    workspace_name: "Work",
    role: "member",
    invited_by: "Bob",
    expires_at: testTime("2027-01-03T12:00:00Z"),
    viewer,
    ...changes,
  };
}

const toAnyone = () => anInvite({ viewer: "anonymous" });
const toAna = () => anInvite({ viewer: "signed_in", display_name: "Ana" });

async function open(path = `/invite#${token}`) {
  const app = renderApp(path);
  await screen.findByRole("heading", { level: 1, name: /^(?!Join a workspace)/ });
  return { ...app, user: userEvent.setup() };
}

async function fillIn(user: ReturnType<typeof userEvent.setup>) {
  // The form comes once the server has said which ways in it has.
  await user.type(await screen.findByLabelText("Your name"), "Cy");
  await user.type(screen.getByLabelText("Email address"), "cy@example.org");
  await user.type(screen.getByLabelText("Password"), "correct horse battery");
}

const createButton = () => screen.getByRole("button", { name: "Create account and join" });
const heading = () => screen.getByRole("heading", { level: 1 });

describe("an invite opened by someone who is not signed in", () => {
  it("says who invites to what, and asks the server with the token of the link only", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
    });
    const { router } = await open();
    expect(heading()).toHaveTextContent("Join Work");
    expect(screen.getByRole("main")).toContainElement(heading());
    expect(screen.getByText(/Bob invited you as a member\./)).toBeInTheDocument();
    expect(screen.getByText(/2027/)).toBeInTheDocument();
    expect(api.calls("POST /api/auth/invites/preview")).toEqual([
      { path: null, query: {}, body: { token } },
    ]);
    await waitFor(() => expect(router.state.location.href).toBe("/invite"));
  });

  it("makes the account, signs it in and opens the workspace", async () => {
    let session = anonymous();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => session,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () => {
        session = signedIn({ display_name: "Cy", workspaces: [work] });
        return work;
      },
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(createButton());

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(api.calls("POST /api/auth/invites/accept")).toEqual([
      {
        path: null,
        query: {},
        body: {
          token,
          account: {
            kind: "new",
            with: {
              email: "cy@example.org",
              display_name: "Cy",
              password: "correct horse battery",
            },
          },
        },
      },
    ]);
    expect(readStored("person")).toBe(aPerson().user_id);
  });

  it("tells a password manager what each field is", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
    });
    await open();
    expect(await screen.findByLabelText("Your name")).toHaveAttribute("autocomplete", "name");
    expect(screen.getByLabelText("Email address")).toHaveAttribute("autocomplete", "username");
    expect(screen.getByLabelText("Password")).toHaveAttribute("autocomplete", "new-password");
  });

  it.each([
    ["account.with.display_name", "Your name"],
    ["account.with.email", "Email address"],
    ["account.with.password", "Password"],
  ])("shows a message about %s next to its input", async (field, label) => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () =>
        apiFailure("bad_request", { field, message: "is not right" }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(createButton());
    await waitFor(() => expect(screen.getByLabelText(label)).toBeInvalid());
    expect(screen.getByLabelText(label)).toHaveAccessibleDescription(/Is not right/);
  });

  it("says what to do when the address has an account already", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () =>
        apiFailure("email_taken", { field: "account.with.email" }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(createButton());
    const email = screen.getByLabelText("Email address");
    await waitFor(() =>
      expect(email).toHaveAccessibleDescription(
        /An account with this address exists already\. Sign in with it, then join\./,
      ),
    );
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
      "href",
      "/login?next=%2Finvite",
    );
  });

  it("says how long to wait after too many attempts, and cannot be sent twice", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": async () => {
        await answer.promise;
        return apiFailure("rate_limited", { retryAfter: 45 });
      },
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(createButton());
    await waitFor(() => expect(createButton()).toHaveAttribute("aria-busy", "true"));
    await user.click(createButton());
    expect(api.calls("POST /api/auth/invites/accept")).toHaveLength(1);

    answer.resolve();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many attempts. Wait 45 seconds, then try again.",
    );
    expect(createButton()).toHaveAttribute("aria-disabled", "true");
  });

  it("says that the account exists when signing it in did not work", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () => work,
    });
    const { user } = await open();
    await fillIn(user);
    api.mock({ "GET /api/session": () => apiFailure("unavailable") });
    await user.click(createButton());

    expect(
      await screen.findByRole("heading", { level: 1, name: "Your account is ready" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
      "href",
      "/login?next=%2Fw%2Fwork",
    );
    // Not a second account.
    expect(api.calls("POST /api/auth/invites/accept")).toHaveLength(1);
  });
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

describe("an invite that cannot be used", () => {
  it.each([
    ["without a token", "/invite"],
    ["cut short", "/invite#1f1f"],
  ])("says so when the link is %s, without asking the server", async (_what, path) => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    await open(path);
    expect(heading()).toHaveTextContent("This invite link is not complete");
    expect(screen.getByText(/Copy the whole link/)).toBeInTheDocument();
  });

  it("says who to ask when the invite is used, withdrawn or too old", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": () => apiFailure("link_invalid"),
    });
    await open();
    expect(heading()).toHaveTextContent("This invite no longer works");
    expect(screen.getByText(/Ask the person who sent it for a new one/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/login");
  });

  it("leaves focus alone while the invite is opened, and moves it to what a refusal says", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () => apiFailure("link_invalid"),
    });
    const { user } = await open();
    expect(document.body).toHaveFocus();
    await fillIn(user);
    await user.click(createButton());
    const result = await screen.findByRole("heading", {
      level: 1,
      name: "This invite no longer works",
    });
    await waitFor(() => expect(result).toHaveFocus());
  });

  it("says the same when the server stops taking it at the last moment", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () => apiFailure("link_invalid"),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(createButton());
    expect(
      await screen.findByRole("heading", { level: 1, name: "This invite no longer works" }),
    ).toBeInTheDocument();
  });

  it("offers another try when the server does not answer", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": () => apiFailure("unavailable"),
    });
    const { user } = await open();
    expect(heading()).toHaveTextContent("The invite could not be opened");
    expect(screen.getByRole("alert")).toHaveTextContent(/Something went wrong on the server/);

    api.mock({ "POST /api/auth/invites/preview": toAnyone });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Join Work" })).toBeInTheDocument();
  });
});
