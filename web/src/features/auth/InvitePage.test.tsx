import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { SessionState } from "@/api/types";
import { readStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPerson, signedIn } from "@/test/people";
import { passwordOnly } from "@/test/sign-in";

import {
  anonymous,
  createButton,
  fillIn,
  heading,
  open,
  toAnyone,
  token,
  work,
} from "./invite-testing";
import { inviteLink } from "./use-invite";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  inviteLink.forget();
});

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
    let used = false;
    const answer = deferred();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": async () => {
        // Slow, so that what the page shows while the new account is signed in can be seen.
        if (used) await answer.promise;
        return session;
      },
      // As the server does: an invite that was accepted is over.
      "POST /api/auth/invites/preview": () => (used ? apiFailure("link_invalid") : toAnyone()),
      "POST /api/auth/invites/accept": () => {
        used = true;
        session = signedIn({ display_name: "Cy", workspaces: [work] });
        return work;
      },
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(createButton());

    // The form stays, busy, until the workspace is open. Nothing asks about the used invite.
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(2));
    expect(createButton()).toHaveAttribute("aria-busy", "true");
    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(screen.queryByText(/no longer works/)).not.toBeInTheDocument();
    expect(api.calls("POST /api/auth/invites/preview")).toHaveLength(1);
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
      "/login?next=%2Fw%2Fwork&password=true",
    );
    // Not a second account.
    expect(api.calls("POST /api/auth/invites/accept")).toHaveLength(1);
  });

  it("signs in to the account that was made when only the answer got lost", async () => {
    const me = aPerson({ workspaces: [work] });
    let session: SessionState = anonymous();
    const api = mockApi({
      "GET /api/session": () => session,
      "POST /api/auth/invites/preview": toAnyone,
      "POST /api/auth/invites/accept": () => apiFailure("already_done"),
      "POST /api/auth/login": () => {
        session = { state: "authenticated", me };
        return me;
      },
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(createButton());
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(api.calls("POST /api/auth/login")).toHaveLength(1);
  });

  it("says that the account is ready when that does not work either", async () => {
    let used = false;
    mockApi({
      "GET /api/session": anonymous,
      "POST /api/auth/invites/preview": () => (used ? apiFailure("link_invalid") : toAnyone()),
      "POST /api/auth/invites/accept": () => {
        used = true;
        return apiFailure("already_done");
      },
      "POST /api/auth/login": () => apiFailure("unavailable"),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(createButton());
    expect(
      await screen.findByRole("heading", { level: 1, name: "Your account is ready" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
      "href",
      "/login?password=true",
    );
    expect(screen.queryByText(/no longer works/)).not.toBeInTheDocument();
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
